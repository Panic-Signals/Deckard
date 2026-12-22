//! Regression tests for `win_paint_guard`: prove that a `winit`-style re-entrant
//! `WM_PAINT` handler starves `WM_TIMER` inside a modal `DialogBoxIndirectParamW`
//! loop, and that `win_paint_guard` breaks the spin loop so modal dialogs finish
//! cleanly and re-arm the deferred repaint afterwards.

use std::cell::Cell;
use std::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{RDW_INTERNALPAINT, RedrawWindow};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

#[repr(C, align(4))]
struct EmptyDlgTemplate {
    dlg: DLGTEMPLATE,
    menu: u16,
    class: u16,
    title: u16,
}

struct ModalRun {
    dialog_result: isize,
    timer_ticks: u32,
    reentrant_paints_seen_by_winit: u32,
    elapsed: Duration,
    rearmed_paint_after_outer: bool,
}

/// Runs a real Win32 modal `DialogBoxIndirectParamW` (using a `WM_TIMER` to call
/// `EndDialog(dlg, 42)` after 3 ticks, exactly like Kontakt 7's `Progress` dialog)
/// from inside a `winit`-style `WM_PAINT` handler.
fn run_winit_paint_with_modal(install_guard: bool, trigger_via_frame_guard: bool) -> ModalRun {
    thread_local! {
        static IN_HANDLER: Cell<bool> = const { Cell::new(false) };
        static REDRAW_REQUESTED: Cell<bool> = const { Cell::new(false) };
        static REENTRANT_PAINTS: Cell<u32> = const { Cell::new(0) };
        static OUTER_PAINTS: Cell<u32> = const { Cell::new(0) };
        static MODAL_RESULT: Cell<isize> = const { Cell::new(-1) };
        static MODAL_ELAPSED_MS: Cell<u64> = const { Cell::new(0) };
        static MODAL_TICKS: Cell<u32> = const { Cell::new(0) };
        static MODAL_OWNER: Cell<HWND> = const { Cell::new(ptr::null_mut()) };
        static TRIGGER_MODAL: Cell<bool> = const { Cell::new(false) };
    }

    unsafe extern "system" fn dlg_proc(dlg: HWND, msg: u32, _wp: WPARAM, lp: LPARAM) -> isize {
        match msg {
            WM_INITDIALOG => {
                // This run's own slot (the tests run at once: a shared one could hold the
                // other test's dialog, and the watchdog would close that instead of this).
                // SAFETY: `run_modal_dialog` passes its `AtomicIsize`, alive until the dialog ends.
                unsafe { &*(lp as *const AtomicIsize) }.store(dlg as isize, Ordering::Release);
                unsafe { SetTimer(dlg, 1, 15, None) };
                1
            }
            WM_TIMER => {
                let n = MODAL_TICKS.with(|t| {
                    let next = t.get() + 1;
                    t.set(next);
                    next
                });
                if n >= 3 {
                    unsafe {
                        KillTimer(dlg, 1);
                        EndDialog(dlg, 42);
                    }
                }
                1
            }
            WM_CLOSE => {
                unsafe {
                    KillTimer(dlg, 1);
                    EndDialog(dlg, 99);
                }
                1
            }
            _ => 0,
        }
    }

    fn run_modal_dialog(owner: HWND) -> (isize, Duration) {
        let tmpl = EmptyDlgTemplate {
            dlg: DLGTEMPLATE { style: WS_POPUP | DS_MODALFRAME as u32, dwExtendedStyle: 0, cdit: 0, x: -20000, y: -20000, cx: 40, cy: 20 },
            menu: 0,
            class: 0,
            title: 0,
        };
        let active = Arc::new(AtomicIsize::new(0));
        let active_bg = active.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = stop.clone();
        // Safety net: if WM_TIMER is starved, close the modal dialog after 250 ms
        // so the test proves starvation without hanging forever.
        let watchdog = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_millis(250);
            while !stop_bg.load(Ordering::Acquire) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
            }
            if !stop_bg.load(Ordering::Acquire) {
                let h = active_bg.load(Ordering::Acquire) as HWND;
                if !h.is_null() {
                    unsafe { PostMessageW(h, WM_CLOSE, 0, 0) };
                }
            }
        });
        let started = Instant::now();
        let res = unsafe { DialogBoxIndirectParamW(ptr::null_mut(), &tmpl.dlg, owner, Some(dlg_proc), Arc::as_ptr(&active) as LPARAM) };
        let elapsed = started.elapsed();
        stop.store(true, Ordering::Release);
        let _ = watchdog.join();
        (res, elapsed)
    }

    // Mirrors winit 0.30.13's WM_PAINT handler in platform_impl/windows/event_loop.rs:1276-1298.
    unsafe extern "system" fn winit_like_wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if msg == WM_PAINT {
            let buffering = IN_HANDLER.with(Cell::get);
            REDRAW_REQUESTED.with(|r| r.set(buffering));
            if buffering {
                REENTRANT_PAINTS.with(|c| c.set(c.get() + 1));
            } else {
                OUTER_PAINTS.with(|c| c.set(c.get() + 1));
                IN_HANDLER.with(|h| h.set(true));
                if TRIGGER_MODAL.with(|t| t.replace(false)) {
                    // Simulate eframe / a background thread requesting a repaint during
                    // the frame (or an invalid update rect) before the modal loop starts.
                    unsafe { RedrawWindow(hwnd, ptr::null(), ptr::null_mut(), RDW_INTERNALPAINT) };
                    let (res, elapsed) = run_modal_dialog(hwnd);
                    MODAL_RESULT.with(|r| r.set(res));
                    MODAL_ELAPSED_MS.with(|e| e.set(elapsed.as_millis() as u64));
                }
                IN_HANDLER.with(|h| h.set(false));
            }
            let res = unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
            if REDRAW_REQUESTED.with(|r| r.replace(false)) {
                unsafe { RedrawWindow(hwnd, ptr::null(), ptr::null_mut(), RDW_INTERNALPAINT) };
            }
            return res;
        }
        unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
    }

    IN_HANDLER.with(|h| h.set(false));
    REDRAW_REQUESTED.with(|r| r.set(false));
    REENTRANT_PAINTS.with(|c| c.set(0));
    OUTER_PAINTS.with(|c| c.set(0));
    MODAL_RESULT.with(|r| r.set(-1));
    MODAL_ELAPSED_MS.with(|e| e.set(0));
    MODAL_TICKS.with(|t| t.set(0));
    TRIGGER_MODAL.with(|t| t.set(!trigger_via_frame_guard));

    static CLASS_SEQ: AtomicU32 = AtomicU32::new(1);
    let seq = CLASS_SEQ.fetch_add(1, Ordering::Relaxed);
    let class_name: Vec<u16> = format!("DeckardWinitPaintGuardTest{seq}\0").encode_utf16().collect();
    let wc = WNDCLASSW { lpfnWndProc: Some(winit_like_wnd_proc), lpszClassName: class_name.as_ptr(), ..unsafe { std::mem::zeroed() } };
    assert_ne!(unsafe { RegisterClassW(&wc) }, 0);

    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class_name.as_ptr(),
            class_name.as_ptr(),
            WS_POPUP | WS_VISIBLE,
            -20000,
            -20000,
            32,
            32,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null(),
        )
    };
    assert!(!hwnd.is_null());
    MODAL_OWNER.with(|o| o.set(hwnd));

    if install_guard {
        crate::win_paint_guard::install_hwnd(hwnd);
    }

    // Drain any initial paint from CreateWindowExW, then arm a clean paint.
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    while unsafe { PeekMessageW(&mut msg, hwnd, 0, 0, PM_REMOVE) } != 0 {
        unsafe { DispatchMessageW(&msg) };
    }
    OUTER_PAINTS.with(|c| c.set(0));
    REENTRANT_PAINTS.with(|c| c.set(0));

    if trigger_via_frame_guard {
        // Non-WM_PAINT entry path (e.g. WM_SIZE or boot_to_end): winit's handler is
        // already active (should_buffer == true), and a paint is pending.
        IN_HANDLER.with(|h| h.set(true));
        unsafe { RedrawWindow(hwnd, ptr::null(), ptr::null_mut(), RDW_INTERNALPAINT) };
        let _frame = crate::win_paint_guard::enter();
        let (res, elapsed) = run_modal_dialog(hwnd);
        MODAL_RESULT.with(|r| r.set(res));
        MODAL_ELAPSED_MS.with(|e| e.set(elapsed.as_millis() as u64));
        drop(_frame);
        IN_HANDLER.with(|h| h.set(false));
    } else {
        TRIGGER_MODAL.with(|t| t.set(true));
        unsafe { RedrawWindow(hwnd, ptr::null(), ptr::null_mut(), RDW_INTERNALPAINT) };
        assert_ne!(unsafe { PeekMessageW(&mut msg, hwnd, WM_PAINT, WM_PAINT, PM_REMOVE) }, 0);
        unsafe { DispatchMessageW(&msg) };
    }

    // After the outer paint/frame ends, check whether a deferred WM_PAINT was re-armed.
    let rearmed = unsafe { PeekMessageW(&mut msg, hwnd, WM_PAINT, WM_PAINT, PM_REMOVE) } != 0;
    if rearmed {
        unsafe { DispatchMessageW(&msg) };
    }

    unsafe {
        DestroyWindow(hwnd);
        UnregisterClassW(class_name.as_ptr(), ptr::null_mut());
    }

    ModalRun {
        dialog_result: MODAL_RESULT.with(Cell::get),
        timer_ticks: MODAL_TICKS.with(Cell::get),
        reentrant_paints_seen_by_winit: REENTRANT_PAINTS.with(Cell::get),
        elapsed: Duration::from_millis(MODAL_ELAPSED_MS.with(Cell::get)),
        rearmed_paint_after_outer: rearmed,
    }
}

#[test]
fn reentrant_winit_wm_paint_starves_modal_dialog_timer_without_guard_and_guard_fixes_it() {
    let broken = run_winit_paint_with_modal(false, false);
    assert_eq!(broken.dialog_result, 99, "without the guard the modal dialog only exits via watchdog timeout");
    assert_eq!(broken.timer_ticks, 0, "WM_PAINT spin starves WM_TIMER completely");
    assert!(broken.reentrant_paints_seen_by_winit > 100, "expected infinite WM_PAINT spin, got {}", broken.reentrant_paints_seen_by_winit);

    let fixed = run_winit_paint_with_modal(true, false);
    assert_eq!(fixed.dialog_result, 42, "with the guard the modal dialog completes via its WM_TIMER");
    assert_eq!(fixed.timer_ticks, 3);
    assert_eq!(fixed.reentrant_paints_seen_by_winit, 0, "winit must never see a re-entrant WM_PAINT");
    assert!(fixed.rearmed_paint_after_outer, "suppressed paint must re-arm once the outer WM_PAINT finishes");
    assert!(fixed.elapsed < Duration::from_millis(220), "modal finished promptly: {:?}", fixed.elapsed);
}

#[test]
fn frame_guard_also_prevents_wm_paint_starvation_outside_wm_paint() {
    let fixed = run_winit_paint_with_modal(true, true);
    assert_eq!(fixed.dialog_result, 42);
    assert_eq!(fixed.timer_ticks, 3);
    assert_eq!(fixed.reentrant_paints_seen_by_winit, 0);
    assert!(fixed.rearmed_paint_after_outer);
}
