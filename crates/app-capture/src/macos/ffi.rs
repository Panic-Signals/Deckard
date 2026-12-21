//! The Core Audio HAL calls the backend uses. All of these exist on macOS 12; the tap
//! calls (14.2+) are looked up at run time instead (`TapFns`).

use std::ffi::c_void;
use std::mem::{MaybeUninit, size_of};
use std::ptr;

pub type AudioObjectId = u32;
pub type OsStatus = i32;

pub const SYSTEM_OBJECT: AudioObjectId = 1;

const fn fourcc(s: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*s)
}

pub const SCOPE_GLOBAL: u32 = fourcc(b"glob");
pub const ELEMENT_MAIN: u32 = 0;

pub const HARDWARE_PROCESS_OBJECT_LIST: u32 = fourcc(b"prs#");
pub const HARDWARE_TRANSLATE_PID_TO_PROCESS_OBJECT: u32 = fourcc(b"id2p");
pub const PROCESS_PID: u32 = fourcc(b"ppid");
pub const PROCESS_BUNDLE_ID: u32 = fourcc(b"pbid");
pub const PROCESS_IS_RUNNING_OUTPUT: u32 = fourcc(b"piro");
pub const TAP_FORMAT: u32 = fourcc(b"tfmt");

pub const FORMAT_LINEAR_PCM: u32 = fourcc(b"lpcm");
pub const FORMAT_FLAG_IS_FLOAT: u32 = 1 << 0;

/// `kAudioHardwareIllegalOperationError` and `kAudioDevicePermissionsError`: what tap
/// creation returns when the user hasn't allowed audio capture.
pub const ILLEGAL_OPERATION: OsStatus = fourcc(b"nope") as OsStatus;
pub const PERMISSIONS: OsStatus = fourcc(b"!hog") as OsStatus;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct PropertyAddress {
    pub selector: u32,
    pub scope: u32,
    pub element: u32,
}

impl PropertyAddress {
    pub const fn global(selector: u32) -> Self {
        PropertyAddress { selector, scope: SCOPE_GLOBAL, element: ELEMENT_MAIN }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct StreamDescription {
    pub sample_rate: f64,
    pub format_id: u32,
    pub format_flags: u32,
    pub bytes_per_packet: u32,
    pub frames_per_packet: u32,
    pub bytes_per_frame: u32,
    pub channels_per_frame: u32,
    pub bits_per_channel: u32,
    pub reserved: u32,
}

#[repr(C)]
pub struct AudioBuffer {
    pub channels: u32,
    pub byte_size: u32,
    pub data: *mut c_void,
}

#[repr(C)]
pub struct AudioBufferList {
    pub count: u32,
    pub buffers: [AudioBuffer; 1],
}

impl AudioBufferList {
    /// # Safety
    /// `list` is a buffer list the HAL handed to an IO proc (or null).
    pub unsafe fn buffers<'a>(list: *const AudioBufferList) -> &'a [AudioBuffer] {
        if list.is_null() {
            return &[];
        }
        // SAFETY: the HAL's list holds `count` buffers laid out after `count`.
        unsafe { std::slice::from_raw_parts((*list).buffers.as_ptr(), (*list).count as usize) }
    }
}

pub type IoProc = unsafe extern "C" fn(
    device: AudioObjectId,
    now: *const c_void,
    input: *const AudioBufferList,
    input_time: *const c_void,
    output: *mut AudioBufferList,
    output_time: *const c_void,
    client: *mut c_void,
) -> OsStatus;
pub type IoProcId = *mut c_void;

pub type ListenerProc =
    unsafe extern "C" fn(object: AudioObjectId, count: u32, addresses: *const PropertyAddress, client: *mut c_void) -> OsStatus;

#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C" {
    pub fn AudioObjectGetPropertyDataSize(
        object: AudioObjectId,
        address: *const PropertyAddress,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: *mut u32,
    ) -> OsStatus;
    pub fn AudioObjectGetPropertyData(
        object: AudioObjectId,
        address: *const PropertyAddress,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: *mut u32,
        data: *mut c_void,
    ) -> OsStatus;
    pub fn AudioObjectAddPropertyListener(
        object: AudioObjectId,
        address: *const PropertyAddress,
        listener: ListenerProc,
        client: *mut c_void,
    ) -> OsStatus;
    pub fn AudioObjectRemovePropertyListener(
        object: AudioObjectId,
        address: *const PropertyAddress,
        listener: ListenerProc,
        client: *mut c_void,
    ) -> OsStatus;
    /// `description` is a `CFDictionaryRef`.
    pub fn AudioHardwareCreateAggregateDevice(description: *const c_void, device: *mut AudioObjectId) -> OsStatus;
    pub fn AudioHardwareDestroyAggregateDevice(device: AudioObjectId) -> OsStatus;
    pub fn AudioDeviceCreateIOProcID(device: AudioObjectId, proc_: IoProc, client: *mut c_void, id: *mut IoProcId) -> OsStatus;
    pub fn AudioDeviceDestroyIOProcID(device: AudioObjectId, id: IoProcId) -> OsStatus;
    pub fn AudioDeviceStart(device: AudioObjectId, id: IoProcId) -> OsStatus;
    pub fn AudioDeviceStop(device: AudioObjectId, id: IoProcId) -> OsStatus;
}

/// `AudioHardwareCreateProcessTap` and `AudioHardwareDestroyProcessTap` (macOS 14.2+).
#[derive(Clone, Copy)]
pub struct TapFns {
    /// `(CATapDescription *, AudioObjectID *) -> OSStatus`
    pub create: unsafe extern "C" fn(*mut c_void, *mut AudioObjectId) -> OsStatus,
    pub destroy: unsafe extern "C" fn(AudioObjectId) -> OsStatus,
}

impl TapFns {
    pub fn load() -> Option<TapFns> {
        // SAFETY: dlsym with RTLD_DEFAULT and NUL-terminated names; the symbols, when
        // present, have exactly these C signatures (AudioHardwareTapping.h).
        unsafe {
            let create = libc::dlsym(libc::RTLD_DEFAULT, c"AudioHardwareCreateProcessTap".as_ptr());
            let destroy = libc::dlsym(libc::RTLD_DEFAULT, c"AudioHardwareDestroyProcessTap".as_ptr());
            if create.is_null() || destroy.is_null() {
                return None;
            }
            Some(TapFns {
                create: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void, *mut AudioObjectId) -> OsStatus>(create),
                destroy: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(AudioObjectId) -> OsStatus>(destroy),
            })
        }
    }
}

/// A fixed-size property.
pub fn get<T: Copy>(object: AudioObjectId, selector: u32) -> Result<T, OsStatus> {
    get_with(object, selector, &[] as &[u8])
}

/// A fixed-size property, asked with a qualifier.
pub fn get_with<T: Copy, Q>(object: AudioObjectId, selector: u32, qualifier: &[Q]) -> Result<T, OsStatus> {
    let address = PropertyAddress::global(selector);
    let mut out = MaybeUninit::<T>::zeroed();
    let mut size = size_of::<T>() as u32;
    // SAFETY: `out` has room for `size` bytes; the qualifier slice is valid.
    let status = unsafe {
        AudioObjectGetPropertyData(
            object,
            &address,
            size_of_val(qualifier) as u32,
            if qualifier.is_empty() { ptr::null() } else { qualifier.as_ptr().cast() },
            &mut size,
            out.as_mut_ptr().cast(),
        )
    };
    if status != 0 {
        return Err(status);
    }
    // SAFETY: zeroed, then filled by the HAL; every T used here is plain data.
    Ok(unsafe { out.assume_init() })
}

/// An array property of `u32`s (object IDs).
pub fn get_ids(object: AudioObjectId, selector: u32) -> Result<Vec<AudioObjectId>, OsStatus> {
    let address = PropertyAddress::global(selector);
    let mut size = 0u32;
    // SAFETY: a size query with no qualifier.
    let status = unsafe { AudioObjectGetPropertyDataSize(object, &address, 0, ptr::null(), &mut size) };
    if status != 0 {
        return Err(status);
    }
    let mut ids = vec![0u32; size as usize / size_of::<u32>()];
    let mut size = (ids.len() * size_of::<u32>()) as u32;
    // SAFETY: `ids` has room for `size` bytes.
    let status = unsafe { AudioObjectGetPropertyData(object, &address, 0, ptr::null(), &mut size, ids.as_mut_ptr().cast()) };
    if status != 0 {
        return Err(status);
    }
    ids.truncate(size as usize / size_of::<u32>());
    Ok(ids)
}

/// An OSStatus as its four characters when it is one, else the number.
pub fn status_text(status: OsStatus) -> String {
    let b = (status as u32).to_be_bytes();
    if b.iter().all(|c| c.is_ascii_graphic() || *c == b' ') { format!("'{}'", String::from_utf8_lossy(&b)) } else { status.to_string() }
}
