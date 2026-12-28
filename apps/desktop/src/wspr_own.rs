// SPDX-License-Identifier: MPL-2.0

//! Who heard the WSPR signal of the user during the last day. This question to <https://wspr.live> names the callsign, so
//! it is only asked after somebody has switched it on.

use std::sync::mpsc::{Receiver, TryRecvError, channel};

use perfect_sdr_propagation::reports::{BANDS, Own, own_question, read_own};
use perfect_sdr_propagation::{Point, way};
use serde_json::{Value, json};

use crate::orbit_data;
use crate::station::*;

pub const ASK: &str = "Who heard my WSPR";
pub const HELP: &[(&str, &str)] = &[(
    ASK,
    "WSPR is a mode with which a transmitter tells its callsign, place and power again and again, and receivers around the world report what they hear. If you send WSPR, this shows who heard you during the last day. For that the app asks wspr.live for your callsign every ten minutes while this screen is open, so their server sees your callsign. That is why it is off at first.",
)];

const SERVER: &str = "https://db1.wspr.live";
/// Seconds between two questions, also after a problem.
const PAUSE: f64 = 600.0;

type Answer = Result<Vec<Own>, String>;

#[derive(Default)]
pub struct Reports {
    pub all: Vec<Own>,
    /// The callsign that was asked for last, and when.
    asked: (String, f64),
    answer: Option<Receiver<Answer>>,
    trouble: Option<String>,
    /// Another server, for tests.
    pub server: Option<String>,
}

fn escape(text: &str) -> String {
    let each = text.bytes().map(|b| match b {
        b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
            char::from(b).to_string()
        }
        _ => format!("%{b:02X}"),
    });
    each.collect()
}

fn ask(server: &str, question: &str) -> Answer {
    let address = format!("{server}/?query={}", escape(question));
    let text = orbit_data::agent()
        .get(address)
        .call()
        .and_then(|mut answer| answer.body_mut().read_to_string())
        .map_err(|e| e.to_string())?;
    let all = read_own(&text);
    match all.is_empty() && !text.trim().is_empty() {
        true => Err("the answer makes no sense".into()),
        false => Ok(all),
    }
}

impl Station {
    fn wspr_call(&self) -> String {
        self.text("Callsign").trim().to_uppercase()
    }

    /// Asks from time to time while somebody looks.
    pub fn follow_wspr(&mut self) {
        let wspr = &mut self.air.wspr;
        if let Some(answer) = &wspr.answer {
            let news = match answer.try_recv() {
                Ok(news) => news,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => Err("the download broke off".into()),
            };
            wspr.answer = None;
            match news {
                Ok(all) => (wspr.all, wspr.trouble) = (all, None),
                Err(e) => {
                    log::warn!(target: "propagation", "wspr.live: {e}");
                    wspr.trouble = Some(e);
                }
            }
        }
        if !self.ticks.is_multiple_of(20) || !self.is_on(ASK) || self.screen != Screen::Propagation
        {
            return;
        }
        let (call, time) = (self.wspr_call(), now());
        let wspr = &mut self.air.wspr;
        if wspr.asked.0 == call && (0.0..PAUSE).contains(&(time - wspr.asked.1)) {
            return;
        }
        if wspr.asked.0 != call {
            wspr.all.clear();
        }
        wspr.asked = (call.clone(), time);
        let Some(question) = own_question(&call) else {
            return;
        };
        // Tests never ask the real one.
        if cfg!(test) && wspr.server.is_none() {
            return;
        }
        let server = wspr.server.clone().unwrap_or(SERVER.into());
        let (sender, answer) = channel();
        std::thread::spawn(move || {
            // Nobody waits for it any more if the app was closed.
            let _ = sender.send(ask(&server, &question));
        });
        wspr.answer = Some(answer);
    }

    /// The reports to show: none if the switch is off.
    pub fn my_wspr(&self) -> &[Own] {
        match self.is_on(ASK) {
            true => &self.air.wspr.all,
            false => &[],
        }
    }

    pub fn my_wspr_words(&self) -> String {
        let wspr = &self.air.wspr;
        let call = self.wspr_call();
        match () {
            _ if !self.is_on(ASK) => "Off. Nobody is asked about your callsign.".into(),
            _ if call.is_empty() => "Enter your callsign in the settings first.".into(),
            _ if wspr.answer.is_some() => "Asking wspr.live".into(),
            _ if wspr.trouble.is_some() => {
                "wspr.live did not answer. It is asked again soon.".into()
            }
            _ if wspr.all.is_empty() => {
                "Nobody has reported your callsign during the last day.".into()
            }
            _ => {
                let mut calls: Vec<&str> = wspr.all.iter().map(|o| o.call.as_str()).collect();
                calls.sort_unstable();
                calls.dedup();
                let far = wspr.all.iter().map(|o| o.km).fold(0.0, f64::max);
                format!(
                    "{} stations heard you during the last day, up to {} away.",
                    calls.len(),
                    crate::units::about(far)
                )
            }
        }
    }

    /// The ways to those who heard the user, for a map: the points on the ground, the band in [`BANDS`] and the strength
    /// in dB. Each station and band once.
    pub fn my_wspr_ways(&self) -> Vec<(Vec<Point>, usize, i32)> {
        let Some(home) = self.home_point() else {
            return Vec::new();
        };
        let mut seen: Vec<(&str, usize)> = Vec::new();
        let mut ways = Vec::new();
        for own in self.my_wspr() {
            if !seen.contains(&(&own.call, own.band)) {
                seen.push((&own.call, own.band));
                ways.push((way(home, own.at), own.band, own.snr));
            }
        }
        ways
    }

    /// For other programs.
    pub fn my_wspr_state(&self) -> Value {
        let all = self.my_wspr().iter().take(100).map(|o| {
            json!({
                "utc": utc_of(o.time), "band": BANDS[o.band].name, "call": o.call, "grid": o.grid,
                "km": o.km.round(), "snr_db": o.snr, "watts": (o.watts * 1000.0).round() / 1000.0,
            })
        });
        json!({"on": self.is_on(ASK), "state": self.my_wspr_words(), "heard_by": all.collect::<Vec<_>>()})
    }
}

fn utc_of(time: f64) -> String {
    format!("{} {}", date_at(time), &clock_at(time)[..5])
}
