// SPDX-License-Identifier: MPL-2.0

//! "Add a station" for somebody who has never done it: which computer stands beside the radio, how the radio is connected
//! to it, what to do there, and then the station appears by itself.

use gpui::{Context, Div, div, px, rgb};
use perfect_sdr_engine::is_remote;
use serde_json::{Value, json};

use crate::commands::find;
use crate::phone::kit::two_lines;
use crate::remote::{ADDRESS, PASSWORD};
use crate::station::*;
use crate::tablet::card;
use crate::theme::*;
use crate::words::prelude::*;
use crate::words::raw;

const DOWNLOADS: &str = "https://github.com/perfect-sdr/perfect-sdr/releases";
const GUIDE: &str = "https://github.com/perfect-sdr/perfect-sdr/blob/main/docs/home-server.md";
const GUIDE_TRANSCEIVER: &str =
    "https://github.com/perfect-sdr/perfect-sdr/blob/main/docs/remote-station.md";

/// The computer beside the radio.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Computer {
    #[default]
    Pi,
    Linux,
    Windows,
    Mac,
    /// It runs Perfect SDR already, so there is nothing to do on it.
    Ready,
}

impl Computer {
    pub const ALL: [(Computer, &str); 5] = [
        (Computer::Pi, "Raspberry Pi"),
        (Computer::Linux, "Mini PC with Linux"),
        (Computer::Windows, "Windows PC"),
        (Computer::Mac, "Mac"),
        (Computer::Ready, "A station that runs already"),
    ];

    /// Whether the program without a window runs there. Elsewhere the app itself is the station.
    fn is_server(self) -> bool {
        matches!(self, Computer::Pi | Computer::Linux)
    }
}

/// How the radio is connected to that computer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Plug {
    #[default]
    Usb,
    Network,
    Transceiver,
}

impl Plug {
    pub const ALL: [(Plug, &str); 3] = [
        (Plug::Usb, "SDR on its USB"),
        (Plug::Network, "SDR in the network"),
        (Plug::Transceiver, "Transceiver"),
    ];
}

/// Loads the package of this version, installs it, and starts the station with the computer. The names of the packages
/// have the word that `uname -m` says, so one line is right for a Raspberry Pi and for a PC.
pub fn command(version: &str) -> String {
    let version = version.split('+').next().unwrap_or(version);
    let file = "perfect-sdr-v$V-linux-$(uname -m).deb";
    format!(
        "sudo apt update && sudo apt install -y curl && cd /tmp && V={version} && curl -fLO \"{DOWNLOADS}/download/v$V/{file}\" && sudo apt install -y \"./{file}\" && sudo perfect-sdr-station --install"
    )
}

/// What to do at the computer, one after the other.
pub fn steps(computer: Computer, plug: Plug) -> Vec<&'static str> {
    let mut all = Vec::new();
    match (computer, plug) {
        (Computer::Ready, _) => return all,
        (_, Plug::Usb) => all.push("Plug the SDR into a USB port of that computer"),
        (_, Plug::Network) => {
            all.push("Leave the SDR where it is. That computer only has to be in the same network");
        }
        (_, Plug::Transceiver) => {
            all.push("Connect the transceiver to that computer, mostly with a USB cable");
        }
    }
    match computer.is_server() {
        true => {
            if computer == Computer::Pi {
                all.push("The Raspberry Pi needs a 64-bit system. Raspberry Pi OS Lite is enough");
            }
            all.push(
                "Open a terminal there, or from this computer with ssh NAME@ADDRESS, and run this line",
            );
        }
        false => {
            all.push("Install Perfect SDR there from the downloads and open it");
            all.push(match plug {
                Plug::Usb => "Choose the SDR there under Radios",
                Plug::Network => "Add the address of the SDR there under Radios",
                Plug::Transceiver => "Set up the transceiver there on the page Transceiver",
            });
            all.push(match plug {
                Plug::Transceiver => {
                    "Switch on Share this radio and Share the transceiver too there, in Settings, Remote access"
                }
                _ => "Switch on Share this radio there, in Settings, Remote access",
            });
        }
    }
    all
}

/// What comes after the line has run.
fn after(computer: Computer, plug: Plug) -> &'static str {
    match (computer.is_server(), plug) {
        (true, Plug::Network) => {
            "It takes a few minutes and ends with a password. When the station is connected, add the address of the SDR below Receivers"
        }
        (true, Plug::Transceiver) => {
            "It takes a few minutes and ends with a password. The guide says how the station learns which transceiver it is"
        }
        (true, Plug::Usb) => {
            "It takes a few minutes and ends with a password. From then on the station starts with that computer"
        }
        (false, _) => "The password stands there beside Share this radio",
    }
}

impl Station {
    /// The form for a station that was found or whose address is known, or the guide.
    pub fn new_station_card(&self, cx: &mut Context<Self>) -> Div {
        let typed = self.text(ADDRESS);
        let all = self.known_stations().into_iter();
        let found = all.into_iter().find(|k| k.is_found && k.address == typed);
        let page = card().flex_none().w_full().max_w(px(820.0)).gap(px(14.0));
        let Some(found) = found else {
            return self.guide(page, cx);
        };
        page.child(bold(raw(&found.name)).text_size(px(normal() + 3.0)))
            .child(dim(
                "It answers in this network. It needs its password only once.",
            ))
            .child(self.station_fields(cx))
    }

    fn station_fields(&self, cx: &mut Context<Self>) -> Div {
        let field = |label: &'static str, name, empty, cx: &mut Context<Self>| {
            column()
                .flex_1()
                .min_w(px(200.0))
                .gap(px(4.0))
                .child(dim(label))
                .child(self.field(name, empty, cx))
        };
        column()
            .w_full()
            .gap(px(10.0))
            .child(
                row()
                    .w_full()
                    .flex_wrap()
                    .items_start()
                    .gap(px(8.0))
                    .child(field("Address", ADDRESS, "Such as 192.168.1.20", cx))
                    .child(field("Password", PASSWORD, "The one the station shows", cx)),
            )
            .child(
                dim("Lost it? On a Raspberry Pi or a PC with Linux, perfect-sdr-station --password shows it. In the app it stands beside Share this radio.")
                    .text_size(px(small())),
            )
            .child(
                row().child(
                    button("connect remote", "Connect", MAIN)
                        .on_click(Self::act(cx, Self::connect_new_station)),
                ),
            )
            .child(self.ask_owner_part(cx))
    }

    fn guide(&self, page: Div, cx: &mut Context<Self>) -> Div {
        let (computer, plug) = (self.manage.computer, self.manage.plug);
        let numbered = |number: usize, title: &'static str, inside: Div| {
            row()
                .w_full()
                .items_start()
                .gap(px(12.0))
                .child(
                    row()
                        .flex_none()
                        .size(px(26.0))
                        .rounded(px(13.0))
                        .justify_center()
                        .bg(rgb(hue().button))
                        .child(bold(raw(number.to_string()))),
                )
                .child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .pt(px(3.0))
                        .gap(px(8.0))
                        .child(bold(title))
                        .child(inside),
                )
        };
        let computers = Computer::ALL
            .into_iter()
            .enumerate()
            .map(|(i, (one, label))| {
                let on = one == computer;
                button(("station computer", i), label, on)
                    .flex_none()
                    .pressed(on)
                    .on_click(Self::act(cx, move |s| s.manage.computer = one))
            });
        let computers: Vec<_> = computers.collect();
        let plugs = Plug::ALL.into_iter().enumerate().map(|(i, (one, label))| {
            let on = one == plug;
            button(("station plug", i), label, on)
                .flex_none()
                .pressed(on)
                .on_click(Self::act(cx, move |s| s.manage.plug = one))
        });
        let plugs: Vec<_> = plugs.collect();
        let chips = || row().w_full().flex_wrap().gap(px(6.0));
        let page = page
            .child(bold("Add a station").text_size(px(normal() + 3.0)))
            .child(dim(
                "A station is a computer beside your radio. It needs Perfect SDR too, so that this device can reach the radio through it.",
            ))
            .child(numbered(
                1,
                "Which computer is beside the radio?",
                chips().children(computers),
            ));
        if computer == Computer::Ready {
            return page.child(numbered(
                2,
                "Choose it here, or type its address",
                self.appears(cx),
            ));
        }
        page.child(numbered(
            2,
            "How is the radio connected to it?",
            chips().children(plugs),
        ))
        .child(numbered(
            3,
            "Do this on that computer",
            self.there(computer, plug, cx),
        ))
        .child(numbered(
            4,
            "Then it appears here by itself",
            self.appears(cx),
        ))
    }

    /// What to do at that computer, with the line to run.
    fn there(&self, computer: Computer, plug: Plug, cx: &mut Context<Self>) -> Div {
        let steps = steps(computer, plug).into_iter().map(|step| {
            row()
                .w_full()
                .items_start()
                .gap(px(10.0))
                .child(square(hue().text_faint, 6.0).rounded(px(3.0)).mt(px(7.0)))
                .child(div().flex_1().min_w_0().child(step))
        });
        let steps: Vec<_> = steps.collect();
        let line = computer.is_server().then(|| {
            let line = command(crate::VERSION);
            let copied = line.clone();
            row()
                .w_full()
                .p(px(10.0))
                .gap(px(10.0))
                .rounded(px(8.0))
                .bg(rgb(hue().button))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .font_family("monospace")
                        .text_size(px(small()))
                        .child(raw(line)),
                )
                .child(
                    button("copy station line", "Copy", MAIN)
                        .flex_none()
                        .named("Copy the line")
                        .on_click(Self::act(cx, move |s| {
                            s.copy = Some(copied.clone());
                            s.say("The line is copied");
                        })),
                )
        });
        let guide = match plug {
            Plug::Transceiver => GUIDE_TRANSCEIVER,
            _ => GUIDE,
        };
        column()
            .w_full()
            .gap(px(8.0))
            .children(steps)
            .children(line)
            .child(dim(after(computer, plug)))
            .child(
                row()
                    .w_full()
                    .flex_wrap()
                    .gap(px(8.0))
                    .child(
                        button("station downloads", "Downloads", false)
                            .flex_none()
                            .on_click(Self::act(cx, |s| s.shared.open = Some(DOWNLOADS.into()))),
                    )
                    .child(
                        button("station guide", "Guide", false)
                            .flex_none()
                            .on_click(Self::act(cx, move |s| s.shared.open = Some(guide.into()))),
                    ),
            )
    }

    /// Those that answer and are not used yet, and the fields for one that does not.
    fn appears(&self, cx: &mut Context<Self>) -> Div {
        let new = self.known_stations().into_iter();
        let new = new.filter(|k| k.is_found && !k.is_saved && is_remote(&k.address));
        let new = new.enumerate().map(|(i, known)| {
            let shown = known.address.trim_start_matches("station://").to_string();
            let address = known.address;
            row()
                .w_full()
                .min_h(px(tap(52.0)))
                .px(px(12.0))
                .gap(px(12.0))
                .rounded(px(9.0))
                .bg(rgb(hue().button))
                .child(square(hue().mark, 10.0).rounded(px(5.0)))
                .child(two_lines(raw(&known.name), raw(shown)))
                .child(
                    button(("take new station", i), "Use this one", MAIN)
                        .flex_none()
                        .named(format!("Use this one, {}", raw(&known.name)))
                        .on_click(Self::act(cx, move |s| s.show_new_station(&address))),
                )
        });
        let new: Vec<_> = new.collect();
        let words = match new.is_empty() {
            true => {
                "Nothing new yet. This device looks again every few seconds, while both are in the same network"
            }
            false => "These answer in your network",
        };
        column()
            .w_full()
            .gap(px(8.0))
            .child(dim(words))
            .children(new)
            .child(dim(
                "In another network, or if it does not appear, type its address",
            ))
            .child(self.station_fields(cx))
    }

    /// The same for other programs.
    pub fn new_station_json(&self, computer: &str, plug: Option<&str>) -> Result<Value, String> {
        let computer = find("new_station", computer, Computer::ALL.to_vec(), |c| c.1)?.0;
        let plug = match plug.filter(|p| !p.is_empty()) {
            Some(plug) => find("radio_at", plug, Plug::ALL.to_vec(), |p| p.1)?.0,
            None => Plug::default(),
        };
        let line = computer.is_server().then(|| command(crate::VERSION));
        Ok(json!({
            "steps_there": steps(computer, plug),
            "line_to_run_there": line,
            "after": after(computer, plug),
            "downloads": DOWNLOADS,
            "then": "The person types the password that is shown there, on the screen Stations, or radio connects it",
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_line_is_right_for_every_linux_computer() {
        let line = command("0.77.0+1a2b3c");
        assert!(line.contains("V=0.77.0 &&") && !line.contains('+'));
        assert!(line.contains("releases/download/v$V/perfect-sdr-v$V-linux-$(uname -m).deb"));
        assert!(line.ends_with("sudo perfect-sdr-station --install"));
    }

    #[test]
    fn says_what_to_do_everywhere() {
        for (computer, _) in Computer::ALL {
            for (plug, _) in Plug::ALL {
                let steps = steps(computer, plug);
                assert_eq!(steps.is_empty(), computer == Computer::Ready);
                let shares = steps.iter().any(|s| s.contains("Share this radio"));
                assert_eq!(
                    shares,
                    matches!(computer, Computer::Windows | Computer::Mac)
                );
            }
        }
    }
}
