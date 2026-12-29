// SPDX-License-Identifier: MPL-2.0

//! Which screens are in the menu. Nobody needs all of them, so each can be left out, one by one or with a ready group.
//!
//! A new screen gets a line in [`MODULES`], and its name in the [`GROUPS`] it belongs to. The menu of a computer and an
//! iPad, the tools of a phone, the settings, the setup at the first start and the MCP server follow from these lists.
//! What is left out still works: the search, a link from another screen and other programs open it, and while it is open
//! it is in the menu.

use serde_json::{Value, json};

use crate::dialogs::Item;
use crate::station::*;
use crate::tablet::beside;

/// The page of the settings.
pub const PAGE: &str = "Modules";

pub struct Module {
    /// As it is called in the menu.
    pub name: &'static str,
    /// The switch that puts it there.
    pub switch: &'static str,
    pub picture: &'static str,
    /// `None` for the recordings, which are a page and no screen.
    pub screen: Option<Screen>,
    /// A few words for the setup.
    pub about: &'static str,
    pub help: &'static str,
}

/// In the order of the menu. Listen, Search and Settings are always there.
pub const MODULES: &[Module] = &[
    Module {
        name: "Satellites",
        switch: "Satellites module",
        picture: "sat",
        screen: Some(Screen::Satellites),
        about: "Passes, map and Doppler",
        help: "Shows Satellites in the menu: when which satellite comes by, where it is, and its signals with the Doppler shift corrected.",
    },
    Module {
        name: "Logbook",
        switch: "Logbook module",
        picture: "log",
        screen: Some(Screen::Logbook),
        about: "Every contact you make",
        help: "Shows Logbook in the menu, and the log beside the waterfall. Without it your contacts stay where they are.",
    },
    Module {
        name: "QSL cards",
        switch: "QSL cards module",
        picture: "qsl",
        screen: Some(Screen::Cards),
        about: "Design and print your cards",
        help: "Shows QSL cards in the menu: the designs of the cards for your contacts, and an editor to make your own.",
    },
    Module {
        name: "Awards",
        switch: "Awards module",
        picture: "award",
        screen: Some(Screen::Awards),
        about: "Countries, zones and parks",
        help: "Shows Awards in the menu: which countries, zones and parks you have worked, and which are confirmed.",
    },
    Module {
        name: "Online logs",
        switch: "Online logs module",
        picture: "cloud",
        screen: Some(Screen::Online),
        about: "LoTW, eQSL, QRZ and others",
        help: "Shows Online logs in the menu: what LoTW, eQSL, QRZ, Club Log and others have of your logbook, what is missing there and what is confirmed.",
    },
    Module {
        name: "Scan",
        switch: "Scan module",
        picture: "spec",
        screen: Some(Screen::Scan),
        about: "Finds signals in a band",
        help: "Shows Scan in the menu: searches a band or a list of channels for signals.",
    },
    Module {
        name: "DX spots",
        switch: "DX spots module",
        picture: "tag",
        screen: Some(Screen::Spots),
        about: "Who is on the air where",
        help: "Shows DX spots in the menu: stations that others have just heard, as a list and as a band map.",
    },
    Module {
        name: "SSTV",
        switch: "SSTV module",
        picture: "sstv",
        screen: Some(Screen::Sstv),
        about: "Pictures sent by radio",
        help: "Shows SSTV in the menu: receives pictures that amateurs and the space station send.",
    },
    Module {
        name: "FT8",
        switch: "FT8 module",
        picture: "ft8",
        screen: Some(Screen::Ft8),
        about: "Short messages from far away",
        help: "Shows FT8 in the menu: reads the short messages of everybody in an FT8 or FT4 channel at once.",
    },
    Module {
        name: "Digital",
        switch: "Digital module",
        picture: "data",
        screen: Some(Screen::Digital),
        about: "Text by PSK31, RTTY and Morse",
        help: "Shows Digital in the menu: writes and reads text in PSK31, RTTY, Olivia, Morse code and many other modes.",
    },
    Module {
        name: "Weather",
        switch: "Weather module",
        picture: "weather",
        screen: Some(Screen::Weather),
        about: "Pictures from weather satellites",
        help: "Shows Weather in the menu: draws the pictures that the weather satellites Meteor-M send while they pass.",
    },
    Module {
        name: "Propagation",
        switch: "Propagation module",
        picture: "map",
        screen: Some(Screen::Propagation),
        about: "Which bands are open now",
        help: "Shows Propagation in the menu: the sun, the magnetic field and which shortwave bands are open.",
    },
    Module {
        name: "Handhelds",
        switch: "Handhelds module",
        picture: "handheld",
        screen: Some(Screen::Handhelds),
        about: "Your handheld radios and what is in them",
        help: "Shows Handhelds in the menu: the list of your handheld radios with what is in each one and its backups. Programs them over their cable.",
    },
    Module {
        name: "Calendar",
        switch: "Calendar module",
        picture: "cal",
        screen: Some(Screen::Calendar),
        about: "Nets, contests and reminders",
        help: "Shows Calendar in the menu: your appointments with reminders, and what the app does when their time comes.",
    },
    Module {
        name: "Contact guide",
        switch: "Contact guide module",
        picture: "guide",
        screen: Some(Screen::Guide),
        about: "What to say, and when it counts",
        help: "Shows Contact guide in the menu: what to say and wait for in each kind of contact, and when it counts.",
    },
    Module {
        name: "Recordings",
        switch: "Recordings module",
        picture: "folder",
        screen: None,
        about: "Record, plan, listen again",
        help: "Shows Recordings in the menu: what was recorded, and recordings at a time you choose.",
    },
    Module {
        name: "Transceiver",
        switch: "Transceiver module",
        picture: "radio",
        screen: Some(Screen::Rig),
        about: "Your radio, on the screen",
        help: "Shows Transceiver in the menu: the radio beside your computer with its frequency, meters, buttons and sliders.",
    },
    Module {
        name: "Rotator",
        switch: "Rotator module",
        picture: "dish",
        screen: Some(Screen::Rotator),
        about: "Turns the antenna",
        help: "Shows Rotator in the menu: where the antenna points on dials and a map, and everything to turn it.",
    },
    Module {
        name: "Stations",
        switch: "Stations module",
        picture: "station",
        screen: Some(Screen::Stations),
        about: "Your radio at home, from anywhere",
        help: "Shows Stations in the menu: the computers with your radios elsewhere, their receivers, who may use them, and their public page.",
    },
    Module {
        name: "Transmit",
        switch: "Transmit module",
        picture: "tx",
        screen: Some(Screen::Transmit),
        about: "Voice and Morse code",
        help: "Shows the part to transmit, beside the waterfall or in the menu where there is no room for it.",
    },
];

/// Modules that go together.
pub struct Group {
    pub name: &'static str,
    pub picture: &'static str,
    pub about: &'static str,
    /// Names of [`MODULES`]; empty means all.
    has: &'static [&'static str],
}

pub const GROUPS: &[Group] = &[
    Group {
        name: "Everything",
        picture: "grid",
        about: "The whole station, nothing left out.",
        has: &[],
    },
    Group {
        name: "Make contacts",
        picture: "tx",
        about: "Call, answer, log and send cards.",
        has: &[
            "Logbook",
            "QSL cards",
            "Awards",
            "Online logs",
            "DX spots",
            "FT8",
            "Digital",
            "Propagation",
            "Handhelds",
            "Calendar",
            "Contact guide",
            "Transceiver",
            "Rotator",
            "Stations",
            "Transmit",
        ],
    },
    Group {
        name: "Satellites",
        picture: "sat",
        about: "The space station, weather satellites, QO-100.",
        has: &[
            "Satellites",
            "Weather",
            "Rotator",
            "Logbook",
            "SSTV",
            "Handhelds",
            "Recordings",
            "Transmit",
        ],
    },
    Group {
        name: "Just listen",
        picture: "listen",
        about: "Find signals, hear them, record them.",
        has: &[
            "Scan",
            "SSTV",
            "FT8",
            "Digital",
            "Propagation",
            "Recordings",
            "Stations",
        ],
    },
];

impl Group {
    pub fn has(&self, module: &Module) -> bool {
        self.has.is_empty() || self.has.contains(&module.name)
    }
}

pub fn switches() -> impl Iterator<Item = &'static str> {
    MODULES.iter().map(|m| m.switch)
}

fn of(screen: Screen) -> Option<&'static Module> {
    MODULES.iter().find(|m| m.screen == Some(screen))
}

/// The page of the settings.
pub fn settings() -> Vec<(&'static str, Item)> {
    let all = switches().map(|switch| (switch, Item::Check));
    let again = Item::State(
        |_| "Callsign, modules and radio".into(),
        |_| Some(("Open", Station::open_welcome)),
    );
    all.chain([("Setup, step by step", again)]).collect()
}

/// The sentence about a line of that page.
pub fn about(name: &str) -> &'static str {
    let module = MODULES.iter().find(|m| m.switch == name);
    module.map_or("", |m| m.about)
}

/// The text of the info button of a switch.
pub fn help(name: &str) -> &'static str {
    let module = MODULES.iter().find(|m| m.switch == name);
    module.map_or("", |m| m.help)
}

impl Station {
    /// Whether the menu has this screen because somebody wants it there.
    pub fn has_module(&self, screen: Screen) -> bool {
        of(screen).is_none_or(|m| self.is_on(m.switch))
    }

    /// The same for the recordings.
    pub fn has_recordings_module(&self) -> bool {
        let module = MODULES.iter().find(|m| m.screen.is_none());
        module.is_none_or(|m| self.is_on(m.switch))
    }

    pub fn modules_left_out(&self) -> usize {
        switches().filter(|s| !self.is_on(s)).count()
    }

    /// The parts beside the waterfall go with their module. They can still be opened alone.
    pub fn follow_module(&mut self, switch: &str) {
        let part = match MODULES.iter().find(|m| m.switch == switch) {
            Some(m) if m.screen == Some(Screen::Logbook) => beside::LOG,
            // What is being recorded there needs its button to stop.
            Some(m) if m.screen == Some(Screen::Transmit) && !self.is_testing() => beside::SEND,
            _ => return,
        };
        if self.is_on(part) != self.is_on(switch) {
            self.toggle(part);
        }
    }

    /// Shows the modules of these groups and leaves out the others.
    pub fn use_groups(&mut self, groups: &[&Group]) {
        for module in MODULES {
            let wanted = groups.iter().any(|g| g.has(module));
            if self.is_on(module.switch) != wanted {
                self.toggle(module.switch);
            }
        }
    }

    pub fn modules_state(&self) -> Value {
        let modules = MODULES.iter();
        let modules = modules
            .map(|m| json!({"name": m.name, "switch": m.switch, "in_menu": self.is_on(m.switch)}));
        let groups = GROUPS.iter().map(|g| {
            let has = MODULES.iter().filter(|m| g.has(m)).map(|m| m.name);
            json!({"name": g.name, "modules": has.collect::<Vec<_>>()})
        });
        json!({
            "modules": modules.collect::<Vec<_>>(),
            "groups": groups.collect::<Vec<_>>(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_screen_can_be_left_out_but_the_first() {
        for screen in Screen::ALL {
            let there = of(screen).is_some();
            assert_eq!(there, screen != Screen::Receive, "{screen:?}");
        }
    }

    #[test]
    fn groups_have_modules_that_exist() {
        for group in GROUPS {
            for name in group.has {
                let there = MODULES.iter().any(|m| m.name == *name);
                assert!(there, "{} has {name}", group.name);
            }
        }
        // Otherwise a module would only be found by those who take everything.
        for module in MODULES {
            let groups = GROUPS.iter().filter(|g| !g.has.is_empty());
            assert!(groups.clone().any(|g| g.has(module)), "{}", module.name);
        }
    }
}
