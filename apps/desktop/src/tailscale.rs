// SPDX-License-Identifier: MPL-2.0

//! Remote stations through the user's own Tailscale account, or a Headscale server of their own.
//!
//! The app is a device of that account by itself, see `crates/tailnet`. It asks for nothing until the switch is on, and even
//! then only once a station is looked for or used.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver as Inbox, TryRecvError, channel};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use perfect_sdr_engine::{FoundStation, OtherWay, full_address, remote_address};
use perfect_sdr_tailnet::{APP, Found, STATION, Settings, State, Tailnet, forget, is_inside};
use serde_json::{Value, json};

use crate::config;
use crate::station::*;

/// The switch, the field for a server of one's own and the line with the account.
pub const ON: &str = "Tailscale";
pub const SERVER: &str = "Tailscale server";
pub const ACCOUNT: &str = "Tailscale account";

/// How often it looks for stations while the page is open.
const LOOK: Duration = Duration::from_secs(10);

#[derive(Default)]
pub struct Tail {
    /// The connections look here each time, so that they find it whenever it starts.
    net: Arc<Mutex<Option<Arc<Tailnet>>>>,
    way: OnceLock<OtherWay>,
    /// Somebody has asked for the page that lets this device in, so it opens as soon as it is known.
    asked: bool,
    wrong: Option<String>,
    pub found: Vec<Found>,
    coming: Option<Inbox<Vec<Found>>>,
    looked: Option<Instant>,
    /// What the tests say instead of the real network.
    #[cfg(test)]
    pub made_up: Option<State>,
}

fn get(net: &Mutex<Option<Arc<Tailnet>>>) -> Option<Arc<Tailnet>> {
    net.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

impl Tail {
    fn put(&self, net: Option<Arc<Tailnet>>) {
        *self.net.lock().unwrap_or_else(PoisonError::into_inner) = net;
    }

    pub fn state(&self) -> Option<State> {
        #[cfg(test)]
        if self.made_up.is_some() {
            return self.made_up.clone();
        }
        if let Some(wrong) = &self.wrong {
            return Some(State::Failed(wrong.clone()));
        }
        get(&self.net).map(|net| net.state())
    }

    /// Goes through Tailscale if the station is in there. Always the same one, so nothing connects again because of it.
    pub fn way(&self) -> OtherWay {
        let net = self.net.clone();
        self.way
            .get_or_init(|| OtherWay(Arc::new(move |host, port| get(&net)?.dial(host, port))))
            .clone()
    }

    /// The stations as they stand in the list.
    pub fn stations(&self) -> impl Iterator<Item = FoundStation> {
        self.found.iter().map(|f| FoundStation {
            name: match f.name.strip_prefix(STATION).unwrap_or_default() {
                "" => "Through Tailscale".into(),
                number => format!(
                    "Through Tailscale, station {}",
                    number.trim_start_matches('-').parse().unwrap_or(0) + 1
                ),
            },
            address: full_address(&format!("{}{}", remote_address::SCHEME, f.address)),
        })
    }
}

fn file() -> Option<PathBuf> {
    config::folder().map(|folder| folder.join("tailscale.json"))
}

fn is_in_there(address: &str) -> bool {
    config::host_and_port(address).is_some_and(|(host, _)| {
        let host = host.trim_start_matches(remote_address::SCHEME);
        let host = host.to_ascii_lowercase();
        host.ends_with(".ts.net") || host.parse().is_ok_and(is_inside)
    })
}

impl Station {
    /// Starts it, stops it or starts it again, as the settings say, and takes its news. Runs with every refresh.
    pub fn follow_tailscale(&mut self) {
        let on = self.is_on(ON);
        let open = self.is_remote_open() || self.sees_stations();
        let mut all = self.radios.iter().map(|r| self.address(r.device));
        let used = on && all.any(is_in_there);
        let net = get(&self.distant.tail.net);
        let server = self.text(SERVER).trim().to_string();
        let changed = net
            .as_ref()
            .is_some_and(|n| n.settings().server != server && self.editing != Some(SERVER));
        if (!on || changed) && net.is_some() {
            self.distant.tail.put(None);
            self.distant.tail.found.clear();
        }
        if !on || changed {
            self.distant.tail.wrong = None;
        }
        let starts = on
            && (net.is_none() || changed)
            && self.distant.tail.wrong.is_none()
            && self.editing != Some(SERVER)
            && (open || self.distant.tail.asked || used);
        // The tests are no device of anybody.
        if starts && !cfg!(test) {
            let started = file()
                .ok_or_else(|| "There is no folder for the settings".to_string())
                .and_then(|file| {
                    Tailnet::start(Settings {
                        file,
                        server,
                        name: APP.into(),
                        key: String::new(),
                    })
                });
            match started {
                Ok(net) => self.distant.tail.put(Some(Arc::new(net))),
                Err(e) => self.distant.tail.wrong = Some(e),
            }
        }
        self.look_through_tailscale(open);
    }

    fn look_through_tailscale(&mut self, open: bool) {
        let state = self.distant.tail.state();
        match &state {
            Some(State::SignIn(page)) if self.distant.tail.asked => {
                self.shared.open = Some(page.clone());
                self.distant.tail.asked = false;
            }
            Some(State::Ready(_) | State::Failed(_)) => self.distant.tail.asked = false,
            _ => {}
        }
        let tail = &mut self.distant.tail;
        match tail.coming.as_ref().map(Inbox::try_recv) {
            Some(Ok(found)) => (tail.found, tail.coming) = (found, None),
            Some(Err(TryRecvError::Disconnected)) => tail.coming = None,
            _ => {}
        }
        let due = tail.looked.is_none_or(|l| l.elapsed() > LOOK);
        if open
            && due
            && tail.coming.is_none()
            && matches!(state, Some(State::Ready(_)))
            && let Some(net) = get(&tail.net)
        {
            let (sender, coming) = channel();
            std::thread::spawn(move || sender.send(net.stations()));
            (tail.coming, tail.looked) = (Some(coming), Some(Instant::now()));
        }
    }

    /// Switches it on, and opens the page of Tailscale in the browser if this device is not let in yet.
    pub fn tailscale_sign_in(&mut self) {
        self.editing = None;
        self.distant.tail.wrong = None;
        self.distant.tail.asked = true;
        if !self.is_on(ON) {
            self.toggle(ON);
        }
    }

    /// Forgets the access on this device. In the account it stays in the list until it is removed there.
    pub fn tailscale_sign_out(&mut self) {
        if self.is_on(ON) {
            self.toggle(ON);
        }
        self.distant.tail.put(None);
        self.distant.tail.found.clear();
        self.distant.tail.asked = false;
        if let Some(Err(e)) = file().map(|file| forget(&file)) {
            self.say(format!("The access could not be removed: {e}"));
        }
    }

    pub fn tailscale_words(&self) -> String {
        if !self.is_on(ON) {
            return "Off".into();
        }
        match self.distant.tail.state() {
            Some(State::Ready(own)) => match self.text(SERVER).trim() {
                "" => format!("Signed in, this device is {own}"),
                server => format!("Signed in at {server}, this device is {own}"),
            },
            Some(State::SignIn(_)) => "Waiting for you to sign in".into(),
            Some(State::Starting(None)) => "Connecting".into(),
            Some(State::Starting(Some(why)) | State::Failed(why)) => why,
            None => "On".into(),
        }
    }

    /// What the button beside it does.
    pub fn tailscale_deed(&self) -> Option<(&'static str, fn(&mut Station))> {
        let on = self.is_on(ON);
        Some(match self.distant.tail.state() {
            Some(State::Ready(_)) if on => ("Sign out", Self::tailscale_sign_out),
            _ => ("Sign in", Self::tailscale_sign_in),
        })
    }

    pub fn tailscale_json(&self) -> Value {
        let state = self
            .distant
            .tail
            .state()
            .filter(|_| self.is_on(ON) || cfg!(test));
        let page = match &state {
            Some(State::SignIn(page)) => Some(page),
            _ => None,
        };
        json!({
            "on": self.is_on(ON),
            "state": self.tailscale_words(),
            "signed_in": matches!(state, Some(State::Ready(_))),
            "waiting_for_person_at": page,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_what_is_in_the_network() {
        for (address, inside) in [
            ("station://100.64.0.2:7388", true),
            ("station://shack.tail1.ts.net:7388", true),
            ("station://[fd7a:115c:a1e0::2]:7388", true),
            ("station://192.168.1.2:7388", false),
            ("usb", false),
        ] {
            assert_eq!(is_in_there(address), inside, "{address}");
        }
    }

    #[test]
    fn the_second_station_has_a_number() {
        let found = |name: &str| Found {
            name: name.into(),
            address: [100, 64, 0, 2].into(),
        };
        let tail = Tail {
            found: vec![found(STATION), found(&format!("{STATION}-1"))],
            ..Default::default()
        };
        let all: Vec<_> = tail.stations().collect();
        assert_eq!(all[0].name, "Through Tailscale");
        assert_eq!(all[0].address, "station://100.64.0.2:7388");
        assert_eq!(all[1].name, "Through Tailscale, station 2");
    }
}
