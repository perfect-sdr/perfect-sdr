// SPDX-License-Identifier: MPL-2.0

//! What somebody wants to do with digital modes. Quick contacts are the screen for FT8, the others that for all modes;
//! in the menu they are one.

use super::*;

/// Which of the two screens was used last.
pub const LAST: &str = "Last digital screen";
const QUICK: &str = "FT8";
/// Reads only what was chosen, instead of all signals of the mode.
pub const ALONE: &str = "Only the chosen signal";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Job {
    /// FT8 and FT4.
    Quick,
    /// Text that people type.
    Chat,
    Morse,
    /// APRS and other packets.
    Places,
}

impl Job {
    pub const ALL: [Job; 4] = [Job::Quick, Job::Chat, Job::Morse, Job::Places];

    pub fn label(self) -> &'static str {
        match self {
            Job::Quick => "Quick contacts",
            Job::Chat => "Typed chat",
            Job::Morse => "Morse code",
            Job::Places => "Positions",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Job::Quick => "FT8, FT4",
            Job::Chat => "PSK31, RTTY, Olivia \u{2026}",
            Job::Morse => "CW",
            Job::Places => "APRS, packet",
        }
    }

    pub fn picture(self) -> &'static str {
        match self {
            Job::Quick => "quick-contacts",
            Job::Chat => "typed-chat",
            Job::Morse => "morse-code",
            Job::Places => "positions",
        }
    }

    /// To which of them a mode of the Digital screen belongs.
    pub fn of(mode: &str) -> Self {
        match family_of(mode) {
            CW => Job::Morse,
            "Packet" => Job::Places,
            _ => Job::Chat,
        }
    }
}

/// Whether this is one of the two screens.
pub fn is_digital(screen: Screen) -> bool {
    matches!(screen, Screen::Ft8 | Screen::Digital)
}

impl Station {
    pub fn job(&self) -> Job {
        match self.screen {
            Screen::Ft8 => Job::Quick,
            _ => Job::of(self.option(MODE)),
        }
    }

    /// Opens the screen from the menu, with what was done last.
    pub fn show_last_digital(&mut self) {
        self.show(match self.text(LAST) == QUICK {
            true => Screen::Ft8,
            false => Screen::Digital,
        });
    }

    /// Remembers which of the two is open.
    pub(super) fn note_job(&mut self) {
        let name = match self.screen {
            Screen::Ft8 => QUICK,
            Screen::Digital => "Digital",
            _ => return,
        };
        if self.text(LAST) != name {
            self.texts.insert(LAST, name.into());
            self.unsaved = true;
        }
    }

    pub fn choose_job(&mut self, job: Job) {
        let was = Job::of(self.option(MODE));
        self.digital.page = parts::Page::List;
        self.digital.side = Default::default();
        if job == Job::Quick {
            return self.show(Screen::Ft8);
        }
        self.show(Screen::Digital);
        if job == was {
            return;
        }
        if was == Job::Chat {
            self.digital.text_mode = Some(self.option(MODE));
        }
        let index = self.selected_on(Screen::Digital);
        let here = self.receivers.get(index).map(|r| r.frequency);
        match job {
            Job::Places => {
                self.digital.before_places = here;
                self.receive_aprs();
            }
            _ => {
                let mode = match job {
                    Job::Morse => CW,
                    _ => self.digital.text_mode.unwrap_or("PSK31"),
                };
                self.choose_digital(mode, false);
                // Nobody writes where the packets are.
                if let Some(hz) = self
                    .digital
                    .before_places
                    .take()
                    .filter(|_| was == Job::Places)
                {
                    self.go_to_usual(hz);
                }
            }
        }
    }

    /// Whether all signals of the mode are read, and not only the chosen one.
    pub fn reads_band(&self) -> bool {
        match self.digital.on_own_screen {
            true => !self.is_on(ALONE),
            false => self.is_on(BAND),
        }
    }

    /// The same for other programs.
    pub fn read_band(&mut self, on: bool) {
        if self.reads_band() != on {
            self.toggle(if self.digital.on_own_screen {
                ALONE
            } else {
                BAND
            });
        }
    }

    /// Whether all signals of this mode can be read at once. Pictures and packets cannot.
    pub fn can_read_band(&self) -> bool {
        matches!(
            work(self.option(MODE), true),
            DigitalWork::Band(_) | DigitalWork::MorseBand
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mode_belongs_to_a_job() {
        assert_eq!(Job::of("PSK31"), Job::Chat);
        assert_eq!(Job::of(CW), Job::Morse);
        assert_eq!(Job::of(APRS), Job::Places);
        assert!(modes().into_iter().all(|m| Job::of(m) != Job::Quick));
    }
}
