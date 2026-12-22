//! Guard the main Win32 window against `winit` re-entrant `WM_PAINT` starvation.
//!
//! `eframe` runs `App::frame` inside `winit`'s `WM_PAINT` handler before `winit`
//! calls `DefWindowProcW`, while `event_loop_runner.should_buffer()` is `true`.
//! If anything called from a frame enters a nested Win32 modal loop (Kontakt 7's
//! `Progress` dialog during `LOAD_BY_PATH` or `setState`, `rfd` file dialogs,
//! etc.), Win32 delivers a re-entrant `WM_PAINT` for the still-unvalidated main
//! window. `winit` sees `should_buffer() == true`, calls `DefWindowProcW`, and
//! immediately re-arms `RedrawWindow(..., RDW_INTERNALPAINT)`, creating an
//! infinite 100%-CPU `WM_PAINT` loop that permanently starves lower-priority
//! `WM_TIMER` messages (so Kontakt's `Progress` dialog never polls completion or
//! closes).
//!
//! Subclassing the main window to validate re-entrant `WM_PAINT` messages without
//! invoking `winit`'s handler breaks the spin loop and re-arms a single
//! `RDW_INTERNALPAINT` once the outer paint/frame returns.

#[cfg(windows)]
mod imp {
    use std::cell::Cell;
    use std::ptr;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{RDW_INTERNALPAINT, RDW_NOINTERNALPAINT, RDW_VALIDATE, RedrawWindow};
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
    use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindow, WM_NCDESTROY, WM_PAINT};

    const SUBCLASS_ID: usize = 0x444B_5047; // "DKPG"

    thread_local! {
        static MAIN_HWND: Cell<HWND> = const { Cell::new(ptr::null_mut()) };
        static IN_WM_PAINT: Cell<u32> = const { Cell::new(0) };
        static IN_FRAME: Cell<u32> = const { Cell::new(0) };
        static REENTRANT_PAINT_SEEN: Cell<bool> = const { Cell::new(false) };
    }

    pub(crate) struct Guard {
        prev: u32,
    }

    impl Drop for Guard {
        fn drop(&mut self) {
            IN_FRAME.with(|d| d.set(self.prev));
            maybe_rearm_paint();
        }
    }

    struct PaintDepth {
        prev: u32,
    }

    impl Drop for PaintDepth {
        fn drop(&mut self) {
            IN_WM_PAINT.with(|d| d.set(self.prev));
        }
    }

    fn maybe_rearm_paint() {
        let idle = IN_WM_PAINT.with(Cell::get) == 0 && IN_FRAME.with(Cell::get) == 0;
        if idle && REENTRANT_PAINT_SEEN.with(|seen| seen.replace(false)) {
            let hwnd = MAIN_HWND.with(Cell::get);
            if !hwnd.is_null() && unsafe { IsWindow(hwnd) } != 0 {
                unsafe { RedrawWindow(hwnd, ptr::null(), ptr::null_mut(), RDW_INTERNALPAINT) };
            }
        }
    }

    unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, id: usize, _data: usize) -> LRESULT {
        if msg == WM_PAINT {
            let paint_depth = IN_WM_PAINT.with(Cell::get);
            let frame_depth = IN_FRAME.with(Cell::get);
            if paint_depth > 0 || frame_depth > 0 {
                unsafe { RedrawWindow(hwnd, ptr::null(), ptr::null_mut(), RDW_VALIDATE | RDW_NOINTERNALPAINT) };
                REENTRANT_PAINT_SEEN.with(|seen| seen.set(true));
                return 0;
            }
            IN_WM_PAINT.with(|d| d.set(paint_depth + 1));
            let res = {
                let _reset = PaintDepth { prev: paint_depth };
                unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
            };
            maybe_rearm_paint();
            return res;
        }
        if msg == WM_NCDESTROY {
            unsafe { RemoveWindowSubclass(hwnd, Some(wnd_proc), id) };
            MAIN_HWND.with(|cur| {
                if cur.get() == hwnd {
                    cur.set(ptr::null_mut());
                }
            });
            REENTRANT_PAINT_SEEN.with(|seen| seen.set(false));
        }
        unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
    }

    pub(crate) fn install_hwnd(hwnd: HWND) {
        if hwnd.is_null() {
            return;
        }
        if unsafe { SetWindowSubclass(hwnd, Some(wnd_proc), SUBCLASS_ID, 0) } != 0 {
            MAIN_HWND.with(|cur| cur.set(hwnd));
        }
    }

    pub(crate) fn install(cc: &eframe::CreationContext<'_>) {
        use eframe::wgpu::rwh::{HasWindowHandle, RawWindowHandle};
        if let Ok(handle) = cc.window_handle()
            && let RawWindowHandle::Win32(win32) = handle.as_raw()
        {
            install_hwnd(win32.hwnd.get() as HWND);
        }
    }

    pub(crate) fn enter() -> Guard {
        let prev = IN_FRAME.with(|d| {
            let cur = d.get();
            d.set(cur + 1);
            cur
        });
        Guard { prev }
    }
}

#[cfg(not(windows))]
mod imp {
    pub(crate) struct Guard;
    pub(crate) fn install(_cc: &eframe::CreationContext<'_>) {}
    pub(crate) fn enter() -> Guard {
        Guard
    }
}

#[cfg(all(test, windows))]
pub(crate) use imp::install_hwnd;
pub(crate) use imp::{enter, install};
