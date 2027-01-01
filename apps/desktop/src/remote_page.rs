// SPDX-License-Identifier: MPL-2.0

//! The page Remote access of the settings: the stations, the ways to them from outside, and this computer as a station.
//!
//! It is the same on every device. What is only here are the list of the stations, the list of the ways and the steps.

use gpui::{Context, Div, Stateful, div, px, rgb};

use perfect_sdr_engine::is_remote;

use crate::config;
use crate::dialogs::Item;
use crate::phone::kit::two_lines;
use crate::remote::{ADDRESS, DATA, PASSWORD, station_of};
use crate::station::*;
use crate::stations::station_title;
use crate::theme::*;
use crate::words::prelude::*;
use crate::words::{raw, t};
use crate::{sharing, tailscale};

/// The lists on the page.
pub const STATIONS: &str = "Choose or add a station";
pub const STEPS: &str = "Steps";
/// The choice of the way from outside.
pub const WAY: &str = "Way from outside";
pub const TAILSCALE: &str = "Tailscale";
pub const NETBIRD: &str = "NetBird";
pub const OWN_SERVER: &str = "Own server";
pub const OPEN_PORT: &str = "Open port";
pub const WAYS: &[&str] = &[TAILSCALE, NETBIRD, OWN_SERVER, OPEN_PORT];

const GET_NETBIRD: &str = "NetBird app";
const HEADSCALE: &str = "Headscale";
const GUIDE: &str = "Guide to remote access";

/// The ways as they stand below each other, so that all are seen at once.
const ABOUT_WAYS: [(&str, &str); 4] = [
    (
        TAILSCALE,
        "The easiest: built into this app, with your own account",
    ),
    (NETBIRD, "With the NetBird app beside this one"),
    (OWN_SERVER, "Headscale on a server that belongs to you"),
    (OPEN_PORT, "Through your router, without any service"),
];

fn steps(way: &str) -> [&'static str; 3] {
    match way {
        NETBIRD => [
            "Install NetBird on the computer beside the radio and sign in. A NetBird server of your own works too.",
            "Install the NetBird app on this device, sign in with the same account and connect.",
            "Add a station above with the address that NetBird shows for that computer, such as 100.92.10.3.",
        ],
        OWN_SERVER => [
            "Set up Headscale on your server. It does what Tailscale does, without the company.",
            "Type its address here and at the station. It begins with https://.",
            "Press Sign in at both. The page that opens has the command that lets the device in.",
        ],
        OPEN_PORT => [
            "In the router at the station, forward a TCP port to port 7388 of the computer beside the radio.",
            "Add a station above with the public address of that network and the port, such as home.example.org:7388.",
            "The password and the encryption protect the station, but anybody can knock at an open port. The other ways are safer.",
        ],
        _ => [
            "Press Sign in below. The page of Tailscale opens in your browser. An account for yourself costs nothing.",
            "Switch on Tailscale at the station too, with the same account.",
            "The station then stands in the list above. No other app and no open port are needed.",
        ],
    }
}

/// What is on the page, with this way chosen.
pub fn items(way: &str) -> Vec<(&'static str, Item)> {
    use Item::*;
    let account = (
        tailscale::ACCOUNT,
        State(Station::tailscale_words, Station::tailscale_deed),
    );
    let mut items = vec![
        ("Your stations", Heading),
        (STATIONS, Stations),
        (DATA, Options),
        ("From outside your home", Heading),
        (WAY, Ways),
        (STEPS, Steps),
    ];
    match way {
        NETBIRD => items.push((
            GET_NETBIRD,
            State(
                |_| String::new(),
                |_| {
                    Some(("Get it", |s| {
                        s.open_link("https://docs.netbird.io/get-started/install")
                    }))
                },
            ),
        )),
        OWN_SERVER => items.extend([
            (tailscale::SERVER, Text("https://headscale.example.org")),
            (tailscale::ON, Check),
            account,
            (
                HEADSCALE,
                State(
                    |_| String::new(),
                    |_| Some(("Open its website", |s| s.open_link("https://headscale.net"))),
                ),
            ),
        ]),
        OPEN_PORT => {}
        _ => items.extend([(tailscale::ON, Check), account]),
    }
    items.push((
        GUIDE,
        State(
            |_| String::new(),
            |_| {
                Some(("Read", |s| {
                    s.open_link("https://github.com/perfect-sdr/perfect-sdr/blob/main/docs/remote-station.md")
                }))
            },
        ),
    ));
    if !crate::MOBILE {
        items.extend([
            ("This computer as a station", Heading),
            (sharing::ON, Check),
            (
                sharing::STATE,
                State(Station::sharing_words, Station::sharing_deed),
            ),
            (
                sharing::PASSWORD,
                State(
                    |s| match s.sharing_password() {
                        password if password.is_empty() => "Shown while the radio is shared".into(),
                        password => password,
                    },
                    |_| None,
                ),
            ),
            (sharing::RIG, Check),
            (sharing::SOUND, Devices),
            (sharing::MAY_SEND, Check),
            (sharing::MAY_TURN, Check),
        ]);
    }
    items
}

/// A station of the list.
pub struct Known {
    pub name: String,
    pub address: String,
    pub is_saved: bool,
    /// Whether it answers now.
    pub is_found: bool,
}

impl Station {
    fn open_link(&mut self, page: &str) {
        self.shared.open = Some(page.into());
    }

    /// Those that were found, and those whose password is kept.
    pub fn known_stations(&self) -> Vec<Known> {
        let saved = |address: &str| self.distant.passwords.contains_key(address);
        let mut all: Vec<Known> = Vec::new();
        for station in self.distant.stations() {
            all.push(Known {
                is_saved: saved(&station.address),
                is_found: true,
                name: station_title(&station.name, &station.address),
                address: station.address,
            });
        }
        for address in self.distant.passwords.keys() {
            if config::host_and_port(address).is_some() && all.iter().all(|k| k.address != *address)
            {
                all.push(Known {
                    name: station_title("", address),
                    address: address.clone(),
                    is_saved: true,
                    is_found: false,
                });
            }
        }
        all
    }

    /// The radio in use that this station is.
    pub fn device_at(&self, address: &str) -> Option<usize> {
        let mut all = self.radios.iter();
        all.find(|r| station_of(self.address(r.device)) == address)
            .map(|r| r.device)
    }

    /// How many stations are in use now.
    pub fn remote_in_use(&self) -> usize {
        let is_used = |r: &&Radio| r.is_connected() && is_remote(self.address(r.device));
        self.radios.iter().filter(is_used).count()
    }

    /// Connects a station of the list, or asks for its password.
    pub fn use_station(&mut self, address: &str) {
        self.choose_remote(address);
        if !self.text(PASSWORD).is_empty() {
            self.connect_remote();
        }
    }

    /// With `leads`, a button goes on to its place on the Stations screen.
    pub fn station_line(
        &self,
        i: usize,
        known: Known,
        leads: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let Known {
            name,
            address,
            is_saved,
            ..
        } = known;
        let device = self.device_at(&address);
        let tried = device.is_some() && self.attempt().is_some() && device == self.tried_radio();
        let radio = device.and_then(|d| self.radio(d));
        let shown = address.trim_start_matches("station://").to_string();
        let about = match radio {
            Some(radio) => match radio.problem() {
                Some(problem) => format!("{}, {}", raw(&shown), raw(t(problem))),
                None if radio.is_connected() => match self.carries_words(radio.device) {
                    Some(line) => format!("{}, {}", raw(&shown), raw(t(line))),
                    None => format!("{shown}, connected"),
                },
                None => format!("{shown}, connecting"),
            },
            None if is_saved => shown,
            None => format!("{shown}, needs its password"),
        };
        let (label, main) = match (device, tried) {
            (Some(_), false) => ("Disconnect", false),
            (Some(_), true) => ("Cancel", false),
            _ => ("Connect", true),
        };
        let (to, gone) = (address.clone(), address.clone());
        let copy = {
            let address = address.clone();
            is_saved.then(|| {
                row()
                    .id(("copy station", i))
                    .flex_none()
                    .justify_center()
                    .size(px(tap(34.0)))
                    .cursor_pointer()
                    .child(icon("copy", 17.0, hue().text_soft))
                    .named("Copy for another device, with the password")
                    .on_click(Self::act(cx, move |s| s.copy_station(&address)))
            })
        };
        let deed = button(("station", i), label, if main { MAIN } else { Lit::No })
            .flex_none()
            .when(!main, |b| b.bg(rgb(hue().panel)))
            .on_click(Self::act(cx, move |s| match device {
                Some(_) if tried => s.give_up(),
                Some(device) => s.disconnect(device),
                None => s.use_station(&to),
            }));
        let trash = (is_saved && device.is_none()).then(|| {
            row()
                .id(("forget station", i))
                .flex_none()
                .justify_center()
                .size(px(tap(34.0)))
                .cursor_pointer()
                .child(icon("trash", 17.0, hue().text_soft))
                .named(format!("Remove, {}", crate::words::raw(&gone)))
                .on_click(Self::act(cx, move |s| s.forget_address(&gone)))
        });
        row()
            .id(("station line", i))
            .w_full()
            .min_h(px(tap(52.0)))
            .px(px(12.0))
            .gap(px(12.0))
            .rounded(px(9.0))
            .bg(rgb(hue().button))
            .child(
                square(
                    radio
                        .filter(|r| r.is_connected())
                        .map_or(hue().text_faint, |r| r.color()),
                    10.0,
                )
                .rounded(px(5.0)),
            )
            .child(match radio.is_some_and(|r| r.problem().is_some()) {
                true => two_lines(name, about).text_color(rgb(hue().transmit_text)),
                false => two_lines(name, about),
            })
            .children((is_saved && leads).then(|| self.manage_button(i, &address, cx)))
            .children(copy)
            .children(trash)
            .children(
                (device.is_none() || tried || !self.has_more_radios(&address)).then_some(deed),
            )
    }

    /// The stations, and the fields for one that is not in the list.
    pub fn station_list(&self, cx: &mut Context<Self>) -> Div {
        let lines: Vec<_> = self
            .known_stations()
            .into_iter()
            .enumerate()
            .flat_map(|(i, known)| {
                let more = self.station_radios(i, &known.address, cx);
                std::iter::once(self.station_line(i, known, true, cx)).chain(more)
            })
            .collect();
        let head = row()
            .w_full()
            .gap(px(10.0))
            .child(dim(self.distant.words()).flex_1().min_w_0())
            .child(
                button("find stations", "Look again", false)
                    .flex_none()
                    .on_click(Self::act(cx, Self::find_remote)),
            );
        let typed = |label: &'static str, name, empty, cx: &mut Context<Self>| {
            column()
                .w_full()
                .gap(px(4.0))
                .child(dim(label))
                .child(self.field(name, empty, cx))
        };
        column()
            .w_full()
            .gap(px(8.0))
            .child(head)
            .children(lines)
            .child(typed("Address", ADDRESS, "Such as 192.168.1.20", cx))
            .child(typed("Password", PASSWORD, "The one the station shows", cx))
            .child(
                row().child(
                    button("connect remote", "Connect", MAIN)
                        .on_click(Self::act(cx, Self::connect_remote)),
                ),
            )
            .child(self.ask_owner_part(cx))
    }

    /// All ways from outside below each other.
    pub fn way_list(&self, cx: &mut Context<Self>) -> Div {
        let chosen = self.option(WAY);
        let lines = ABOUT_WAYS.map(|(way, about)| {
            let on = way == chosen;
            row()
                .id(gpui::SharedString::from(format!("way {way}")))
                .w_full()
                .min_h(px(tap(52.0)))
                .px(px(12.0))
                .gap(px(12.0))
                .rounded(px(9.0))
                .cursor_pointer()
                .border_2()
                .border_color(rgb(if on { hue().mark } else { hue().button }))
                .bg(rgb(hue().button))
                .child(two_lines(way, about))
                .children(on.then(|| icon("check", 18.0, hue().text_strong)))
                .pressed(on)
                .on_click(Self::act(cx, move |s| s.set_option(WAY, way)))
        });
        column().w_full().gap(px(6.0)).children(lines)
    }

    /// What has to be done for the chosen way.
    pub fn way_steps(&self) -> Div {
        let lines = steps(self.option(WAY)).into_iter().enumerate();
        let lines = lines.map(|(i, step)| {
            row()
                .w_full()
                .items_start()
                .gap(px(10.0))
                .child(bold(format!("{}", i + 1)).flex_none().w(px(16.0)))
                .child(div().flex_1().min_w_0().child(step))
        });
        column().w_full().gap(px(8.0)).children(lines)
    }
}
