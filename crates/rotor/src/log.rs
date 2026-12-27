// SPDX-License-Identifier: MPL-2.0

//! What is said between the app and a controller, to find out why something does not work.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::SystemTime;

/// More are not kept.
const MOST: usize = 1000;
/// The regular questions may take up this many places. Beyond that they go before anything else does.
const MOST_ROUTINE: usize = 500;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Class {
    Sent,
    Received,
    /// Connected, lost and the like.
    Note,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Entry {
    pub time: SystemTime,
    pub class: Class,
    /// Bytes that are no letters are written as `<0d>`. What concerns the second controller begins with "Elevation: ".
    pub text: String,
    /// Belongs to the regular question where the antenna is.
    pub routine: bool,
}

#[derive(Default, Debug)]
struct Kept {
    entries: VecDeque<Entry>,
    /// What is said now is the regular question.
    routine: bool,
}

/// The record that all connections of a rotator write into, one after the other.
#[derive(Clone, Default, Debug)]
pub(crate) struct Log {
    kept: Arc<Mutex<Kept>>,
    /// This one belongs to the controller of the elevation.
    second: bool,
}

fn readable(bytes: &[u8]) -> String {
    let mut text = String::new();
    for &byte in bytes {
        match byte {
            b' '..=b'~' => text.push(char::from(byte)),
            _ => text += &format!("<{byte:02x}>"),
        }
    }
    text
}

impl Log {
    /// The same record for the controller of the elevation.
    pub fn of_elevation(&self) -> Self {
        Self {
            second: true,
            ..self.clone()
        }
    }

    fn lock(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether what follows is the regular question.
    pub fn set_routine(&self, routine: bool) {
        self.lock().routine = routine;
    }

    fn add(&self, class: Class, mut text: String) {
        if self.second {
            text.insert_str(0, "Elevation: ");
        }
        let mut kept = self.lock();
        let routine = kept.routine && class != Class::Note;
        kept.entries.push_back(Entry {
            time: SystemTime::now(),
            class,
            text,
            routine,
        });
        // Otherwise a command would be gone after some minutes.
        let regular = kept.entries.iter().filter(|e| e.routine).count();
        if regular > MOST_ROUTINE {
            let oldest = kept.entries.iter().position(|e| e.routine);
            oldest.and_then(|i| kept.entries.remove(i));
        }
        if kept.entries.len() > MOST {
            kept.entries.pop_front();
        }
    }

    pub fn sent(&self, bytes: &[u8]) {
        self.add(Class::Sent, readable(bytes));
    }

    pub fn received(&self, bytes: &[u8]) {
        if !bytes.is_empty() {
            self.add(Class::Received, readable(bytes));
        }
    }

    pub fn note(&self, text: impl Into<String>) {
        self.add(Class::Note, text.into());
    }

    pub fn entries(&self) -> Vec<Entry> {
        self.lock().entries.iter().cloned().collect()
    }

    pub fn clear(&self) {
        self.lock().entries.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_what_is_rare_longer() {
        let log = Log::default();
        log.note("Connected");
        log.sent(b"M120\r");
        log.set_routine(true);
        for _ in 0..3000 {
            log.sent(b"C2\r");
        }
        log.set_routine(false);
        let entries = log.entries();
        assert_eq!(entries.len(), MOST_ROUTINE + 2);
        assert_eq!(entries[1].text, "M120<0d>");
        assert!(!entries[1].routine && entries[2].routine);
        for _ in 0..3000 {
            log.received(&[0xff]);
        }
        assert_eq!(log.entries().len(), MOST);
        log.clear();
        assert!(log.entries().is_empty());
        log.received(&[]);
        log.of_elevation().note("Connected");
        assert_eq!(log.entries()[0].text, "Elevation: Connected");
        assert_eq!(log.entries().len(), 1);
    }
}
