//! A connection to PipeWire on a thread loop of its own, watching the registry for the
//! apps' playback streams.
//!
//! Each `Stream/Output/Audio` node is bound, as only the node's own properties carry
//! `application.process.id` (a registry global has a short list of keys); its first
//! info decides, through `node_app`, whether it is an app. A `Handler` hears of each app
//! node, of its removal, of `pw_core_sync` round trips and of core errors, on the loop's
//! thread with the loop locked.

use super::ffi::{
    self, Context, Core, CoreEvents, CoreMethods, Fns, NodeEvents, NodeInfo, NodeMethods, Proxy, RegistryEvents, RegistryMethods, SpaDict,
    SpaHook, ThreadLoop,
};
use crate::pipewire_props::{NodeApp, is_app_output, node_app, prop};
use std::collections::HashMap;
use std::ffi::{CStr, c_char, c_int, c_void};

/// What a session's user does with what it sees. Called on the loop's thread, locked.
pub trait Handler: Send {
    /// Connected and listening: the registry's globals follow.
    fn started(&mut self, _pw: &Pw) {}
    /// A node `node` (with `object.serial` `serial`, when the server gives it) is `app`.
    fn app_node(&mut self, _pw: &Pw, _node: u32, _serial: Option<&str>, _app: &NodeApp) {}
    /// An app node has gone.
    fn node_gone(&mut self, _pw: &Pw, _node: u32) {}
    /// Any global (nodes included, after an app node is bound), with its props.
    fn global(&mut self, _pw: &Pw, _id: u32, _type: &CStr, _props: &[(String, String)]) {}
    /// Any global has gone (after `node_gone`).
    fn global_removed(&mut self, _pw: &Pw, _id: u32) {}
    /// Called by `Session::tick`, from another thread with the loop locked.
    fn tick(&mut self, _pw: &Pw) {}
    /// A `Pw::sync` round trip came back.
    fn done(&mut self, _pw: &Pw, _seq: c_int) {}
    /// The connection failed (`res` is a negative errno).
    fn core_error(&mut self, _pw: &Pw, _res: c_int, _message: &str) {}
}

/// What a handler may call on.
pub struct Pw {
    pub fns: &'static Fns,
    pub core: *mut Core,
}

impl Pw {
    /// Ask the server to answer once it has handled everything asked before; the answer
    /// comes to `Handler::done` with the number returned. Negative on failure.
    pub fn sync(&self) -> c_int {
        // SAFETY: the core is live while the session is; the loop is locked.
        unsafe {
            match ffi::methods::<CoreMethods>(self.core.cast()) {
                Some((CoreMethods { sync: Some(sync), .. }, object)) => sync(object, ffi::ID_CORE, 0),
                _ => -1,
            }
        }
    }
}

/// A bound node, waiting for its info or known to be an app (or not).
struct Node {
    proxy: *mut Proxy,
    watch: Box<NodeWatch>,
}

/// The data of a node's listener.
struct NodeWatch {
    hook: SpaHook,
    state: *mut State,
    id: u32,
    serial: Option<String>,
    /// Decided by the first info: `Some(true)` when it is an app the handler was told of.
    app: Option<bool>,
}

/// Everything the listeners reach, boxed so it stays put.
struct State {
    pw: Pw,
    registry: *mut Proxy,
    core_hook: SpaHook,
    registry_hook: SpaHook,
    nodes: HashMap<u32, Node>,
    handler: Option<Box<dyn Handler>>,
}

impl State {
    fn handler(&mut self) -> Option<(&Pw, &mut (dyn Handler + 'static))> {
        let State { pw, handler, .. } = self;
        handler.as_deref_mut().map(|h| (&*pw, h))
    }

    /// Forget a bound node; its listener goes first.
    ///
    /// # Safety
    /// The loop is locked or stopped.
    unsafe fn drop_node(&mut self, id: u32) -> Option<bool> {
        let mut node = self.nodes.remove(&id)?;
        // SAFETY: the hook was added to this live proxy; the loop isn't running it.
        unsafe {
            ffi::hook_remove(&mut node.watch.hook);
            (self.pw.fns.proxy_destroy)(node.proxy);
        }
        node.watch.app
    }
}

/// A running connection. Dropping it stops the loop, then takes everything down.
pub struct Session {
    fns: &'static Fns,
    thread_loop: *mut ThreadLoop,
    context: *mut Context,
    state: *mut State,
}

// SAFETY: the pointers are used on the loop's thread, or on another with the loop
// locked (`tick`), or after it has stopped (`drop`); the handler is Send.
unsafe impl Send for Session {}
unsafe impl Sync for Session {}

static CORE_EVENTS: CoreEvents = CoreEvents {
    version: 0,
    info: None,
    done: Some(on_done),
    ping: None,
    error: Some(on_error),
    remove_id: None,
    bound_id: None,
    add_mem: None,
    remove_mem: None,
};

static REGISTRY_EVENTS: RegistryEvents = RegistryEvents { version: 0, global: Some(on_global), global_remove: Some(on_global_remove) };

static NODE_EVENTS: NodeEvents = NodeEvents { version: 0, info: Some(on_node_info), param: None };

/// Holds the thread loop's lock while it lives.
struct Locked {
    fns: &'static Fns,
    thread_loop: *mut ThreadLoop,
}

impl Drop for Locked {
    fn drop(&mut self) {
        // SAFETY: locked in `Session::lock`.
        unsafe { (self.fns.thread_loop_unlock)(self.thread_loop) };
    }
}

impl Session {
    /// Connect and start listening; `handler` hears from here on.
    pub fn connect(fns: &'static Fns, name: &CStr, handler: Box<dyn Handler>) -> Result<Session, String> {
        let failed = |what: &str| format!("App capture failed (PipeWire {what})");
        // SAFETY: each call gets what the one before made; the session's drop undoes
        // whatever has been made when a step fails.
        unsafe {
            let mut session =
                Session { fns, thread_loop: std::ptr::null_mut(), context: std::ptr::null_mut(), state: std::ptr::null_mut() };
            session.thread_loop = (fns.thread_loop_new)(name.as_ptr(), std::ptr::null());
            if session.thread_loop.is_null() {
                return Err(failed("thread loop"));
            }
            let main_loop = (fns.thread_loop_get_loop)(session.thread_loop);
            session.context = (fns.context_new)(main_loop, std::ptr::null_mut(), 0);
            if session.context.is_null() {
                return Err(failed("context"));
            }
            if (fns.thread_loop_start)(session.thread_loop) < 0 {
                return Err(failed("thread loop"));
            }
            let _locked = session.lock();
            let core = (fns.context_connect)(session.context, std::ptr::null_mut(), 0);
            if core.is_null() {
                return Err(ffi::NOT_RUNNING.into());
            }
            session.state = Box::into_raw(Box::new(State {
                pw: Pw { fns, core },
                registry: std::ptr::null_mut(),
                core_hook: SpaHook::new(),
                registry_hook: SpaHook::new(),
                nodes: HashMap::new(),
                handler: Some(handler),
            }));
            let state = session.state;
            let Some((CoreMethods { add_listener: Some(add), get_registry: Some(get_registry), .. }, object)) =
                ffi::methods::<CoreMethods>(core.cast())
            else {
                return Err(failed("core"));
            };
            add(object, &mut (*state).core_hook, &CORE_EVENTS, state.cast());
            let registry = get_registry(object, ffi::VERSION_REGISTRY, 0);
            if registry.is_null() {
                return Err(failed("registry"));
            }
            (*state).registry = registry;
            let Some((RegistryMethods { add_listener: Some(add), .. }, object)) = ffi::methods::<RegistryMethods>(registry.cast()) else {
                return Err(failed("registry"));
            };
            add(object, &mut (*state).registry_hook, &REGISTRY_EVENTS, state.cast());
            if let Some((pw, handler)) = (*state).handler() {
                handler.started(pw);
            }
            drop(_locked);
            Ok(session)
        }
    }

    /// Let the handler look around, with the loop locked.
    pub fn tick(&self) {
        let _locked = self.lock();
        // SAFETY: the state lives as long as the session; the loop is locked.
        if let Some((pw, handler)) = unsafe { (*self.state).handler() } {
            handler.tick(pw);
        }
    }

    fn lock(&self) -> Locked {
        // SAFETY: a live thread loop; unlocked when the guard drops.
        unsafe { (self.fns.thread_loop_lock)(self.thread_loop) };
        Locked { fns: self.fns, thread_loop: self.thread_loop }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let fns = self.fns;
        // SAFETY: with the loop stopped no callback runs, so everything here is ours to
        // take down: the listeners first, then the handler (its streams), the proxies,
        // the core, the context, the loop.
        unsafe {
            if !self.thread_loop.is_null() {
                (fns.thread_loop_stop)(self.thread_loop);
            }
            if !self.state.is_null() {
                let state = &mut *self.state;
                let ids: Vec<u32> = state.nodes.keys().copied().collect();
                for id in ids {
                    state.drop_node(id);
                }
                state.handler = None;
                if !state.registry.is_null() {
                    ffi::hook_remove(&mut state.registry_hook);
                    (fns.proxy_destroy)(state.registry);
                }
                ffi::hook_remove(&mut state.core_hook);
                (fns.core_disconnect)(state.pw.core);
            }
            if !self.context.is_null() {
                (fns.context_destroy)(self.context);
            }
            if !self.thread_loop.is_null() {
                (fns.thread_loop_destroy)(self.thread_loop);
            }
            if !self.state.is_null() {
                drop(Box::from_raw(self.state));
            }
        }
    }
}

unsafe extern "C" fn on_done(data: *mut c_void, id: u32, seq: c_int) {
    // SAFETY: `data` is the session's state; the loop is locked while it calls.
    let state = unsafe { &mut *data.cast::<State>() };
    if id == ffi::ID_CORE
        && let Some((pw, handler)) = state.handler()
    {
        handler.done(pw, seq);
    }
}

unsafe extern "C" fn on_error(data: *mut c_void, id: u32, _seq: c_int, res: c_int, message: *const c_char) {
    // SAFETY: as in `on_done`; the message is NUL-terminated or null.
    let (state, message) = unsafe {
        let text = if message.is_null() { String::new() } else { CStr::from_ptr(message).to_string_lossy().into_owned() };
        (&mut *data.cast::<State>(), text)
    };
    // Errors about other objects (a node that went while it was bound) are no failure.
    if id == ffi::ID_CORE
        && let Some((pw, handler)) = state.handler()
    {
        handler.core_error(pw, res, &message);
    }
}

unsafe extern "C" fn on_global(data: *mut c_void, id: u32, _permissions: u32, type_: *const c_char, _version: u32, props: *const SpaDict) {
    // SAFETY: as in `on_done`; the type and props are the event's.
    unsafe {
        let state = &mut *data.cast::<State>();
        if type_.is_null() {
            return;
        }
        let type_ = CStr::from_ptr(type_);
        let props = ffi::dict_items(props);
        if type_ == ffi::TYPE_NODE && is_app_output(&props) && !state.nodes.contains_key(&id) {
            bind_node(state, data, id, &props);
        }
        if let Some((pw, handler)) = state.handler() {
            handler.global(pw, id, type_, &props);
        }
    }
}

/// Bind an app output node and listen for its info.
///
/// # Safety
/// On the loop's thread; `data` is `state`'s pointer.
unsafe fn bind_node(state: &mut State, data: *mut c_void, id: u32, props: &[(String, String)]) {
    // SAFETY: as the caller promises; the registry and the new proxy are live.
    unsafe {
        let Some((RegistryMethods { bind: Some(bind), .. }, object)) = ffi::methods::<RegistryMethods>(state.registry.cast()) else {
            return;
        };
        let proxy = bind(object, id, ffi::TYPE_NODE.as_ptr(), ffi::VERSION_NODE, 0);
        if proxy.is_null() {
            return;
        }
        let Some((NodeMethods { add_listener: Some(add), .. }, node_object)) = ffi::methods::<NodeMethods>(proxy.cast()) else {
            (state.pw.fns.proxy_destroy)(proxy);
            return;
        };
        let serial = prop(props, "object.serial").map(str::to_string);
        let mut watch = Box::new(NodeWatch { hook: SpaHook::new(), state: data.cast(), id, serial, app: None });
        let watch_ptr: *mut NodeWatch = &mut *watch;
        add(node_object, &mut (*watch_ptr).hook, &NODE_EVENTS, watch_ptr.cast());
        state.nodes.insert(id, Node { proxy, watch });
    }
}

unsafe extern "C" fn on_global_remove(data: *mut c_void, id: u32) {
    // SAFETY: as in `on_done`.
    unsafe {
        let state = &mut *data.cast::<State>();
        let app = state.drop_node(id) == Some(true);
        if let Some((pw, handler)) = state.handler() {
            if app {
                handler.node_gone(pw, id);
            }
            handler.global_removed(pw, id);
        }
    }
}

unsafe extern "C" fn on_node_info(data: *mut c_void, info: *const NodeInfo) {
    // SAFETY: `data` is the node's watch, alive while its listener is; its state is the
    // session's; the info is the event's.
    unsafe {
        let (state, id, serial, app) = {
            let watch = &mut *data.cast::<NodeWatch>();
            if watch.app.is_some() || info.is_null() || (*info).props.is_null() {
                return;
            }
            let app = node_app(&ffi::dict_items((*info).props), std::process::id());
            watch.app = Some(app.is_some());
            (watch.state, watch.id, watch.serial.clone(), app)
        };
        if let (Some(app), Some((pw, handler))) = (app, (*state).handler()) {
            handler.app_node(pw, id, serial.as_deref(), &app);
        }
    }
}
