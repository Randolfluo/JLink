//! Headless lifecycle test with generic system controls. No product UI.
use jlink::network::{Watch, adapters};
use std::{
    ptr::{null, null_mut},
    thread::sleep,
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::{ProcessStatus::*, Threading::*},
        UI::WindowsAndMessaging::*,
    },
    core::w,
};

fn snapshot(label: &str) {
    // SAFETY: current process pseudo handle, writable counters and explicit byte length.
    unsafe {
        let p = GetCurrentProcess();
        let mut c = PROCESS_MEMORY_COUNTERS_EX2::default();
        let size = size_of_val(&c) as u32;
        assert_ne!(K32GetProcessMemoryInfo(p, (&raw mut c).cast(), size), 0);
        let mut handles = 0;
        assert_ne!(GetProcessHandleCount(p, &mut handles), 0);
        println!(
            "{label} private_kib={} private_ws_kib={} handles={handles} gdi={} user={}",
            c.PrivateUsage / 1024,
            c.PrivateWorkingSetSize / 1024,
            GetGuiResources(p, GR_GDIOBJECTS),
            GetGuiResources(p, GR_USEROBJECTS)
        );
    }
}
struct Window(HWND);
impl Window {
    fn create(n: i32) -> Self {
        // SAFETY: built-in classes with static names, hidden top-level parent owns all children.
        unsafe {
            let win = Self(CreateWindowExW(
                0,
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                0,
                0,
                400,
                600,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            ));
            assert!(!win.0.is_null());
            let kinds = [w!("STATIC"), w!("BUTTON"), w!("EDIT")];
            for i in 0..n {
                let h = CreateWindowExW(
                    0,
                    kinds[i as usize % 3],
                    w!("test"),
                    WS_CHILD | WS_VISIBLE,
                    8,
                    i * 16,
                    160,
                    16,
                    win.0,
                    null_mut(),
                    null_mut(),
                    null(),
                );
                assert!(!h.is_null());
            }
            win
        }
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: called on creator thread, single owner.
        assert_ne!(unsafe { DestroyWindow(self.0) }, 0);
    }
}
fn main() {
    snapshot("initial");
    drop(Window::create(12));
    snapshot("warm");
    for n in [12, 36] {
        let held = Window::create(n);
        snapshot(&format!("held_{n}"));
        drop(held);
        let mut samples = Vec::new();
        for _ in 0..100 {
            let t = Instant::now();
            let w = Window::create(n);
            samples.push(t.elapsed().as_micros());
            drop(w);
        }
        samples.sort();
        println!("n={n} create_us p50={} p95={}", samples[49], samples[94]);
        snapshot("after100");
    }
    let _ = adapters().unwrap();
    for notify in [false, true] {
        let watch = notify.then(|| Watch::start().unwrap());
        let start = Instant::now();
        let mut reads = 0;
        let mut read_us = 0;
        let duration = Duration::from_secs(5);
        while let Some(left) = duration.checked_sub(start.elapsed()) {
            if let Some(w) = &watch {
                if w.events.recv_timeout(left).is_err() {
                    break;
                }
            } else {
                sleep(Duration::from_secs(1).min(left));
            }
            let t = Instant::now();
            let _ = adapters().unwrap();
            reads += 1;
            read_us += t.elapsed().as_micros();
        }
        println!(
            "notify={notify} ms={} reads={reads} read_us={read_us}",
            start.elapsed().as_millis()
        );
        snapshot("idle");
    }
    snapshot("end");
    // Distinguish one-time IP Helper setup from linear handle growth.
    for i in 1..=100 {
        drop(Watch::start().unwrap());
        if matches!(i, 1 | 10 | 50 | 100) {
            snapshot(&format!("watch_cycles_{i}"));
        }
    }
    sleep(Duration::from_secs(2));
    snapshot("after_grace");
}
