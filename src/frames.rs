//! Frame clock: one message per screen refresh while something is animating.
//!
//! `SetTimer` cannot fire faster than about 64 times a second, which looks uneven on 120 Hz and
//! faster monitors. A small thread waits for the desktop compositor instead, and sleeps on a
//! condition variable whenever nothing moves, so an idle notch still costs no CPU.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

static RUNNING: Mutex<bool> = Mutex::new(false);
static WAKE: Condvar = Condvar::new();
/// A frame message is queued or being drawn. Keeps slow frames from piling up behind each other.
static PENDING: AtomicBool = AtomicBool::new(false);

/// Starts the clock thread, paused. Call once.
pub fn init(hwnd: isize, msg: u32) {
    std::thread::spawn(move || {
        let mut early = 0;
        loop {
            {
                let mut running = RUNNING.lock().unwrap();
                while !*running {
                    running = WAKE.wait(running).unwrap();
                }
            }
            let start = Instant::now();
            let ok = unsafe { DwmFlush() }.is_ok();
            // With the display asleep the call can return at once; do not spin on it.
            early = if start.elapsed() < Duration::from_millis(1) { early + 1 } else { 0 };
            if !ok || early > 1 {
                std::thread::sleep(Duration::from_millis(8));
            }
            if !PENDING.swap(true, Ordering::AcqRel) {
                let posted = unsafe { PostMessageW(HWND(hwnd as _), msg, WPARAM(0), LPARAM(0)) };
                if posted.is_err() {
                    PENDING.store(false, Ordering::Release);
                }
            }
        }
    });
}

pub fn run(on: bool) {
    *RUNNING.lock().unwrap() = on;
    if on {
        WAKE.notify_one();
    }
}

/// The window has finished with the last frame message.
pub fn done() {
    PENDING.store(false, Ordering::Release);
}
