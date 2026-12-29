// SPDX-License-Identifier: MPL-2.0

//! What the Logbook screen has besides the contacts: the online logbooks, and the callbooks with the country file.
//!
//! In the menu they are one entry. The online logbooks keep their own screen inside the app, as FT8 does beside the
//! other digital modes; the callbooks are a page of settings that is shown in place of the contacts.

use crate::station::*;

/// The name of the page with the callbooks, which is open or not like the settings of a screen.
pub const CALLBOOK: &str = "Callbook and countries";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Contacts,
    Online,
    Callbook,
}

impl Part {
    pub const ALL: [Part; 3] = [Part::Contacts, Part::Online, Part::Callbook];

    pub fn label(self) -> &'static str {
        match self {
            Part::Contacts => "Contacts",
            Part::Online => "Online logs",
            Part::Callbook => CALLBOOK,
        }
    }

    /// The name where there is little room, as on the phone.
    pub fn short(self) -> &'static str {
        match self {
            Part::Callbook => "Callbook",
            _ => self.label(),
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Part::Contacts => "Every contact you make",
            Part::Online => "LoTW, eQSL, QRZ and others",
            Part::Callbook => "HamQTH, QRZ and the country file",
        }
    }

    pub fn picture(self) -> &'static str {
        match self {
            Part::Contacts => "log",
            Part::Online => "cloud",
            Part::Callbook => "zoom",
        }
    }
}

/// Whether this is one of the screens of the logbook.
pub fn is_logbook(screen: Screen) -> bool {
    matches!(screen, Screen::Logbook | Screen::Online)
}

impl Station {
    pub fn logbook_part(&self) -> Part {
        match self.screen {
            Screen::Online => Part::Online,
            _ if self.is_setting_up(CALLBOOK) => Part::Callbook,
            _ => Part::Contacts,
        }
    }

    pub fn choose_log_part(&mut self, part: Part) {
        self.show(match part {
            Part::Online => Screen::Online,
            _ => Screen::Logbook,
        });
        // The phone has its own page for it.
        match (part, self.phone.on) {
            (Part::Callbook, true) => self.open_settings(crate::lookup::PAGE),
            _ => self.set_up(CALLBOOK, part == Part::Callbook),
        }
    }

    /// Where the settings of a page went, when they are inside a screen now. The phone still has a page for each.
    pub fn moved_settings(&mut self, page: &str) -> bool {
        if page == crate::clock_check::PAGE {
            self.open_settings("Display");
            return true;
        }
        if self.phone.on || !crate::set_up::is_on_screen(page) {
            return false;
        }
        self.dialog = None;
        let on_screen = crate::set_up::ON_SCREENS.iter().find(|p| p.0 == page);
        if let Some((_, screen, subject)) = on_screen {
            match *screen {
                crate::set_up::LISTEN => self.show(Screen::Receive),
                "Digital" => self.show_last_digital(),
                "Satellites" => self.show(Screen::Satellites),
                "Propagation" => self.show(Screen::Propagation),
                _ => {
                    self.show(self.screen);
                    self.dialog = Some(Dialog::Recordings);
                }
            }
            let subject = self.first_subject(page).unwrap_or(subject);
            self.set_up_at(screen, subject);
            return true;
        }
        if page == crate::lookup::PAGE {
            self.choose_log_part(Part::Callbook);
        } else if page == crate::online_logs::PAGE {
            self.choose_log_part(Part::Online);
            self.set_up(crate::online_logs::PAGE, true);
        } else if page == "Transceiver" {
            self.open_connections();
        } else if page == crate::transceiver::keyer::PAGE {
            self.show(Screen::Rig);
            self.set_up_at(crate::transceiver::SET_UP, crate::transceiver::KEYER);
        } else if page == crate::rotor::PAGE {
            self.show(Screen::Rotator);
            self.set_up(crate::rotor::PAGE, true);
        } else {
            return false;
        }
        true
    }
}
