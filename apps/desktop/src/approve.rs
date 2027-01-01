// SPDX-License-Identifier: MPL-2.0

//! A new device comes to a station without its password: a device of the owner that is connected says yes.
//!
//! How that is safe stands in `knock.rs` of `crates/remote`. Here are both ends of it in the app: the device that asks
//! shows a number and waits, and the device of the owner asks the person with the same number.

use std::collections::HashSet;
use std::net::{Shutdown, TcpStream};
use std::sync::mpsc::{Receiver as Inbox, TryRecvError, channel};

use gpui::{Context, Div, div, px, rgb};
use perfect_sdr_engine::{Knock, is_remote, knock};
use perfect_sdr_remote::About;
use serde_json::{Value, json};

use crate::config;
use crate::records::Ask;
use crate::remote::{ADDRESS, PASSWORD, station_of, system, whole};
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;
use crate::words::raw;

pub const ASK: &str = "Ask a connected device";

const NOBODY: &str = "No device of the owner is connected to this station right now. Open Perfect SDR on one, or type the password";
const OLDER: &str =
    "This station is older and cannot ask its owner. Update it, or type the password";
const TOO_OFTEN: &str = "The station was asked too often. Wait a minute";
const REFUSED: &str = "The owner did not let this device in";
const SILENT: &str = "Nobody answered on the other device. Ask again, or type the password";
const NO_STATION: &str = "The station could not be asked. Check the address";

enum Step {
    /// The number to compare, and the line, which ends the waiting once it is shut.
    Shown(String, Option<TcpStream>),
    Over(Result<String, &'static str>),
}

/// This device waits for the owner of a station.
pub struct Asking {
    pub address: String,
    pub number: Option<String>,
    line: Option<TcpStream>,
    steps: Inbox<Step>,
}

#[derive(Default)]
pub struct Approval {
    pub asking: Option<Asking>,
    /// Devices the person was asked about already, by station and number.
    asked: HashSet<(String, u64)>,
}

/// How this device is called in the list of the station.
fn device_name() -> &'static str {
    match system() {
        "a Mac" => "Mac",
        "Windows" => "Windows PC",
        "an iPhone or iPad" => "iPhone or iPad",
        "Android" => "Android device",
        _ => "Linux PC",
    }
}

fn in_words(problem: &std::io::Error) -> &'static str {
    let said = problem.to_string();
    let has = |part: &str| said.contains(part);
    match () {
        () if has("no device of the owner") => NOBODY,
        () if has("is older") => OLDER,
        () if has("too often") || has("is waiting for the owner") => TOO_OFTEN,
        () if has("did not let") => REFUSED,
        () if has("Nobody answered") => SILENT,
        () => NO_STATION,
    }
}

impl Station {
    /// Opens the place where this device asks: at a station of this network that is new here, if there is one.
    pub fn show_ask_owner(&mut self) {
        let is_new =
            |s: &Self, address: &str| !s.distant.passwords.contains_key(&station_of(address));
        let all = self.known_stations().into_iter();
        match all
            .into_iter()
            .find(|k| k.is_found && is_new(self, &k.address))
        {
            Some(new) => self.show_new_station(&new.address),
            None => {
                self.show_new_station("");
                self.say("Write the address of the station, then press Ask a connected device");
            }
        }
    }

    /// Asks the owner of the station in the field Address to let this device in.
    pub fn ask_to_be_let_in(&mut self) {
        let address = self.text(ADDRESS).to_string();
        // The keyboard of a phone would lie over the number.
        self.editing = None;
        if let Err(problem) = self.ask_owner(&address) {
            self.say(problem);
        }
    }

    pub fn ask_owner(&mut self, address: &str) -> Result<(), String> {
        if address.trim().is_empty() {
            self.edit(ADDRESS);
            return Err("Write the address of the station first".into());
        }
        let address = whole(address);
        if config::host_and_port(&address).is_none() || !is_remote(&address) {
            return Err("This is no address. Write it like 192.168.1.20 or shack.local".into());
        }
        self.stop_asking();
        let (sender, steps) = channel();
        let way = self.distant.tail.way();
        let to = address.clone();
        std::thread::spawn(move || {
            let about = About {
                name: device_name().into(),
                ..Default::default()
            };
            let result = knock(&to, about, Some(&*way.0)).and_then(|knocking| {
                let shown = Step::Shown(knocking.code().into(), knocking.line().ok());
                let _ = sender.send(shown);
                knocking.wait()
            });
            if let Err(problem) = &result {
                log::info!(target: "radio", "Not let in at {to}: {problem}");
            }
            let _ = sender.send(Step::Over(result.map_err(|e| in_words(&e))));
        });
        self.distant.approval.asking = Some(Asking {
            address,
            number: None,
            line: None,
            steps,
        });
        Ok(())
    }

    /// Gives up waiting. The station forgets the question then.
    pub fn stop_asking(&mut self) {
        if let Some(line) = self.distant.approval.asking.take().and_then(|a| a.line) {
            let _ = line.shutdown(Shutdown::Both);
        }
    }

    /// Runs with every refresh.
    pub fn follow_approval(&mut self) {
        self.follow_asking();
        self.follow_knocks();
    }

    fn follow_asking(&mut self) {
        let Some(asking) = &mut self.distant.approval.asking else {
            return;
        };
        let over = match asking.steps.try_recv() {
            Ok(Step::Shown(number, line)) => {
                (asking.number, asking.line) = (Some(number), line);
                return;
            }
            Ok(Step::Over(result)) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(NO_STATION),
        };
        let address = asking.address.clone();
        self.distant.approval.asking = None;
        match over {
            Ok(code) => {
                // The code stands where the password would, and is kept like one.
                self.texts.insert(ADDRESS, address);
                self.texts.insert(PASSWORD, code);
                self.connect_new_station();
                self.texts.insert(PASSWORD, String::new());
                self.say("The owner let this device in. It needs no password from now on");
            }
            Err(problem) => self.say(problem),
        }
    }

    /// Devices that wait at the stations in use, with the radio through which the answer goes.
    pub fn knocks(&self) -> Vec<(usize, Knock)> {
        let mut all: Vec<(usize, String, Knock)> = Vec::new();
        for radio in &self.radios {
            let device = radio.device;
            let Source::Live { status, .. } = &radio.source else {
                continue;
            };
            let Some(info) = status.station.as_ref() else {
                continue;
            };
            if !is_remote(self.address(device)) {
                continue;
            }
            let station = station_of(self.address(device));
            for knock in &info.knocks {
                if !all.iter().any(|a| a.1 == station && a.2.id == knock.id) {
                    all.push((device, station.clone(), knock.clone()));
                }
            }
        }
        all.into_iter().map(|a| (a.0, a.2)).collect()
    }

    fn follow_knocks(&mut self) {
        let waiting = self.knocks();
        let key =
            |s: &Self, device: usize, knock: &Knock| (station_of(s.address(device)), knock.id);
        let keys: HashSet<_> = waiting.iter().map(|(d, k)| key(self, *d, k)).collect();
        self.distant.approval.asked.retain(|k| keys.contains(k));
        // A device that went away needs no answer any more.
        if let Some(Ask::LetIn(device, knock)) = &self.question
            && !keys.contains(&key(self, *device, knock))
        {
            self.question = None;
            self.dialog = None;
        }
        if self.dialog.is_some() || self.question.is_some() {
            return;
        }
        let asked = &self.distant.approval.asked;
        let new = waiting
            .into_iter()
            .find(|(d, k)| !asked.contains(&key(self, *d, k)));
        if let Some((device, knock)) = new {
            self.distant
                .approval
                .asked
                .insert(key(self, device, &knock));
            self.ask(Ask::LetIn(device, knock));
        }
    }

    /// The answer of the owner for a device that waits.
    pub fn admit(&mut self, id: u64, allowed: bool) -> Result<String, String> {
        let all = self.knocks();
        let (device, knock) = (all.into_iter().find(|(_, k)| k.id == id))
            .ok_or("This device does not wait any more")?;
        match self.radio(device).map(|r| &r.source) {
            Some(Source::Live { engine, .. }) => engine.admit(id, allowed),
            _ => return Err("The station is not connected any more".into()),
        }
        let name = raw(&knock.name);
        Ok(match allowed {
            true => format!("{name} is let in. You find it under People of the station"),
            false => format!("{name} is not let in"),
        })
    }

    /// The other button of a question.
    pub fn answer_no(&mut self) {
        self.dialog = None;
        // Whoever waits to be let in is told at once.
        if let Some(Ask::LetIn(_, knock)) = self.question.take() {
            let result = self.admit(knock.id, false);
            self.tell(result);
        }
    }

    pub fn let_in_text(&self, device: usize, knock: &Knock) -> String {
        let station = self.station_name(device);
        format!(
            "{} wants to use the station {} without the password and shows the number {}. Allow it only if it is your device and shows the same number. It may then listen, record and transmit like you. You can take that back under People.",
            raw(&knock.name),
            raw(&station),
            knock.code
        )
    }

    fn station_name(&self, device: usize) -> String {
        let told = match self.radio(device).map(|r| &r.source) {
            Some(Source::Live { status, .. }) => status.station.as_ref().map(|s| s.name.clone()),
            _ => None,
        };
        told.filter(|n| !n.is_empty())
            .unwrap_or_else(|| station_of(self.address(device)))
    }

    /// The button for a device without the password, or the number while it waits.
    pub fn ask_owner_part(&self, cx: &mut Context<Self>) -> Div {
        let Some(asking) = &self.distant.approval.asking else {
            return column()
                .w_full()
                .gap(px(6.0))
                .child(
                    dim("No password at hand? A device of yours that is connected to this station can let this one in.")
                        .text_size(px(small())),
                )
                .child(
                    row().child(
                        button("ask owner", ASK, false)
                            .on_click(Self::act(cx, Self::ask_to_be_let_in)),
                    ),
                );
        };
        let number = asking.number.clone().unwrap_or_else(|| "...".into());
        column()
            .w_full()
            .gap(px(8.0))
            .p(px(12.0))
            .rounded(px(8.0))
            .bg(rgb(hue().button))
            .child(dim(
                "Your other device asks you now. Allow it there if it shows this number:",
            ))
            .child(
                div()
                    .id("number to compare")
                    .announced(number.clone())
                    .child(bold(raw(&number)).text_size(px(normal() + 12.0))),
            )
            .child(
                row().child(
                    button("stop asking", "Stop asking", false)
                        .on_click(Self::act(cx, Self::stop_asking)),
                ),
            )
    }

    pub fn asking_json(&self) -> Value {
        match &self.distant.approval.asking {
            Some(asking) => json!({"address": asking.address, "number": asking.number}),
            None => Value::Null,
        }
    }

    pub fn knocks_json(&self, device: usize) -> Vec<Value> {
        let mine = self.knocks().into_iter().filter(|(d, _)| *d == device);
        mine.map(|(_, k)| json!({"id": k.id, "name": k.name, "from": k.from, "number": k.code}))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::{Language, language, set_language, t};

    #[test]
    fn every_answer_of_a_station_has_its_words() {
        let io = |text: &str| std::io::Error::other(text.to_string());
        for (said, words) in [
            (
                "no device of the owner is connected to the remote station right now",
                NOBODY,
            ),
            (
                "the remote station is older and cannot ask its owner",
                OLDER,
            ),
            ("the remote station was asked too often", TOO_OFTEN),
            ("Another device is waiting for the owner already", TOO_OFTEN),
            ("The owner did not let this device in", REFUSED),
            (
                "Nobody answered. A device of the owner has to be connected",
                SILENT,
            ),
            ("connection refused", NO_STATION),
        ] {
            assert_eq!(in_words(&io(said)), words);
        }
    }

    #[test]
    fn the_question_is_asked_in_the_language_of_the_app() {
        let text = "Phone wants to use the station Shack without the password and shows the number 123 456. Allow it only if it is your device and shows the same number. It may then listen, record and transmit like you. You can take that back under People.";
        let before = language();
        for (language, word) in [(Language::German, "möchte"), (Language::Turkish, "istiyor")] {
            set_language(language);
            let said = t(text).to_string();
            set_language(before);
            assert!(said.contains(word) && said.contains("123 456"), "{said}");
        }
    }
}
