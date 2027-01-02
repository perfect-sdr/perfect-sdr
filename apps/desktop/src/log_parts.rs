// SPDX-License-Identifier: MPL-2.0

//! What the Logbook screen has besides the contacts: the online logbooks, and the callbooks with the country file.
//!
//! In the menu they are one entry. The online logbooks keep their own screen inside the app, as FT8 does beside the
//! other digital modes; the callbooks are a page of settings that is shown in place of the contacts.

use crate::station::*;

/// The name of the page with the callbooks, which is open or not like the settings of a screen.
pub const CALLBOOK: &str = "Callbook and countries";

/// What the page with the callbooks shows beside its list: one callbook, or one of these.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Beside {
    Callbook,
    Countries,
    Test,
    Options,
}

impl Beside {
    pub const OTHERS: [Beside; 3] = [Beside::Countries, Beside::Test, Beside::Options];

    pub fn label(self) -> &'static str {
        match self {
            Beside::Callbook => crate::lookup::ORDER,
            Beside::Countries => "Countries and awards",
            Beside::Test => "Test the callbooks",
            Beside::Options => "Options",
        }
    }

    pub fn picture(self) -> &'static str {
        match self {
            Beside::Callbook | Beside::Test => "zoom",
            Beside::Countries => "globe",
            Beside::Options => "dsp",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Contacts,
    Statistics,
    Online,
    Callbook,
    Files,
}

/// The names under which the pages with the statistics and the files are open, like the settings of a screen.
pub const STATISTICS: &str = "Logbook statistics";
pub const FILES: &str = "Logbook files";

/// The name under which one part of the logbook tools is open as a page. Its subject says which part.
pub const TOOL: &str = "Logbook tool";

impl Part {
    /// The parts the phone has as tabs.
    pub const ALL: [Part; 3] = [Part::Contacts, Part::Online, Part::Callbook];

    /// Everything under More, in its order there. Each of them is a page in place of the contacts.
    pub const MORE: [Part; 4] = [Part::Statistics, Part::Online, Part::Callbook, Part::Files];

    pub fn label(self) -> &'static str {
        match self {
            Part::Contacts => "Contacts",
            Part::Statistics => "Statistics",
            Part::Online => "Online logs",
            Part::Callbook => CALLBOOK,
            Part::Files => "Files",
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
            Part::Statistics => "Analytics and your radio recap",
            Part::Online => "LoTW, eQSL, QRZ and others",
            Part::Callbook => "HamQTH, QRZ and the country file",
            Part::Files => "Export, import and backup",
        }
    }

    pub fn picture(self) -> &'static str {
        match self {
            Part::Contacts => "log",
            Part::Statistics => "stats",
            Part::Online => "cloud",
            Part::Callbook => "zoom",
            Part::Files => "in",
        }
    }
}

impl Station {
    pub fn logbook_part(&self) -> Part {
        match self.screen {
            Screen::Online => Part::Online,
            _ if self.is_setting_up(CALLBOOK) => Part::Callbook,
            _ if self.is_setting_up(STATISTICS) => Part::Statistics,
            _ if self.is_setting_up(FILES) => Part::Files,
            _ => Part::Contacts,
        }
    }

    pub fn choose_log_part(&mut self, part: Part) {
        self.show(match part {
            Part::Online => Screen::Online,
            _ => Screen::Logbook,
        });
        // The phone has its own page for the callbooks and windows for the others.
        if self.phone.on {
            return match part {
                Part::Callbook => self.open_settings(crate::lookup::PAGE),
                Part::Statistics | Part::Files => self.open_log_tab(part.label()),
                _ => self.set_up(CALLBOOK, false),
            };
        }
        for (page, of) in [
            (CALLBOOK, Part::Callbook),
            (STATISTICS, Part::Statistics),
            (FILES, Part::Files),
        ] {
            self.set_up(page, part == of);
        }
        self.set_up(TOOL, false);
        match part {
            // They begin as their windows do.
            Part::Statistics => {
                self.dialog = None;
                self.log.recap = Default::default();
            }
            Part::Files => {
                self.dialog = None;
                if self.log.tab != crate::log_tools::IMPORT {
                    self.log.tab = crate::log_tools::FILES;
                }
            }
            _ => {}
        }
    }

    /// Shows one part of the logbook tools as a page in place of the contacts, as everything under More is shown.
    pub fn show_log_tool(&mut self, tab: usize) {
        use crate::log_tools::{FILES as FILES_TAB, IMPORT, TABS};
        match tab {
            0 => return self.choose_log_part(Part::Statistics),
            FILES_TAB | IMPORT => {
                self.log.tab = tab;
                self.log.backup = false;
                return self.choose_log_part(Part::Files);
            }
            _ => {}
        }
        let Some(name) = TABS.get(tab) else { return };
        self.choose_log_part(Part::Contacts);
        self.dialog = None;
        self.tablet.writing = false;
        self.log.tab = tab;
        self.set_up_at(TOOL, name);
        self.scroll_up("logbook tool");
        self.look_for_printers();
    }

    /// The part of the logbook tools that is open as a page.
    pub fn log_tool(&self) -> Option<usize> {
        let name = self
            .subject_name(TOOL)
            .filter(|_| self.is_setting_up(TOOL))?;
        crate::log_tools::TABS.iter().position(|t| *t == name)
    }

    /// What stands beside the list of the callbooks.
    pub fn callbook_beside(&self) -> Beside {
        let name = self.subject_name(CALLBOOK);
        let found = Beside::OTHERS.into_iter().find(|b| Some(b.label()) == name);
        found.unwrap_or(Beside::Callbook)
    }

    /// Shows it there, where the callbooks are a page of the logbook. The phone has all of it on one page.
    pub fn show_callbook_beside(&mut self, beside: Beside) {
        if self.is_setting_up(CALLBOOK) {
            self.set_up_at(CALLBOOK, beside.label());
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
            // Who comes for the settings wants the callbooks themselves.
            self.forget_subject(CALLBOOK);
        } else if page == crate::online_logs::PAGE {
            self.choose_log_part(Part::Online);
            self.set_up(crate::online_logs::PAGE, true);
        } else if page == crate::remote::PAGE {
            self.show_stations();
            self.tablet.station_ways = true;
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
