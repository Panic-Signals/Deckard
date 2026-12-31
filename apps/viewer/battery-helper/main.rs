//! An x64 Windows console executable built with rustc's bundled linker. It
//! only needs Windows system DLLs (provided by Wine), and runs one import on
//! the same thread that initializes Battery. It has no audio callback.
#![no_std]
#![no_main]

mod reference;
mod stream;
mod vst;

use core::ffi::{CStr, c_void};
use stream::File;

type Handle = *mut c_void;

const MAX_PATH: usize = 32767;
const SCRATCH: usize = MAX_PATH * 3 + 32;

#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    fn GetCommandLineW() -> *const u16;
    fn ExitProcess(code: u32) -> !;
    fn TerminateProcess(process: Handle, code: u32) -> i32;
    fn GetCurrentProcess() -> Handle;
    fn LoadLibraryExW(path: *const u16, reserved: Handle, flags: u32) -> Handle;
    fn GetProcAddress(module: Handle, name: *const u8) -> *mut c_void;
    fn VirtualAlloc(address: Handle, size: usize, alloc: u32, protect: u32) -> Handle;
    fn CreateThread(
        attributes: Handle,
        stack: usize,
        start: extern "system" fn(Handle) -> u32,
        parameter: Handle,
        flags: u32,
        id: *mut u32,
    ) -> Handle;
    fn CloseHandle(handle: Handle) -> i32;
    fn Sleep(ms: u32);
    fn WideCharToMultiByte(
        page: u32,
        flags: u32,
        text: *const u16,
        length: i32,
        out: *mut u8,
        capacity: i32,
        default: *const u8,
        used: *mut i32,
    ) -> i32;
}

#[link(name = "shell32", kind = "raw-dylib")]
unsafe extern "system" {
    fn CommandLineToArgvW(command: *const u16, count: *mut i32) -> *const *const u16;
}

#[link(name = "ole32", kind = "raw-dylib")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: Handle, flags: u32) -> i32;
    fn CoUninitialize();
}

#[panic_handler]
fn abort(_: &core::panic::PanicInfo<'_>) -> ! {
    unsafe { ExitProcess(1) }
}

extern "system" fn watchdog(_: Handle) -> u32 {
    unsafe {
        // Covers an abruptly closed viewer as well as a stuck native callback.
        Sleep(60_000);
        TerminateProcess(GetCurrentProcess(), 16);
        ExitProcess(16);
    }
}

fn lookup(module: Handle, symbol: &CStr) -> *mut c_void {
    unsafe { GetProcAddress(module, symbol.as_ptr().cast()) }
}

unsafe fn run() -> Result<(), u32> {
    let mut count = 0;
    let argv = unsafe { CommandLineToArgvW(GetCommandLineW(), &mut count) };
    if argv.is_null() || count != 4 {
        return Err(2);
    }
    let [module_path, kit_path, output_path] = unsafe { [*argv.add(1), *argv.add(2), *argv.add(3)] };
    let scratch = unsafe { VirtualAlloc(core::ptr::null_mut(), SCRATCH * 2, 0x3000, 4) }.cast::<u8>();
    if scratch.is_null() {
        return Err(3);
    }
    let (path, reference) = unsafe { core::slice::from_raw_parts_mut(scratch, SCRATCH * 2) }.split_at_mut(SCRATCH);
    let path_len = unsafe {
        WideCharToMultiByte(65001, 0x80, kit_path, -1, path.as_mut_ptr(), SCRATCH as i32, core::ptr::null(), core::ptr::null_mut())
    };
    if path_len <= 1 {
        return Err(4);
    }
    let input = File::open(kit_path, false).ok_or(4u32)?;
    let mut header = [0; reference::HEADER_LEN];
    if input.read(&mut header) != Some(header.len() as u32) {
        return Err(5);
    }
    drop(input);
    let len = reference::encode(&header, &path[..path_len as usize - 1], reference).ok_or(5u32)?;

    if unsafe { CoInitializeEx(core::ptr::null_mut(), 2) } < 0 {
        return Err(6);
    }
    let module = unsafe { LoadLibraryExW(module_path, core::ptr::null_mut(), 8) }; // LOAD_WITH_ALTERED_SEARCH_PATH
    if module.is_null() {
        return Err(7);
    }
    let init = lookup(module, c"InitDll");
    if !init.is_null() {
        let init: unsafe extern "system" fn() -> bool = unsafe { core::mem::transmute(init) };
        if !unsafe { init() } {
            return Err(7);
        }
    }
    let get_factory = lookup(module, c"GetPluginFactory");
    if get_factory.is_null() {
        return Err(8);
    }
    let get_factory: unsafe extern "system" fn() -> *mut vst::Factory = unsafe { core::mem::transmute(get_factory) };
    let factory = unsafe { get_factory() };
    let component = unsafe { vst::initialize(factory) }.ok_or(9u32)?;
    let result = (|| {
        unsafe { vst::dispatch(component, &mut reference[..len]) }?;
        let file = File::open(output_path, true).ok_or(13u32)?;
        let mut stream = stream::Stream::new(file);
        if !unsafe { vst::save_state(component, &mut stream) } || !stream.complete() {
            return Err(14);
        }
        Ok(())
    })();
    unsafe {
        vst::terminate(component, factory);
        CoUninitialize();
    }
    result
}

#[unsafe(no_mangle)]
extern "system" fn mainCRTStartup() -> ! {
    unsafe {
        let watchdog = CreateThread(core::ptr::null_mut(), 0, watchdog, core::ptr::null_mut(), 0, core::ptr::null_mut());
        if watchdog.is_null() {
            ExitProcess(3);
        }
        CloseHandle(watchdog);
        ExitProcess(run().err().unwrap_or(0))
    }
}

// rustc lowers core copies and comparisons to these standard Windows imports.
#[allow(dead_code)]
#[link(name = "msvcrt", kind = "raw-dylib")]
unsafe extern "C" {
    fn memcpy(dest: Handle, src: *const c_void, count: usize) -> Handle;
    fn memset(dest: Handle, value: i32, count: usize) -> Handle;
    fn memcmp(a: *const c_void, b: *const c_void, count: usize) -> i32;
    fn __CxxFrameHandler3();
}
#[unsafe(no_mangle)]
static _fltused: i32 = 0;
