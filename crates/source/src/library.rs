// SPDX-License-Identifier: MPL-2.0

//! Libraries that people have installed for their receiver. They are not part of the app and are loaded while it runs.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use libloading::Library;

use crate::devices::Stick;

/// The first of these files that can be loaded.
pub(crate) fn load(files: &[String]) -> Option<Library> {
    // SAFETY: Loading runs the start code of a library that the person has installed to be used this way.
    files.iter().find_map(|f| unsafe { Library::new(f).ok() })
}

/// Fills a struct with functions of a library, or returns `None` if one is missing.
macro_rules! functions {
    ($library:expr, $api:ident { $($field:ident: $name:literal),* $(,)? }) => {
        // SAFETY: The types are those of the documentation of the library.
        unsafe {
            (|| Some($api {
                $($field: *$library.get($name.as_bytes()).ok()?,)*
            }))()
        }
    };
}
pub(crate) use functions;

/// Looking for receivers can take such a library some seconds, so it is done beside, and what was found last is known at
/// once. While a receiver is in use nobody looks, because that can disturb it.
pub(crate) struct Search {
    state: Mutex<State>,
}

struct State {
    found: Vec<Stick>,
    /// When the last search began.
    last: Option<Instant>,
    running: bool,
}

/// How often it is looked for new ones.
const PAUSE: Duration = Duration::from_secs(8);

impl Search {
    pub const fn new() -> Self {
        Self {
            state: Mutex::new(State {
                found: Vec::new(),
                last: None,
                running: false,
            }),
        }
    }

    /// What was found last. Starts the next search if it is time.
    pub fn found(&'static self, in_use: bool, look: fn() -> Vec<Stick>) -> Vec<Stick> {
        let lock = || self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let mut state = lock();
        let is_time = state.last.is_none_or(|last| last.elapsed() > PAUSE);
        if is_time && !in_use && !state.running {
            state.last = Some(Instant::now());
            let search = std::thread::Builder::new().name("look for radios".into());
            let started = search.spawn(move || {
                let found = look();
                let mut state = lock();
                (state.found, state.running) = (found, false);
            });
            state.running = started.is_ok();
        }
        state.found.clone()
    }
}

/// Counts who uses the library, as long as the copies of this exist.
#[derive(Clone, Default)]
pub(crate) struct Users(Arc<()>);

impl Users {
    pub fn is_empty(&self) -> bool {
        Arc::strong_count(&self.0) == 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_beside() {
        static SEARCH: Search = Search::new();
        fn look() -> Vec<Stick> {
            vec![Stick {
                name: "Radio".into(),
                address: "usb:soapy/driver=a".into(),
            }]
        }
        assert_eq!(SEARCH.found(true, look), []);
        assert!(SEARCH.state.lock().unwrap().last.is_none(), "in use");
        assert_eq!(SEARCH.found(false, look), []);
        let limit = Instant::now() + Duration::from_secs(10);
        while SEARCH.found(false, look).is_empty() {
            assert!(Instant::now() < limit);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!SEARCH.state.lock().unwrap().running);
    }

    #[test]
    fn a_missing_library_is_no_problem() {
        assert!(load(&["no-such-library-of-a-radio.so".into()]).is_none());
    }
}
