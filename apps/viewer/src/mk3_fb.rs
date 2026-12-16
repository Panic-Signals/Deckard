//! The Maschine+'s own displays, through NI's framebuffer driver: the screen frames the
//! hardware MK3 gets over USB, written to `/dev/fb*` instead (`deckard_mk3::framebuffer`).

use std::sync::{Condvar, Mutex};

use deckard_mk3::display::{HEIGHT, WIDTH};
use deckard_mk3::framebuffer::Framebuffers;

use super::Shared;

/// Show the screens on `fb` until DECKARD closes, as `run_displays` does for the
/// USB displays.
pub fn run(mut fb: Framebuffers, shared: &Mutex<Shared>, wake: &Condvar) {
    {
        let mut s = shared.lock().unwrap();
        s.display_status.clear();
        s.displays_connected = true;
    }
    let mut px: Vec<[u8; 4]> = Vec::with_capacity(WIDTH * 2 * HEIGHT);
    let mut halves = [vec![[0u8, 0, 0, 255]; WIDTH * HEIGHT], vec![[0u8, 0, 0, 255]; WIDTH * HEIGHT]];
    let mut shown = None;
    loop {
        let (closing, released, next) = {
            let mut s = shared.lock().unwrap();
            loop {
                if s.closing {
                    break (Some(s.goodbye.clone()), false, None);
                }
                if s.displays_released {
                    break (None, true, None);
                }
                if let Some((n, frame)) = &s.screens
                    && shown != Some(*n)
                {
                    break (None, false, Some((*n, frame.clone())));
                }
                s = wake.wait(s).unwrap();
            }
        };
        if let Some(goodbye) = closing {
            split(goodbye.as_deref().map_or(&[][..], Vec::as_slice), &mut halves);
            let _ = fb.show(0, &halves[0]).and_then(|_| fb.show(1, &halves[1]));
            shared.lock().unwrap().displays_closed = true;
            return;
        }
        if released {
            std::thread::sleep(std::time::Duration::from_millis(200));
            continue;
        }
        if let Some((n, frame)) = next {
            frame.write_pixels(&mut px);
            split(&px, &mut halves);
            let res = fb.show(0, &halves[0]).and_then(|_| fb.show(1, &halves[1]));
            let mut s = shared.lock().unwrap();
            match res {
                Ok(()) => s.display_status.clear(),
                Err(e) => s.display_status = e,
            }
            shown = Some(n);
        }
    }
}

/// The two 480-wide halves of a 960-wide RGBA frame (black where it's short).
fn split(px: &[[u8; 4]], halves: &mut [Vec<[u8; 4]>; 2]) {
    for (h, half) in halves.iter_mut().enumerate() {
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                half[y * WIDTH + x] = px.get(y * WIDTH * 2 + h * WIDTH + x).copied().unwrap_or([0, 0, 0, 255]);
            }
        }
    }
}
