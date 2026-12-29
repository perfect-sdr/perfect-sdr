// SPDX-License-Identifier: MPL-2.0

//! Remembers for a while what goes to a radio and comes back, for whoever looks for a mistake.
//!
//! Everything about a radio happens in one thread, so that thread knows the trace and nothing has to be handed around.
//! It costs nothing while nobody looks. A login is never written down.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

use crate::Result;
use crate::wire::{Line, Wire};

/// So much is remembered. The oldest makes room.
const MOST: usize = 2000;
/// The spectrum of a radio is long, and nobody reads all of it.
const LONGEST: usize = 512;
/// What arrives in pieces within this time belongs together.
const TOGETHER: Duration = Duration::from_millis(100);
/// How a Kenwood with a network port is told the user and the password.
const LOGIN: &[u8] = b"##ID";

/// Something that was sent to the radio, or came from it.
#[derive(Clone, PartialEq, Debug)]
pub struct Traced {
    pub at: SystemTime,
    pub sent: bool,
    pub bytes: Vec<u8>,
}

#[derive(Default)]
struct Inner {
    on: AtomicBool,
    all: Mutex<VecDeque<Traced>>,
}

#[derive(Clone, Default)]
pub struct Trace(Arc<Inner>);

thread_local! {
    static HERE: RefCell<Option<Trace>> = const { RefCell::new(None) };
}

impl Trace {
    /// From now on this is the trace of this thread.
    pub fn follow(&self) {
        HERE.set(Some(self.clone()));
    }

    pub fn switch(&self, on: bool) {
        if !on && self.0.on.load(Ordering::Relaxed) {
            self.lock().clear();
        }
        self.0.on.store(on, Ordering::Relaxed);
    }

    pub fn all(&self) -> Vec<Traced> {
        self.lock().iter().cloned().collect()
    }

    fn lock(&self) -> MutexGuard<'_, VecDeque<Traced>> {
        self.0.all.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn note(&self, sent: bool, bytes: &[u8]) {
        if bytes.is_empty() || !self.0.on.load(Ordering::Relaxed) {
            return;
        }
        let bytes = match bytes.windows(LOGIN.len()).position(|w| w == LOGIN) {
            Some(place) if sent => [&bytes[..place + LOGIN.len()], b"..."].concat(),
            _ => bytes[..bytes.len().min(LONGEST)].to_vec(),
        };
        let at = SystemTime::now();
        let mut all = self.lock();
        if let Some(last) = all.back_mut()
            && !sent
            && !last.sent
            && !last.bytes.ends_with(b";")
            && !matches!(last.bytes.last(), Some(b'\r' | b'\n' | 0xfd))
            && last.bytes.len() + bytes.len() <= LONGEST
            && at.duration_since(last.at).is_ok_and(|t| t < TOGETHER)
        {
            last.bytes.extend(bytes);
            return;
        }
        if all.len() >= MOST {
            all.pop_front();
        }
        all.push_back(Traced { at, sent, bytes });
    }
}

fn note(sent: bool, bytes: &[u8]) {
    HERE.with_borrow(|here| {
        if let Some(trace) = here {
            trace.note(sent, bytes);
        }
    });
}

pub fn sent(bytes: impl AsRef<[u8]>) {
    note(true, bytes.as_ref());
}

pub fn heard(bytes: impl AsRef<[u8]>) {
    note(false, bytes.as_ref());
}

/// The same wire, with everything on it in the trace.
pub fn over(wire: Box<dyn Wire>) -> Box<dyn Wire> {
    Box::new(Watched(wire))
}

struct Watched(Box<dyn Wire>);

impl Wire for Watched {
    fn write(&mut self, bytes: &[u8]) -> Result<()> {
        sent(bytes);
        self.0.write(bytes)
    }

    fn read(&mut self, into: &mut Vec<u8>, wait: Duration) -> Result<()> {
        let before = into.len();
        let done = self.0.read(into, wait);
        heard(into.get(before..).unwrap_or_default());
        done
    }

    fn keep(&mut self) -> Result<()> {
        self.0.keep()
    }

    fn line(&mut self, line: Line, on: bool) -> Result<()> {
        self.0.line(line, on)
    }

    fn waiting(&mut self) -> Option<usize> {
        self.0.waiting()
    }

    fn write_sound(&mut self, bytes: &[u8]) -> Result<()> {
        self.0.write_sound(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_what_goes_by_but_no_login() {
        let trace = Trace::default();
        trace.follow();
        sent("FA;");
        assert!(trace.all().is_empty(), "nobody looks");
        trace.switch(true);
        sent("FA;");
        heard("FA0001");
        heard("4200000;");
        heard("MD2;");
        sent("##ID00406userpassword;");
        let all = trace.all();
        let texts: Vec<_> = all
            .iter()
            .map(|t| (t.sent, String::from_utf8_lossy(&t.bytes).to_string()))
            .collect();
        let expected = [
            (true, "FA;"),
            (false, "FA00014200000;"),
            (false, "MD2;"),
            (true, "##ID..."),
        ];
        assert_eq!(texts, expected.map(|(s, t)| (s, t.to_string())));
        for _ in 0..MOST {
            sent("IF;");
        }
        assert_eq!(trace.all().len(), MOST);
        trace.switch(false);
        assert!(trace.all().is_empty());
        HERE.set(None);
    }
}
