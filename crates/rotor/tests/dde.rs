// SPDX-License-Identifier: MPL-2.0

//! Hears from a made-up program that follows satellites, over the real DDE of Windows.
#![cfg(windows)]

use std::ptr::null_mut;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use perfect_sdr_rotor::dde::{Listener, Tracker};
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{DispatchMessageW, MSG, PM_REMOVE, PeekMessageW};

/// What the made-up program says at the moment.
static SAYS: Mutex<String> = Mutex::new(String::new());
static TOLD: Mutex<Vec<String>> = Mutex::new(Vec::new());
static ID: Mutex<u32> = Mutex::new(0);

unsafe extern "system" fn called(
    kind: u32,
    format: u32,
    _: HCONV,
    _: HSZ,
    item: HSZ,
    data: HDDEDATA,
    _: usize,
    _: usize,
) -> HDDEDATA {
    match kind {
        XTYP_CONNECT | XTYP_ADVSTART => 1 as HDDEDATA,
        XTYP_REQUEST | XTYP_ADVREQ => {
            let mut bytes = SAYS.lock().unwrap().clone().into_bytes();
            bytes.push(0);
            let id = *ID.lock().unwrap();
            // SAFETY: The bytes are copied.
            unsafe {
                DdeCreateDataHandle(id, bytes.as_ptr(), bytes.len() as u32, 0, item, format, 0)
            }
        }
        XTYP_POKE => {
            let mut bytes = [0u8; 64];
            // SAFETY: No more is written than there is room for.
            let count = unsafe { DdeGetData(data, bytes.as_mut_ptr(), 64, 0) } as usize;
            let text = String::from_utf8_lossy(&bytes[..count.min(64)]).into_owned();
            TOLD.lock().unwrap().push(text);
            DDE_FACK as usize as HDDEDATA
        }
        _ => null_mut(),
    }
}

/// The program, until it should stop. It says something whenever that has changed.
fn program(tracker: Tracker, stop: &AtomicBool) {
    // SAFETY: Everything is used in this one thread, and the names end with a zero.
    unsafe {
        let mut id = 0;
        assert_eq!(DdeInitializeW(&mut id, Some(called), 0, 0), 0);
        *ID.lock().unwrap() = id;
        let [name, topic, item] = tracker.conversation().map(|name| {
            let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
            DdeCreateStringHandleW(id, wide.as_ptr(), CP_WINUNICODE)
        });
        DdeNameService(id, name, null_mut(), DNS_REGISTER);
        let mut before = String::new();
        while !stop.load(Ordering::Relaxed) {
            let mut message: MSG = std::mem::zeroed();
            while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&message);
            }
            let now = SAYS.lock().unwrap().clone();
            if now != before {
                before = now;
                DdePostAdvise(id, topic, item);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        DdeUninitialize(id);
    }
}

#[track_caller]
fn until(mut what: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !what() {
        assert!(Instant::now() < end, "this never happened");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn say(text: &str) {
    *SAYS.lock().unwrap() = text.into();
}

#[test]
fn hears_from_both_programs() {
    let both = [
        (
            Tracker::Nova,
            "Mir AZ:116.4 EL:21.0 RR:-1.4 AH:Y",
            "Mir AZ:117.0 EL:22.0 RR:-1.4 AH:Y",
        ),
        (
            Tracker::Orbitron,
            "SNMir AZ116.4 EL21.0 DN145800000 UP145990000",
            "SNMir AZ117.0 EL22.0 DN145800001 UP145990000",
        ),
    ];
    for (tracker, first, second) in both {
        say(first);
        let listener = Listener::start(tracker).unwrap();
        // The program is not there yet.
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(listener.sight(), None);
        // It is closed and opened again in between.
        for _ in 0..2 {
            hear(&listener, tracker, first, second);
        }
    }
    assert_eq!(*TOLD.lock().unwrap(), ["TUNE ON\0"; 2]);
}

/// Ends the program also when a test fails.
struct Ends<'a>(&'a AtomicBool);

impl Drop for Ends<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Everything from the start of the program until it is closed.
fn hear(listener: &Listener, tracker: Tracker, first: &str, second: &str) {
    let stop = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| program(tracker, &stop));
        let _ends = Ends(&stop);
        until(|| listener.sight() == tracker.read(first));
        say(second);
        until(|| listener.sight() == tracker.read(second));
        // It follows nothing any more.
        say("");
        until(|| listener.sight().is_none());
        say(first);
        until(|| listener.sight().is_some());
    });
    // This is not only because it became too old.
    let closed = Instant::now();
    until(|| listener.sight().is_none());
    assert!(closed.elapsed() < Duration::from_secs(6));
}
