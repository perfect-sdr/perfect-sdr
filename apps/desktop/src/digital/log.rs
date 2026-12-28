// SPDX-License-Identifier: MPL-2.0

//! The text of a channel with the times at which it came, and between it what was sent.

use std::collections::VecDeque;

use crate::station::{clock_at, date_at};

/// Lines that are kept, and letters of one of them. A station that never ends its line begins a new one then.
const LINES: usize = 2_000;
const LONGEST: usize = 600;
/// After a pause of so many seconds the time is written again.
const PAUSE: f64 = 10.0;
/// So many bytes before the end are enough to find the place where a text went on.
const KNOWN: usize = 60;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Who {
    Heard,
    Sent,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Seconds since 1970.
    pub time: f64,
    pub who: Who,
    pub text: String,
}

#[derive(Debug, Default)]
pub struct Log {
    pub lines: VecDeque<Line>,
    /// The text of the decoder as it was last seen.
    seen: String,
    /// When the last letter came.
    last: f64,
    /// The next letter begins a new line.
    ended: bool,
    /// What was sent since the last start of the transmitter.
    said: String,
}

/// What came to a text: how many letters of the old one are gone at its end, and the new ones.
fn added<'a>(old: &str, new: &'a str) -> (usize, &'a str) {
    let same = old.bytes().zip(new.bytes()).take_while(|(a, b)| a == b);
    let mut same = same.count();
    while !new.is_char_boundary(same) || !old.is_char_boundary(same) {
        same -= 1;
    }
    let gone = old[same..].chars().count();
    // Stations take back a few letters that were typed wrongly.
    if gone <= 40 {
        return (gone, &new[same..]);
    }
    // Otherwise its beginning was cut off, because it became too long.
    let mut from = old.len().saturating_sub(KNOWN);
    while !old.is_char_boundary(from) {
        from += 1;
    }
    let end = &old[from..];
    match new.rfind(end) {
        Some(place) => (0, &new[place + end.len()..]),
        None => (0, new),
    }
}

impl Log {
    fn write(&mut self, who: Who, text: &str, now: f64) {
        for letter in text.chars() {
            if letter == '\n' {
                self.ended = true;
                continue;
            }
            let fits = self.lines.back().is_some_and(|l| {
                l.who == who && !self.ended && now - self.last < PAUSE && l.text.len() < LONGEST
            });
            if !fits {
                // Spaces at the start of a line say nothing.
                if letter == ' ' {
                    continue;
                }
                if self.lines.len() == LINES {
                    self.lines.pop_front();
                }
                self.lines.push_back(Line {
                    time: now,
                    who,
                    text: String::new(),
                });
                self.ended = false;
            }
            self.last = now;
            if let Some(line) = self.lines.back_mut() {
                line.text.push(letter);
            }
        }
    }

    /// Takes over what the decoder has read since the last time.
    pub fn follow(&mut self, text: &str, now: f64) {
        if text == self.seen {
            return;
        }
        let (gone, new) = added(&self.seen, text);
        if let Some(line) = self.lines.back_mut().filter(|l| l.who == Who::Heard) {
            for _ in 0..gone {
                line.text.pop();
            }
        }
        let new = new.to_string();
        self.write(Who::Heard, &new, now);
        self.seen = text.into();
    }

    /// The same with what is being sent. `begins` is the start of a transmission.
    pub fn send(&mut self, text: &str, begins: bool, now: f64) {
        if begins {
            self.said.clear();
            self.ended = true;
        }
        if text == self.said {
            return;
        }
        let new = added(&self.said, text).1.to_string();
        self.write(Who::Sent, &new, now);
        self.said = text.into();
    }

    /// Forgets the lines, but not where the decoder is.
    pub fn clear(&mut self) {
        self.lines.clear();
        self.ended = true;
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// As it is saved in a file: the time in UTC, who, and the text.
    pub fn written(&self, name: &str) -> String {
        let line = |line: &Line| {
            let who = match line.who {
                Who::Heard => name,
                Who::Sent => "Sent",
            };
            let time = (date_at(line.time), clock_at(line.time));
            format!("{} {} {who}> {}\n", time.0, time.1, line.text)
        };
        self.lines.iter().map(line).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(log: &Log) -> Vec<(Who, &str)> {
        log.lines.iter().map(|l| (l.who, l.text.as_str())).collect()
    }

    #[test]
    fn finds_what_is_new() {
        assert_eq!(added("CQ de", "CQ de Q1"), (0, " Q1"));
        assert_eq!(added("CQ dr", "CQ de Q1"), (1, "e Q1"));
        assert_eq!(added("", "ä"), (0, "ä"));
        let long = "0123456789".repeat(20) + "the end";
        let cut = format!("{} more", &long[50..]);
        assert_eq!(added(&long, &cut), (0, " more"));
        assert_eq!(added(&long, "else"), (0, "else"));
    }

    #[test]
    fn begins_a_line_after_a_pause_and_for_somebody_else() {
        let mut log = Log::default();
        log.follow("CQ de Q1", 100.0);
        log.follow("CQ de Q1ABD", 101.0);
        log.follow("CQ de Q1ABC", 102.0);
        log.send("Q1ABC de Q2XYZ", true, 105.0);
        log.send("Q1ABC de Q2XYZ k", false, 106.0);
        log.follow("CQ de Q1ABC ok", 108.0);
        log.follow("CQ de Q1ABC ok\nname Ada", 109.0);
        log.follow("CQ de Q1ABC ok\nname Ada 73", 130.0);
        let all = [
            (Who::Heard, "CQ de Q1ABC"),
            (Who::Sent, "Q1ABC de Q2XYZ k"),
            (Who::Heard, "ok"),
            (Who::Heard, "name Ada"),
            (Who::Heard, "73"),
        ];
        assert_eq!(lines(&log), all);
        assert_eq!(log.lines[4].time, 130.0);
        // The same text once more is a new transmission.
        log.send("Q1ABC de Q2XYZ k", true, 140.0);
        assert_eq!(log.lines.len(), 6);
        assert!(
            log.written("Main")
                .starts_with("1970-01-01 00:01:40 Main> CQ de Q1ABC\n")
        );
        log.clear();
        log.follow("CQ de Q1ABC ok\nname Ada 73!", 141.0);
        assert_eq!(lines(&log), [(Who::Heard, "!")]);
    }

    #[test]
    fn keeps_no_more_than_somebody_reads() {
        let mut log = Log::default();
        log.follow(&"x\n".repeat(LINES + 5), 1.0);
        assert_eq!(log.lines.len(), LINES);
        log.clear();
        log.seen.clear();
        log.follow(&"y".repeat(LONGEST + 1), 1.0);
        assert_eq!(log.lines.len(), 2);
    }
}
