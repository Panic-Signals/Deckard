//! What the Windows backend asks of the system: COM, the Windows build, the running
//! processes, the audio sessions, events and thread priority.

use crate::windows_names::{Process, app_id_of};
use ::windows::Wdk::System::SystemServices::RtlGetVersion;
use ::windows::Win32::Foundation::{CloseHandle, HANDLE, RPC_E_CHANGED_MODE};
use ::windows::Win32::Media::Audio::{
    AudioSessionStateExpired, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender,
};
use ::windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use ::windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
use ::windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use ::windows::Win32::System::SystemInformation::OSVERSIONINFOW;
use ::windows::Win32::System::Threading::{
    AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW, CreateEventW, OpenProcess, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use ::windows::core::{HRESULT, HSTRING, Interface, PCWSTR, PWSTR, w};
use std::ffi::c_void;

/// HRESULT_FROM_WIN32(ERROR_NOT_FOUND): there is no default output device.
const NOT_FOUND: HRESULT = HRESULT(0x8007_0490_u32 as i32);

/// COM on this thread, for as long as it lives. A thread that already has COM in
/// another apartment (the UI thread, which winit makes single-threaded) keeps it.
pub struct Com {
    owned: bool,
}

impl Com {
    pub fn init() -> ::windows::core::Result<Com> {
        // SAFETY: no reserved pointer; balanced by `drop` when it succeeds.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr == RPC_E_CHANGED_MODE {
            return Ok(Com { owned: false });
        }
        hr.ok()?;
        Ok(Com { owned: true })
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.owned {
            // SAFETY: this thread's successful CoInitializeEx.
            unsafe { CoUninitialize() };
        }
    }
}

/// A Win32 handle, closed when dropped.
pub struct Owned(pub HANDLE);

// SAFETY: a kernel handle may be used and closed from any thread.
unsafe impl Send for Owned {}
unsafe impl Sync for Owned {}

impl Drop for Owned {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: a handle this wrapper alone closes.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

/// An auto-reset event, unset.
pub fn event() -> ::windows::core::Result<Owned> {
    // SAFETY: no attributes, no name.
    unsafe { CreateEventW(None, false, false, PCWSTR::null()) }.map(Owned)
}

/// This thread as a "Pro Audio" thread (MMCSS), until dropped. Best effort.
pub struct Priority(Option<HANDLE>);

impl Priority {
    pub fn raise() -> Priority {
        let mut index = 0;
        // SAFETY: a task name the system knows and somewhere for its index.
        Priority(unsafe { AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut index) }.ok())
    }
}

impl Drop for Priority {
    fn drop(&mut self) {
        if let Some(h) = self.0 {
            // SAFETY: the handle AvSetMmThreadCharacteristicsW gave this thread.
            let _ = unsafe { AvRevertMmThreadCharacteristics(h) };
        }
    }
}

/// The running Windows build, as the kernel tells it (not the compatibility shim).
pub fn build() -> u32 {
    let mut info = OSVERSIONINFOW { dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32, ..Default::default() };
    // SAFETY: a sized OSVERSIONINFOW to fill.
    let status = unsafe { RtlGetVersion(&mut info) };
    if status.is_ok() { info.dwBuildNumber } else { 0 }
}

/// Every running process, with its parent and the app its executable names.
pub fn processes() -> ::windows::core::Result<Vec<Process>> {
    // SAFETY: a process snapshot, closed by `Owned`; each entry is sized as asked.
    unsafe {
        let snapshot = Owned(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?);
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut out = Vec::with_capacity(256);
        let mut more = Process32FirstW(snapshot.0, &mut entry).is_ok();
        while more {
            let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            let exe = String::from_utf16_lossy(&entry.szExeFile[..len]);
            out.push(Process { pid: entry.th32ProcessID, parent: entry.th32ParentProcessID, id: app_id_of(&exe) });
            more = Process32NextW(snapshot.0, &mut entry).is_ok();
        }
        Ok(out)
    }
}

/// The full path of a process's executable, if it may be read.
pub fn image_path(pid: u32) -> Option<String> {
    // SAFETY: the process handle is closed by `Owned`; the buffer's size is given.
    unsafe {
        let process = Owned(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?);
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        QueryFullProcessImageNameW(process.0, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).ok()?;
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}

/// The executable's "File description" from its version resource (`Microsoft Edge`
/// for msedge.exe), if it has one.
pub fn description(path: &str) -> Option<String> {
    let path = HSTRING::from(path);
    // SAFETY: the version block is read into a buffer of the size Windows asked for, and
    // VerQueryValueW's answers point into it.
    unsafe {
        let size = GetFileVersionInfoSizeW(&path, None);
        if size == 0 {
            return None;
        }
        let mut block = vec![0u8; size as usize];
        GetFileVersionInfoW(&path, None, size, block.as_mut_ptr().cast()).ok()?;
        let block = block.as_ptr().cast::<c_void>();
        let mut languages = vec![(0x0409u16, 0x04b0u16)];
        let (mut p, mut len) = (std::ptr::null_mut::<c_void>(), 0u32);
        if VerQueryValueW(block, w!("\\VarFileInfo\\Translation"), &mut p, &mut len).as_bool() && !p.is_null() && len >= 4 {
            let pairs = std::slice::from_raw_parts(p.cast::<u16>(), len as usize / 2);
            languages = pairs.as_chunks::<2>().0.iter().map(|&[l, c]| (l, c)).chain(languages).collect();
        }
        for (language, codepage) in languages {
            let key = HSTRING::from(format!("\\StringFileInfo\\{language:04x}{codepage:04x}\\FileDescription"));
            let (mut p, mut len) = (std::ptr::null_mut::<c_void>(), 0u32);
            if VerQueryValueW(block, &key, &mut p, &mut len).as_bool() && !p.is_null() && len > 0 {
                let text = std::slice::from_raw_parts(p.cast::<u16>(), len as usize);
                let end = text.iter().position(|&c| c == 0).unwrap_or(text.len());
                return Some(String::from_utf16_lossy(&text[..end]));
            }
        }
        None
    }
}

/// The processes with an audio session on the default output device (not expired),
/// system sounds (PID 0) left out.
pub fn session_pids() -> ::windows::core::Result<Vec<u32>> {
    // SAFETY: COM calls on interfaces the calls before them returned.
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = match devices.GetDefaultAudioEndpoint(eRender, eConsole) {
            Ok(d) => d,
            // No output device: no sessions.
            Err(e) if e.code() == NOT_FOUND => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };
        let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
        let sessions = manager.GetSessionEnumerator()?;
        let mut out = Vec::new();
        for i in 0..sessions.GetCount()? {
            let Ok(session) = sessions.GetSession(i) else { continue };
            if session.GetState().is_ok_and(|s| s == AudioSessionStateExpired) {
                continue;
            }
            let Ok(session) = session.cast::<IAudioSessionControl2>() else { continue };
            match session.GetProcessId() {
                Ok(pid) if pid != 0 => out.push(pid),
                _ => {}
            }
        }
        Ok(out)
    }
}
