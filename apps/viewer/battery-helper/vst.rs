//! VST3 ABI for a single Battery component in the disposable x64 Wine host.
//! The public interface method order and Windows IID byte order follow the
//! Steinberg VST3 SDK. The NI dispatch contract is specific to Battery 4.
use crate::{reference, stream::Stream};
use core::ffi::c_void;

type Object = *mut c_void;
pub(crate) type Query = unsafe extern "system" fn(Object, *const u8, *mut Object) -> i32;
type RefCount = unsafe extern "system" fn(Object) -> u32;

const COMPONENT_IID: [u8; 16] = [0x31, 0xff, 0x31, 0xe8, 0xd5, 0xf2, 0x01, 0x43, 0x92, 0x8e, 0xbb, 0xee, 0x25, 0x69, 0x78, 0x02];
const NKS_IID: [u8; 16] = [0x45, 0xaf, 0x93, 0x4e, 0x90, 0xa4, 0x68, 0x4c, 0xbf, 0x41, 0xb5, 0x35, 0x44, 0x30, 0x28, 0xae];
const BATTERY_CID: [u8; 16] = *b"NTSVaBb4attery 4";

#[repr(C)]
pub(crate) struct Unknown {
    pub(crate) query: Query,
    pub(crate) add_ref: RefCount,
    pub(crate) release: RefCount,
}

#[repr(C)]
pub(crate) struct Factory(*const FactoryVtbl);

#[repr(C)]
struct FactoryVtbl {
    base: Unknown,
    // getFactoryInfo, countClasses, getClassInfo.
    info: [usize; 3],
    create_instance: unsafe extern "system" fn(*mut Factory, *const u8, *const u8, *mut Object) -> i32,
}

#[repr(C)]
pub(crate) struct Component(*const ComponentVtbl);

#[repr(C)]
struct ComponentVtbl {
    base: Unknown,
    initialize: unsafe extern "system" fn(*mut Component, Object) -> i32,
    terminate: unsafe extern "system" fn(*mut Component) -> i32,
    // getControllerClassId through setState.
    component_methods: [usize; 8],
    get_state: unsafe extern "system" fn(*mut Component, *mut Stream) -> i32,
}

#[repr(C, packed)]
struct Request {
    data: *mut u8,
    size: u64,
    result: i32,
}
const _: () = assert!(size_of::<Request>() == 20);

#[repr(C)]
struct NksVtbl {
    base: Unknown,
    dispatch: unsafe extern "system" fn(Object, i32, u64, *mut Request, f32) -> i64,
}

#[repr(C)]
struct HostVtbl {
    base: Unknown,
    name: unsafe extern "system" fn(Object, *mut u16) -> i32,
    create: unsafe extern "system" fn(Object, *const u8, *const u8, *mut Object) -> i32,
}

pub(crate) const NO_INTERFACE: i32 = 0x80004002u32 as i32;
const FUNKNOWN_IID: [u8; 16] = [0, 0, 0, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46];
const HOST_IID: [u8; 16] = [0xcc, 0x95, 0xe5, 0x58, 0x2d, 0xdb, 0x69, 0x49, 0x8b, 0x6a, 0xaf, 0x8c, 0x36, 0xa6, 0x64, 0xe5];

pub(crate) unsafe fn exposes(this: Object, iid: *const u8, output: *mut Object, implemented: &[u8; 16]) -> i32 {
    unsafe {
        let key = iid.cast::<[u8; 16]>().read_unaligned();
        let supported = key == FUNKNOWN_IID || &key == implemented;
        *output = if supported { this } else { core::ptr::null_mut() };
        if supported { 0 } else { NO_INTERFACE }
    }
}

unsafe extern "system" fn query_host(this: Object, iid: *const u8, out: *mut Object) -> i32 {
    unsafe { exposes(this, iid, out, &HOST_IID) }
}
pub(crate) unsafe extern "system" fn lifetime_held_by_caller(_: Object) -> u32 {
    1
}
unsafe extern "system" fn get_name(_: Object, name: *mut u16) -> i32 {
    let text = b"Deckard Battery helper\0";
    for (index, &byte) in text.iter().enumerate() {
        unsafe { *name.add(index) = u16::from(byte) };
    }
    0
}
unsafe extern "system" fn unsupported(_: Object, _: *const u8, _: *const u8, out: *mut Object) -> i32 {
    unsafe { *out = core::ptr::null_mut() };
    NO_INTERFACE
}

static HOST_VTABLE: HostVtbl = HostVtbl {
    base: Unknown { query: query_host, add_ref: lifetime_held_by_caller, release: lifetime_held_by_caller },
    name: get_name,
    create: unsupported,
};
static HOST: &HostVtbl = &HOST_VTABLE;

pub(crate) unsafe fn initialize(factory: *mut Factory) -> Option<*mut Component> {
    if factory.is_null() {
        return None;
    }
    let mut component = core::ptr::null_mut();
    let result = unsafe { ((*(*factory).0).create_instance)(factory, BATTERY_CID.as_ptr(), COMPONENT_IID.as_ptr(), &mut component) };
    if result != 0 || component.is_null() {
        return None;
    }
    let component = component.cast::<Component>();
    let result = unsafe { ((*(*component).0).initialize)(component, (&raw const HOST).cast_mut().cast()) };
    (result == 0).then_some(component)
}

pub(crate) unsafe fn dispatch(component: *mut Component, bytes: &mut [u8]) -> Result<(), u32> {
    let mut interface: Object = core::ptr::null_mut();
    let code = unsafe { ((*(*component).0).base.query)(component.cast(), NKS_IID.as_ptr(), &mut interface) };
    if code != 0 || interface.is_null() {
        return Err(10);
    }

    let table = unsafe { &**interface.cast::<*const NksVtbl>() };
    let mut request = Request { data: bytes.as_mut_ptr(), size: bytes.len() as u64, result: 0 };
    let handled = unsafe { (table.dispatch)(interface, 0x6e690008, size_of::<Request>() as u64, &mut request, 0.0) };
    unsafe { (table.base.release)(interface) };
    if reference::accepted(handled, request.result) { Ok(()) } else { Err(11) }
}

pub(crate) unsafe fn save_state(component: *mut Component, stream: &mut Stream) -> bool {
    unsafe { ((*(*component).0).get_state)(component, stream) == 0 }
}

pub(crate) unsafe fn terminate(component: *mut Component, factory: *mut Factory) {
    unsafe {
        ((*(*component).0).terminate)(component);
        ((*(*component).0).base.release)(component.cast());
        ((*(*factory).0).base.release)(factory.cast());
    }
}
