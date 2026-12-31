//! A VST3 IBStream with bounded writes to the viewer's private reply file.
use crate::{Handle, vst};
use core::ffi::c_void;

const LIMIT: i64 = 64 * 1024 * 1024;
const INVALID: i32 = 0x80070057u32 as i32;
const FAIL: i32 = 0x80004005u32 as i32;
const STREAM_IID: [u8; 16] = [0xa2, 0x6e, 0xbf, 0xc3, 0x97, 0x30, 0x52, 0x47, 0x9b, 0x6b, 0xf9, 0x90, 0x1e, 0xe3, 0x3e, 0x9b];

#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    fn CreateFileW(path: *const u16, access: u32, share: u32, security: Handle, creation: u32, flags: u32, template: Handle) -> Handle;
    fn ReadFile(file: Handle, buf: *mut u8, size: u32, count: *mut u32, overlapped: Handle) -> i32;
    fn WriteFile(file: Handle, buf: *const u8, size: u32, count: *mut u32, overlapped: Handle) -> i32;
    fn SetFilePointerEx(file: Handle, distance: i64, result: *mut i64, mode: u32) -> i32;
    fn GetFileSizeEx(file: Handle, size: *mut i64) -> i32;
}

pub(crate) struct File(Handle);

impl File {
    pub(crate) fn open(path: *const u16, output: bool) -> Option<Self> {
        let (access, share, creation) = if output { (0xc0000000, 0, 1) } else { (0x80000000, 1, 3) };
        let file = unsafe { CreateFileW(path, access, share, core::ptr::null_mut(), creation, 0x80, core::ptr::null_mut()) };
        (file as isize != -1).then(|| Self(file))
    }
    pub(crate) fn read(&self, bytes: &mut [u8]) -> Option<u32> {
        let mut count = 0;
        let ok = unsafe { ReadFile(self.0, bytes.as_mut_ptr(), bytes.len() as u32, &mut count, core::ptr::null_mut()) };
        (ok != 0).then_some(count)
    }
    fn seek(&self, offset: i64, mode: u32) -> Option<i64> {
        let mut position = 0;
        let ok = unsafe { SetFilePointerEx(self.0, offset, &mut position, mode) };
        (ok != 0).then_some(position)
    }
    fn len(&self) -> Option<i64> {
        let mut size = 0;
        let ok = unsafe { GetFileSizeEx(self.0, &mut size) };
        (ok != 0).then_some(size)
    }
}
impl Drop for File {
    fn drop(&mut self) {
        unsafe { crate::CloseHandle(self.0) };
    }
}

#[repr(C)]
pub(crate) struct Stream {
    vtable: &'static StreamVtbl,
    file: File,
    failed: bool,
}
impl Stream {
    pub(crate) fn new(file: File) -> Self {
        Self { vtable: &VTABLE, file, failed: false }
    }
    pub(crate) fn complete(&self) -> bool {
        !self.failed && self.file.len().is_some_and(|len| (1..=LIMIT).contains(&len))
    }
}

type Span = unsafe extern "system" fn(*mut Stream, *mut u8, i32, *mut i32) -> i32;
#[repr(C)]
struct StreamVtbl {
    base: vst::Unknown,
    read: Span,
    write: Span,
    seek: unsafe extern "system" fn(*mut Stream, i64, i32, *mut i64) -> i32,
    tell: unsafe extern "system" fn(*mut Stream, *mut i64) -> i32,
}

unsafe extern "system" fn query(this: *mut c_void, iid: *const u8, out: *mut *mut c_void) -> i32 {
    unsafe { vst::exposes(this, iid, out, &STREAM_IID) }
}
unsafe extern "system" fn read(this: *mut Stream, buffer: *mut u8, size: i32, read: *mut i32) -> i32 {
    if size < 0 || (size != 0 && buffer.is_null()) {
        return INVALID;
    }
    let mut count = 0;
    let ok = size == 0 || unsafe { ReadFile((*this).file.0, buffer, size as u32, &mut count, core::ptr::null_mut()) } != 0;
    if !read.is_null() {
        unsafe { *read = count as i32 };
    }
    if ok { 0 } else { FAIL }
}
unsafe extern "system" fn write(this: *mut Stream, buffer: *mut u8, size: i32, written: *mut i32) -> i32 {
    let stream = unsafe { &mut *this };
    let mut count = 0;
    let valid =
        size >= 0 && (size == 0 || !buffer.is_null()) && stream.file.seek(0, 1).is_some_and(|start| start + i64::from(size) <= LIMIT);
    let ok = valid && (size == 0 || unsafe { WriteFile(stream.file.0, buffer, size as u32, &mut count, core::ptr::null_mut()) } != 0);
    if !written.is_null() {
        unsafe { *written = count as i32 };
    }
    if ok && count == size as u32 {
        0
    } else {
        stream.failed = true;
        FAIL
    }
}
unsafe extern "system" fn seek(this: *mut Stream, offset: i64, mode: i32, result: *mut i64) -> i32 {
    let stream = unsafe { &mut *this };
    let base = match mode {
        0 => Some(0),
        1 => stream.file.seek(0, 1),
        2 => stream.file.len(),
        _ => None,
    };
    let position = base.and_then(|base| base.checked_add(offset)).filter(|n| (0..=LIMIT).contains(n));
    let Some(position) = position.and_then(|n| stream.file.seek(n, 0)) else {
        stream.failed = true;
        return INVALID;
    };
    if !result.is_null() {
        unsafe { *result = position };
    }
    0
}
unsafe extern "system" fn tell(this: *mut Stream, result: *mut i64) -> i32 {
    unsafe { seek(this, 0, 1, result) }
}
static VTABLE: StreamVtbl = StreamVtbl {
    base: vst::Unknown { query, add_ref: vst::lifetime_held_by_caller, release: vst::lifetime_held_by_caller },
    read,
    write,
    seek,
    tell,
};
