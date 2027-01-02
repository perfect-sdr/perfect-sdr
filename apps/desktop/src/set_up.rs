// SPDX-License-Identifier: MPL-2.0

//! Set up: the settings of one screen, as a page of that screen.
//!
//! The settings of the app keep only what is for the whole app. What belongs to one screen is on that screen, always
//! behind the same button at the upper right, [`TAB`]. The page has the subjects at the left and the settings of the
//! chosen one beside them, and nothing on it folds open.
//!
//! A screen gives its subjects as [`Subject`]s: most are a list of settings as the settings of the app have them, cut at
//! its headings by [`subjects`], and some draw themselves. The drawing is in `tablet/set_up.rs`. A phone has no room
//! for two columns and shows the same list as a page of its settings.

use std::collections::{HashMap, HashSet};

use gpui::{AnyElement, Context};

use crate::dialogs::Item;
use crate::station::*;

/// The name of the button, the same on every screen.
pub const TAB: &str = "Set up";

/// Pages of the settings that are inside their screen. The list of the settings does not have them; the phone opens
/// them from the screen as a page of their own.
pub const INSIDE: &[&str] = &[
    crate::lookup::PAGE,
    crate::online_logs::PAGE,
    "Transceiver",
    crate::transceiver::keyer::PAGE,
    crate::rotor::PAGE,
    // It is below the appearance, on every device.
    crate::clock_check::PAGE,
    // Stations and the ways to them are on My stations.
    crate::remote::PAGE,
];

pub type Draw = fn(&mut Station, &mut Context<Station>) -> Vec<AnyElement>;

pub enum Content {
    /// Settings as the settings of the app show them.
    Items(Vec<(&'static str, Item)>),
    /// Something of its own.
    Own(Draw),
}

/// One line of the list at the left, with what it opens.
pub struct Subject {
    pub name: &'static str,
    /// A few words below the name about how it is set, or nothing.
    pub about: String,
    pub content: Content,
}

impl Subject {
    pub fn items(name: &'static str, items: Vec<(&'static str, Item)>) -> Self {
        Self {
            name,
            about: String::new(),
            content: Content::Items(items),
        }
    }

    pub fn own(name: &'static str, draw: Draw) -> Self {
        Self {
            name,
            about: String::new(),
            content: Content::Own(draw),
        }
    }

    pub fn about(mut self, about: impl Into<String>) -> Self {
        self.about = about.into();
        self
    }
}

/// Cuts a page of settings at its headings. What stands before the first one gets the name `first`.
pub fn subjects(first: &'static str, items: Vec<(&'static str, Item)>) -> Vec<Subject> {
    let mut all = vec![Subject::items(first, Vec::new())];
    for (name, item) in items {
        match item {
            Item::Heading => all.push(Subject::items(name, Vec::new())),
            item => {
                if let Some(Content::Items(items)) = all.last_mut().map(|s| &mut s.content) {
                    items.push((name, item));
                }
            }
        }
    }
    all.retain(|s| !matches!(&s.content, Content::Items(items) if items.is_empty()));
    all
}

/// Pages of the settings that are the page Set up of a screen on a computer and an iPad: the page, the screen, and
/// what the subject is called there. The phone, which has no room for it, keeps them in its list of the settings.
pub const ON_SCREENS: [(&str, &str, &str); 8] = [
    (crate::bands::PAGE, LISTEN, "Bands"),
    (crate::waterfall::PAGE, LISTEN, crate::waterfall::PAGE),
    ("Transmit", LISTEN, "Transmit"),
    (crate::digital::PAGE, "Digital", crate::digital::PAGE),
    ("Satellites", "Satellites", "Satellites"),
    (
        crate::sat::sources::PAGE,
        "Satellites",
        "Orbits of satellites",
    ),
    ("Propagation", "Propagation", "Propagation"),
    ("Recording", "Recordings", "Recording"),
];
pub const LISTEN: &str = "Listen";

/// Every screen that has a page Set up, for the links in Settings, with a page of the settings that is there.
pub const SCREENS: [(&str, &str); 8] = [
    (LISTEN, crate::bands::PAGE),
    ("Antenna", crate::rotor::PAGE),
    ("Digital", crate::digital::PAGE),
    ("Satellites", "Satellites"),
    ("Logbook", crate::lookup::PAGE),
    ("Propagation", "Propagation"),
    ("Recordings", "Recording"),
    ("Transceiver", "Transceiver"),
];

/// Whether this page of the settings is on a screen and not in the list of a computer or an iPad.
pub fn is_on_screen(page: &str) -> bool {
    INSIDE.contains(&page) || ON_SCREENS.iter().any(|p| p.0 == page)
}

/// Which screens show their page Set up, and the subject that was open on each.
#[derive(Default)]
pub struct State {
    open: HashSet<&'static str>,
    subject: HashMap<&'static str, &'static str>,
}

impl Station {
    pub fn is_setting_up(&self, screen: &'static str) -> bool {
        self.set_up.open.contains(screen)
    }

    /// Opens the page Set up of a screen, or goes back to what one does there.
    pub fn set_up(&mut self, screen: &'static str, on: bool) {
        self.editing = None;
        match on {
            true => self.set_up.open.insert(screen),
            false => self.set_up.open.remove(screen),
        };
    }

    /// Closes all of them, as somebody does who goes to another screen.
    pub fn leave_all_set_up(&mut self) {
        self.set_up.open.clear();
    }

    /// The settings that a screen shows as its page Set up. A screen with one page of settings has a subject for each
    /// heading of it; one with several has a subject for each page, so that what belongs together stays together.
    pub fn subjects_on(&self, screen: &str) -> Vec<Subject> {
        let pages: Vec<_> = ON_SCREENS.iter().filter(|p| p.1 == screen).collect();
        let items = |page: &str| crate::dialogs::items(page, self.way(page));
        match pages[..] {
            [(page, _, name)] => subjects(name, items(page)),
            _ => {
                let whole = pages
                    .iter()
                    .map(|(page, _, name)| Subject::items(name, items(page)));
                whole.collect()
            }
        }
    }

    /// The subject with which a page of the settings begins on its screen.
    pub fn first_subject(&self, page: &str) -> Option<&'static str> {
        let (_, screen, name) = ON_SCREENS.iter().find(|p| p.0 == page)?;
        let all = self.subjects_on(screen);
        let there = all.iter().any(|s| s.name == *name);
        if there {
            Some(name)
        } else {
            all.first().map(|s| s.name)
        }
    }

    /// Closes it without ending what is being typed, for a screen that is opened to type something there.
    pub fn leave_set_up(&mut self, screen: &'static str) {
        self.set_up.open.remove(screen);
    }

    /// Opens it at one subject.
    pub fn set_up_at(&mut self, screen: &'static str, subject: &'static str) {
        self.set_up(screen, true);
        self.set_up.subject.insert(screen, subject);
    }

    /// The open subject of a screen: the one chosen last if it is still there, else the first.
    pub fn subject_of(&self, screen: &'static str, all: &[Subject]) -> usize {
        let chosen = self.set_up.subject.get(screen);
        let found = chosen.and_then(|name| all.iter().position(|s| s.name == *name));
        found.unwrap_or(0)
    }

    /// The next time the page of a screen begins with its first subject again.
    pub fn forget_subject(&mut self, screen: &'static str) {
        self.set_up.subject.remove(screen);
    }

    pub fn subject_name(&self, screen: &'static str) -> Option<&'static str> {
        self.set_up.subject.get(screen).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuts_a_page_at_its_headings() {
        let items = vec![
            ("Name", Item::Text("")),
            ("Antenna", Item::Heading),
            ("Beam width", Item::Text("")),
            ("Empty", Item::Heading),
            ("Satellites", Item::Heading),
            ("Follow", Item::Check),
            ("Park", Item::Check),
        ];
        let all = subjects("Cable", items);
        let names: Vec<_> = all.iter().map(|s| s.name).collect();
        assert_eq!(names, ["Cable", "Antenna", "Satellites"]);
        let Content::Items(last) = &all[2].content else {
            panic!("no settings");
        };
        assert_eq!(last.len(), 2);
    }

    #[test]
    fn a_page_that_begins_with_a_heading_has_no_first_subject() {
        let items = vec![("Antenna", Item::Heading), ("Beam width", Item::Text(""))];
        let all = subjects("Cable", items);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].name, "Antenna");
    }
}
