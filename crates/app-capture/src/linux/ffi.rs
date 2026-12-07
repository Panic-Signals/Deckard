//! libpipewire-0.3, opened at run time (no link-time dependency, so DECKARD starts on a
//! system without it), and the C structs DECKARD reads or hands it.
//!
//! The layouts and version numbers are PipeWire 0.3.48's (Ubuntu 22.04), declared by
//! hand: spa/utils/hook.h, spa/utils/dict.h, spa/buffer/buffer.h, pipewire/core.h,
//! pipewire/node.h and pipewire/stream.h. Every events table is given at the lowest
//! version that has the callbacks used, so newer libraries read no further than these
//! declarations. Method tables are read only up to the method called.

use libloading::Library;
use std::ffi::{CStr, c_char, c_int, c_void};
use std::sync::OnceLock;

pub const NOT_RUNNING: &str = "PipeWire isn't running";

/// `PW_ID_CORE` / `PW_ID_ANY`.
pub const ID_CORE: u32 = 0;
pub const ID_ANY: u32 = 0xffff_ffff;
/// `PW_VERSION_REGISTRY` and `PW_VERSION_NODE` (the interface versions bound).
pub const VERSION_REGISTRY: u32 = 3;
pub const VERSION_NODE: u32 = 3;
pub const TYPE_NODE: &CStr = c"PipeWire:Interface:Node";
pub const TYPE_LINK: &CStr = c"PipeWire:Interface:Link";
/// `SPA_ID_INVALID`: what `pw_stream_get_node_id` gives before the node is bound.
pub const ID_INVALID: u32 = 0xffff_ffff;
/// `SPA_DIRECTION_INPUT`: a capture stream.
pub const DIRECTION_INPUT: u32 = 0;
/// `enum pw_stream_flags`.
pub const STREAM_FLAG_AUTOCONNECT: u32 = 1 << 0;
pub const STREAM_FLAG_MAP_BUFFERS: u32 = 1 << 2;
pub const STREAM_FLAG_RT_PROCESS: u32 = 1 << 4;
pub const STREAM_FLAG_DONT_RECONNECT: u32 = 1 << 7;
/// `PW_STREAM_STATE_ERROR` / `PW_STREAM_STATE_STREAMING`.
pub const STREAM_STATE_ERROR: c_int = -1;
pub const STREAM_STATE_STREAMING: c_int = 3;

// Opaque handles.
pub enum ThreadLoop {}
pub enum Loop {}
pub enum Context {}
pub enum Core {}
pub enum Properties {}
pub enum Stream {}
pub enum Proxy {}
pub enum Pod {}

#[repr(C)]
pub struct SpaList {
    pub next: *mut SpaList,
    pub prev: *mut SpaList,
}

#[repr(C)]
pub struct SpaCallbacks {
    pub funcs: *const c_void,
    pub data: *mut c_void,
}

/// What every PipeWire object pointer (`pw_core *`, `pw_registry *`, `pw_node *`)
/// points at: its method table and the object the methods take.
#[repr(C)]
pub struct SpaInterface {
    pub type_: *const c_char,
    pub version: u32,
    pub cb: SpaCallbacks,
}

#[repr(C)]
pub struct SpaHook {
    pub link: SpaList,
    pub cb: SpaCallbacks,
    pub removed: Option<unsafe extern "C" fn(*mut SpaHook)>,
    pub priv_: *mut c_void,
}

impl SpaHook {
    /// Unlinked, as `spa_hook_list_append` expects (it zeroes it anyway).
    pub const fn new() -> SpaHook {
        SpaHook {
            link: SpaList { next: std::ptr::null_mut(), prev: std::ptr::null_mut() },
            cb: SpaCallbacks { funcs: std::ptr::null(), data: std::ptr::null_mut() },
            removed: None,
            priv_: std::ptr::null_mut(),
        }
    }
}

/// `spa_hook_remove` (inline in the headers): unlink, then tell its owner.
///
/// # Safety
/// `hook` is unlinked or linked into a live list, and nothing walks that list at the
/// same time (the thread loop is locked or stopped).
pub unsafe fn hook_remove(hook: *mut SpaHook) {
    // SAFETY: as the caller promises.
    unsafe {
        let link = &mut (*hook).link;
        if !link.prev.is_null() && !link.next.is_null() {
            (*link.prev).next = link.next;
            (*link.next).prev = link.prev;
            link.prev = std::ptr::null_mut();
            link.next = std::ptr::null_mut();
        }
        if let Some(removed) = (*hook).removed {
            removed(hook);
        }
    }
}

#[repr(C)]
pub struct SpaDictItem {
    pub key: *const c_char,
    pub value: *const c_char,
}

#[repr(C)]
pub struct SpaDict {
    pub flags: u32,
    pub n_items: u32,
    pub items: *const SpaDictItem,
}

/// A dictionary's items as owned strings (an absent one is empty).
///
/// # Safety
/// `dict` is null or a valid `spa_dict`.
pub unsafe fn dict_items(dict: *const SpaDict) -> Vec<(String, String)> {
    let text = |p: *const c_char| {
        if p.is_null() {
            String::new()
        } else {
            // SAFETY: a NUL-terminated string of the dictionary.
            unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
        }
    };
    // SAFETY: as the caller promises; `items` holds `n_items` items.
    unsafe {
        if dict.is_null() || (*dict).items.is_null() {
            return Vec::new();
        }
        std::slice::from_raw_parts((*dict).items, (*dict).n_items as usize).iter().map(|i| (text(i.key), text(i.value))).collect()
    }
}

/// `struct pw_core_methods`, up to `get_registry`.
#[repr(C)]
pub struct CoreMethods {
    pub version: u32,
    pub add_listener: Option<unsafe extern "C" fn(*mut c_void, *mut SpaHook, *const CoreEvents, *mut c_void) -> c_int>,
    pub hello: *const c_void,
    pub sync: Option<unsafe extern "C" fn(*mut c_void, u32, c_int) -> c_int>,
    pub pong: *const c_void,
    pub error: *const c_void,
    pub get_registry: Option<unsafe extern "C" fn(*mut c_void, u32, usize) -> *mut Proxy>,
}

/// `struct pw_core_events`, version 0 (`PW_VERSION_CORE_EVENTS` at 0.3.48).
#[repr(C)]
pub struct CoreEvents {
    pub version: u32,
    pub info: Option<unsafe extern "C" fn(*mut c_void, *const c_void)>,
    pub done: Option<unsafe extern "C" fn(*mut c_void, u32, c_int)>,
    pub ping: Option<unsafe extern "C" fn(*mut c_void, u32, c_int)>,
    pub error: Option<unsafe extern "C" fn(*mut c_void, u32, c_int, c_int, *const c_char)>,
    pub remove_id: Option<unsafe extern "C" fn(*mut c_void, u32)>,
    pub bound_id: Option<unsafe extern "C" fn(*mut c_void, u32, u32)>,
    pub add_mem: Option<unsafe extern "C" fn(*mut c_void, u32, u32, c_int, u32)>,
    pub remove_mem: Option<unsafe extern "C" fn(*mut c_void, u32)>,
}

/// `struct pw_registry_methods`, up to `bind`.
#[repr(C)]
pub struct RegistryMethods {
    pub version: u32,
    pub add_listener: Option<unsafe extern "C" fn(*mut c_void, *mut SpaHook, *const RegistryEvents, *mut c_void) -> c_int>,
    pub bind: Option<unsafe extern "C" fn(*mut c_void, u32, *const c_char, u32, usize) -> *mut Proxy>,
}

/// `struct pw_registry_events`, version 0 (`PW_VERSION_REGISTRY_EVENTS`).
#[repr(C)]
pub struct RegistryEvents {
    pub version: u32,
    pub global: Option<unsafe extern "C" fn(*mut c_void, u32, u32, *const c_char, u32, *const SpaDict)>,
    pub global_remove: Option<unsafe extern "C" fn(*mut c_void, u32)>,
}

/// `struct pw_node_methods`, up to `add_listener`.
#[repr(C)]
pub struct NodeMethods {
    pub version: u32,
    pub add_listener: Option<unsafe extern "C" fn(*mut c_void, *mut SpaHook, *const NodeEvents, *mut c_void) -> c_int>,
}

/// `struct pw_node_events`, version 0 (`PW_VERSION_NODE_EVENTS`).
#[repr(C)]
pub struct NodeEvents {
    pub version: u32,
    pub info: Option<unsafe extern "C" fn(*mut c_void, *const NodeInfo)>,
    pub param: Option<unsafe extern "C" fn(*mut c_void, c_int, u32, u32, u32, *const Pod)>,
}

/// `struct pw_node_info`.
#[repr(C)]
pub struct NodeInfo {
    pub id: u32,
    pub max_input_ports: u32,
    pub max_output_ports: u32,
    pub change_mask: u64,
    pub n_input_ports: u32,
    pub n_output_ports: u32,
    pub state: c_int,
    pub error: *const c_char,
    pub props: *const SpaDict,
    pub params: *const c_void,
    pub n_params: u32,
}

/// `struct pw_stream_events` as of version 0: `destroy` to `drained`. (0.3.48's
/// `PW_VERSION_STREAM_EVENTS` is 2, adding `command` (0.3.39) and `trigger_done`
/// (0.3.40), which DECKARD doesn't use; asking for 0 works with every 0.3.)
#[repr(C)]
pub struct StreamEvents {
    pub version: u32,
    pub destroy: Option<unsafe extern "C" fn(*mut c_void)>,
    pub state_changed: Option<unsafe extern "C" fn(*mut c_void, c_int, c_int, *const c_char)>,
    pub control_info: Option<unsafe extern "C" fn(*mut c_void, u32, *const c_void)>,
    pub io_changed: Option<unsafe extern "C" fn(*mut c_void, u32, *mut c_void, u32)>,
    pub param_changed: Option<unsafe extern "C" fn(*mut c_void, u32, *const Pod)>,
    pub add_buffer: Option<unsafe extern "C" fn(*mut c_void, *mut PwBuffer)>,
    pub remove_buffer: Option<unsafe extern "C" fn(*mut c_void, *mut PwBuffer)>,
    pub process: Option<unsafe extern "C" fn(*mut c_void)>,
    pub drained: Option<unsafe extern "C" fn(*mut c_void)>,
}

/// `struct pw_buffer`, up to `user_data` (later versions add fields after it).
#[repr(C)]
pub struct PwBuffer {
    pub buffer: *mut SpaBuffer,
    pub user_data: *mut c_void,
}

#[repr(C)]
pub struct SpaBuffer {
    pub n_metas: u32,
    pub n_datas: u32,
    pub metas: *mut c_void,
    pub datas: *mut SpaData,
}

#[repr(C)]
pub struct SpaData {
    pub type_: u32,
    pub flags: u32,
    pub fd: i64,
    pub mapoffset: u32,
    pub maxsize: u32,
    pub data: *mut c_void,
    pub chunk: *mut SpaChunk,
}

#[repr(C)]
pub struct SpaChunk {
    pub offset: u32,
    pub size: u32,
    pub stride: i32,
    pub flags: i32,
}

// 64-bit Linux layouts, as the C compiler lays out the 0.3.48 headers.
#[cfg(target_pointer_width = "64")]
const _: () = {
    use std::mem::{offset_of, size_of};
    assert!(size_of::<SpaList>() == 16);
    assert!(size_of::<SpaCallbacks>() == 16);
    assert!(size_of::<SpaInterface>() == 32);
    assert!(offset_of!(SpaInterface, cb) == 16);
    assert!(size_of::<SpaHook>() == 48);
    assert!(size_of::<SpaDictItem>() == 16);
    assert!(size_of::<SpaDict>() == 16);
    assert!(offset_of!(SpaDict, items) == 8);
    assert!(offset_of!(CoreMethods, sync) == 24);
    assert!(offset_of!(CoreMethods, get_registry) == 48);
    assert!(size_of::<CoreEvents>() == 72);
    assert!(offset_of!(CoreEvents, done) == 16);
    assert!(offset_of!(CoreEvents, error) == 32);
    assert!(offset_of!(RegistryMethods, bind) == 16);
    assert!(size_of::<RegistryEvents>() == 24);
    assert!(offset_of!(NodeMethods, add_listener) == 8);
    assert!(size_of::<NodeEvents>() == 24);
    assert!(offset_of!(NodeInfo, change_mask) == 16);
    assert!(offset_of!(NodeInfo, state) == 32);
    assert!(offset_of!(NodeInfo, props) == 48);
    assert!(size_of::<NodeInfo>() == 72);
    assert!(offset_of!(StreamEvents, state_changed) == 16);
    assert!(offset_of!(StreamEvents, process) == 64);
    assert!(size_of::<StreamEvents>() == 80);
    assert!(size_of::<SpaBuffer>() == 24);
    assert!(offset_of!(SpaBuffer, datas) == 16);
    assert!(size_of::<SpaData>() == 40);
    assert!(offset_of!(SpaData, maxsize) == 20);
    assert!(offset_of!(SpaData, data) == 24);
    assert!(offset_of!(SpaData, chunk) == 32);
    assert!(size_of::<SpaChunk>() == 16);
};

macro_rules! functions {
    ($($field:ident = $symbol:literal: $ty:ty;)*) => {
        /// The libpipewire functions DECKARD calls.
        pub struct Fns {
            $(pub $field: $ty,)*
        }

        impl Fns {
            /// # Safety
            /// `lib` is libpipewire-0.3, whose symbols have these C signatures.
            unsafe fn get(lib: &Library) -> Result<Fns, libloading::Error> {
                // SAFETY: as the caller promises.
                unsafe { Ok(Fns { $($field: *lib.get::<$ty>($symbol)?,)* }) }
            }
        }
    };
}

functions! {
    init = b"pw_init\0": unsafe extern "C" fn(*mut c_int, *mut *mut *mut c_char);
    thread_loop_new = b"pw_thread_loop_new\0": unsafe extern "C" fn(*const c_char, *const SpaDict) -> *mut ThreadLoop;
    thread_loop_start = b"pw_thread_loop_start\0": unsafe extern "C" fn(*mut ThreadLoop) -> c_int;
    thread_loop_stop = b"pw_thread_loop_stop\0": unsafe extern "C" fn(*mut ThreadLoop);
    thread_loop_lock = b"pw_thread_loop_lock\0": unsafe extern "C" fn(*mut ThreadLoop);
    thread_loop_unlock = b"pw_thread_loop_unlock\0": unsafe extern "C" fn(*mut ThreadLoop);
    thread_loop_destroy = b"pw_thread_loop_destroy\0": unsafe extern "C" fn(*mut ThreadLoop);
    thread_loop_get_loop = b"pw_thread_loop_get_loop\0": unsafe extern "C" fn(*mut ThreadLoop) -> *mut Loop;
    context_new = b"pw_context_new\0": unsafe extern "C" fn(*mut Loop, *mut Properties, usize) -> *mut Context;
    context_connect = b"pw_context_connect\0": unsafe extern "C" fn(*mut Context, *mut Properties, usize) -> *mut Core;
    context_destroy = b"pw_context_destroy\0": unsafe extern "C" fn(*mut Context);
    core_disconnect = b"pw_core_disconnect\0": unsafe extern "C" fn(*mut Core) -> c_int;
    proxy_destroy = b"pw_proxy_destroy\0": unsafe extern "C" fn(*mut Proxy);
    properties_new_dict = b"pw_properties_new_dict\0": unsafe extern "C" fn(*const SpaDict) -> *mut Properties;
    stream_new = b"pw_stream_new\0": unsafe extern "C" fn(*mut Core, *const c_char, *mut Properties) -> *mut Stream;
    stream_add_listener = b"pw_stream_add_listener\0":
        unsafe extern "C" fn(*mut Stream, *mut SpaHook, *const StreamEvents, *mut c_void);
    stream_connect = b"pw_stream_connect\0": unsafe extern "C" fn(*mut Stream, u32, u32, u32, *mut *const Pod, u32) -> c_int;
    stream_disconnect = b"pw_stream_disconnect\0": unsafe extern "C" fn(*mut Stream) -> c_int;
    stream_destroy = b"pw_stream_destroy\0": unsafe extern "C" fn(*mut Stream);
    stream_get_node_id = b"pw_stream_get_node_id\0": unsafe extern "C" fn(*mut Stream) -> u32;
    stream_dequeue_buffer = b"pw_stream_dequeue_buffer\0": unsafe extern "C" fn(*mut Stream) -> *mut PwBuffer;
    stream_queue_buffer = b"pw_stream_queue_buffer\0": unsafe extern "C" fn(*mut Stream, *mut PwBuffer) -> c_int;
}

struct Loaded {
    // Kept open for the process's life: PipeWire's threads run its code.
    _lib: Library,
    fns: Fns,
}

static LOADED: OnceLock<Option<Loaded>> = OnceLock::new();

/// libpipewire, opened and initialised once.
pub fn load() -> Result<&'static Fns, String> {
    let loaded = LOADED.get_or_init(|| {
        // SAFETY: opening libpipewire runs its initialisers, which are sound to run;
        // its symbols have the signatures declared above.
        unsafe {
            let lib = Library::new("libpipewire-0.3.so.0").ok()?;
            let fns = Fns::get(&lib).ok()?;
            (fns.init)(std::ptr::null_mut(), std::ptr::null_mut());
            Some(Loaded { _lib: lib, fns })
        }
    });
    loaded.as_ref().map(|l| &l.fns).ok_or_else(|| NOT_RUNNING.into())
}

/// The method table and object behind a PipeWire object pointer.
///
/// # Safety
/// `object` is a live `pw_core`, `pw_registry` or `pw_node` whose methods are `M`.
pub unsafe fn methods<M>(object: *mut c_void) -> Option<(&'static M, *mut c_void)> {
    // SAFETY: as the caller promises: the object begins with its `spa_interface`.
    unsafe {
        let iface = object.cast::<SpaInterface>();
        let funcs = (*iface).cb.funcs.cast::<M>();
        funcs.as_ref().map(|m| (m, (*iface).cb.data))
    }
}
