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
        match (part, crate::theme::phone()) {
            (Part::Callbook, true) => self.open_settings(crate::lookup::PAGE),
            _ => self.set_up(CALLBOOK, part == Part::Callbook),
        }
    }

    /// Where the settings of a page went, when they are inside a screen now. The phone still has a page for each.
    pub fn moved_settings(&mut self, page: &str) -> bool {
        if crate::theme::phone() {
            return false;
        }
        if page == crate::lookup::PAGE {
            self.choose_log_part(Part::Callbook);
        } else if page == crate::online_logs::PAGE {
            self.choose_log_part(Part::Online);
            self.set_up(crate::online_logs::PAGE, true);
        } else {
            return false;
        }
        true
    }
}
