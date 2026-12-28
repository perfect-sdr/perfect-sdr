// SPDX-License-Identifier: MPL-2.0

//! The server with the DDE management library of Windows. All of it lives in one thread with a message loop, because the
//! library calls back in the thread that has started it.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;

use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_APP,
    WM_QUIT,
};

use crate::{Offer, bytes};

/// The format for plain text, `CF_TEXT`.
const TEXT: u32 = 1;

type Texts = Arc<Mutex<HashMap<&'static str, String>>>;

pub struct Inner {
    thread: u32,
    join: Option<JoinHandle<()>>,
    texts: Texts,
    clients: Arc<AtomicUsize>,
}

/// An item with the names that Windows knows it by.
struct Known {
    service: HSZ,
    topic: HSZ,
    item: HSZ,
    name: &'static str,
}

/// What the callback needs. It gets nothing of its own.
struct State {
    instance: u32,
    known: Vec<Known>,
    texts: Texts,
    clients: Arc<AtomicUsize>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn handle(instance: u32, text: &str) -> HSZ {
    // SAFETY: the text ends with a zero and is copied.
    unsafe { DdeCreateStringHandleW(instance, wide(text).as_ptr(), CP_WINUNICODE) }
}

impl Inner {
    pub fn start(offers: &'static [Offer]) -> Result<Self, String> {
        let (texts, clients) = (Texts::default(), Arc::<AtomicUsize>::default());
        let shared = (texts.clone(), clients.clone());
        let (ready, started) = channel();
        let join = std::thread::Builder::new()
            .name("sdr-dde".into())
            .spawn(move || {
                let begun = begin(offers, shared.0, shared.1);
                let good = begun.is_ok();
                let _ = ready.send(begun);
                if good {
                    run();
                }
            })
            .map_err(|e| e.to_string())?;
        let thread = started
            .recv()
            .map_err(|_| "DDE did not start".to_string())??;
        Ok(Self {
            thread,
            join: Some(join),
            texts,
            clients,
        })
    }

    pub fn set(&self, item: &'static str, text: &str) {
        let mut texts = self.texts.lock().unwrap_or_else(PoisonError::into_inner);
        if texts.insert(item, text.into()).as_deref() != Some(text) {
            // SAFETY: only a number is sent.
            unsafe { PostThreadMessageW(self.thread, WM_APP, 0, 0) };
        }
    }

    pub fn clients(&self) -> usize {
        self.clients.load(Ordering::Relaxed)
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        // SAFETY: as above.
        unsafe { PostThreadMessageW(self.thread, WM_QUIT, 0, 0) };
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

/// Registers the services and returns the number of this thread.
fn begin(offers: &[Offer], texts: Texts, clients: Arc<AtomicUsize>) -> Result<u32, String> {
    let mut instance = 0;
    // SAFETY: the callback lives as long as the program, and `run` ends what begins here in the same thread.
    unsafe {
        // Makes the queue, so that no message from outside is lost.
        let mut message: MSG = std::mem::zeroed();
        PeekMessageW(&mut message, null_mut(), 0, 0, PM_NOREMOVE);
        let flags = CBF_FAIL_EXECUTES | CBF_SKIP_REGISTRATIONS | CBF_SKIP_UNREGISTRATIONS;
        let error = DdeInitializeW(&mut instance, Some(answer), flags, 0);
        if error != DMLERR_NO_ERROR {
            return Err(format!("Windows does not start DDE (error {error})"));
        }
    }
    let known = offers.iter().flat_map(|offer| {
        offer.items.iter().map(move |item| Known {
            service: handle(instance, offer.service),
            topic: handle(instance, offer.topic),
            item: handle(instance, item),
            name: item,
        })
    });
    let state = State {
        instance,
        known: known.collect(),
        texts,
        clients,
    };
    STATE.with_borrow_mut(|s| *s = Some(state));
    for offer in offers {
        let service = handle(instance, offer.service);
        // SAFETY: the handle was made for this instance just now.
        unsafe { DdeNameService(instance, service, null_mut(), DNS_REGISTER) };
    }
    // SAFETY: asks for a number.
    Ok(unsafe { GetCurrentThreadId() })
}

fn run() {
    // SAFETY: a message loop as every program has one. The library calls `answer` from inside it.
    unsafe {
        let mut message: MSG = std::mem::zeroed();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            if message.hwnd.is_null() && message.message == WM_APP {
                STATE.with_borrow(|state| {
                    for known in state.iter().flat_map(|s| &s.known) {
                        let instance = state.as_ref().map_or(0, |s| s.instance);
                        DdePostAdvise(instance, known.topic, known.item);
                    }
                });
            } else {
                DispatchMessageW(&message);
            }
        }
        let state = STATE.with_borrow_mut(Option::take);
        if let Some(state) = state {
            DdeNameService(state.instance, null_mut(), null_mut(), DNS_UNREGISTER);
            // Also frees the names.
            DdeUninitialize(state.instance);
            state.clients.store(0, Ordering::Relaxed);
        }
    }
}

const NO: HDDEDATA = null_mut();
const YES: HDDEDATA = 1 as HDDEDATA;

/// What a client wants. For a conversation the names are the topic and the service, for data the topic and the item.
unsafe extern "system" fn answer(
    kind: u32,
    format: u32,
    _: HCONV,
    topic: HSZ,
    name: HSZ,
    _: HDDEDATA,
    _: usize,
    _: usize,
) -> HDDEDATA {
    STATE.with(|state| {
        // While it ends, nobody gets an answer.
        let Ok(state) = state.try_borrow() else {
            return NO;
        };
        let Some(state) = state.as_ref() else {
            return NO;
        };
        // SAFETY: the library gives handles that are valid during this call.
        let same = |a: HSZ, b: HSZ| unsafe { DdeCmpStringHandles(a, b) } == 0;
        let mut known = state.known.iter().filter(|k| same(k.topic, topic));
        match kind {
            XTYP_CONNECT if known.any(|k| same(k.service, name)) => YES,
            XTYP_CONNECT_CONFIRM => {
                state.clients.fetch_add(1, Ordering::Relaxed);
                NO
            }
            XTYP_DISCONNECT => {
                let less = |n: usize| Some(n.saturating_sub(1));
                let (set, get) = (Ordering::Relaxed, Ordering::Relaxed);
                let _ = state.clients.try_update(set, get, less);
                NO
            }
            XTYP_ADVSTART if format == TEXT && known.any(|k| same(k.item, name)) => YES,
            // Such as TUNE ON, which some programs say before they listen. It is always on.
            XTYP_POKE => DDE_FACK as usize as HDDEDATA,
            XTYP_REQUEST | XTYP_ADVREQ if format == TEXT => {
                let Some(known) = known.find(|k| same(k.item, name)) else {
                    return NO;
                };
                let texts = state.texts.lock().unwrap_or_else(PoisonError::into_inner);
                let data = bytes(texts.get(known.name).map_or("", String::as_str));
                let length = data.len() as u32;
                // SAFETY: the bytes are copied before this returns.
                unsafe {
                    DdeCreateDataHandle(state.instance, data.as_ptr(), length, 0, name, TEXT, 0)
                }
            }
            _ => NO,
        }
    })
}

/// Asks a server once. For the tests.
#[cfg(test)]
pub fn ask(service: &str, topic: &str, item: &str) -> Option<String> {
    unsafe extern "system" fn nothing(
        _: u32,
        _: u32,
        _: HCONV,
        _: HSZ,
        _: HSZ,
        _: HDDEDATA,
        _: usize,
        _: usize,
    ) -> HDDEDATA {
        NO
    }
    // SAFETY: everything is made, used and ended in this thread.
    unsafe {
        let mut instance = 0;
        DdeInitializeW(&mut instance, Some(nothing), 0x10, 0);
        let (service, topic) = (handle(instance, service), handle(instance, topic));
        let talk = DdeConnect(instance, service, topic, std::ptr::null());
        let item = handle(instance, item);
        let got = DdeClientTransaction(
            std::ptr::null(),
            0,
            talk,
            item,
            TEXT,
            XTYP_REQUEST,
            5000,
            null_mut(),
        );
        let mut text = [0u8; 256];
        let length = match got.is_null() {
            true => 0,
            false => DdeGetData(got, text.as_mut_ptr(), text.len() as u32, 0),
        };
        DdeUninitialize(instance);
        let text = &text[..length as usize];
        (length > 0).then(|| String::from_utf8_lossy(text).trim_matches('\0').into())
    }
}
