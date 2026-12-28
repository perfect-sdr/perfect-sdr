// SPDX-License-Identifier: MPL-2.0

//! What the station has to say: on its output, and the last lines for the app of the owner.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::lock;

const KEPT: usize = 200;

/// Time in seconds since 1970, and the text.
static LAST: Mutex<VecDeque<(f64, String)>> = Mutex::new(VecDeque::new());

struct Lines;

impl log::Log for Lines {
    fn enabled(&self, line: &log::Metadata) -> bool {
        line.level() <= log::Level::Info
    }

    fn log(&self, line: &log::Record) {
        if self.enabled(line.metadata()) {
            say(line.args().to_string());
        }
    }

    fn flush(&self) {}
}

/// From now on everything is written down, one line each.
pub fn start() {
    let _ = log::set_logger(&Lines);
    log::set_max_level(log::LevelFilter::Info);
}

pub fn say(text: String) {
    println!("{text}");
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let mut last = lock(&LAST);
    if last.len() == KEPT {
        last.pop_front();
    }
    last.push_back((now.unwrap_or_default().as_secs_f64(), text));
}

/// The newest first.
pub fn last(most: usize) -> Value {
    let last = lock(&LAST);
    let told = last.iter().rev().take(most);
    told.map(|(time, text)| json!({"time": time, "text": text}))
        .collect()
}
