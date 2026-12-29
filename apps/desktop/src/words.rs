// SPDX-License-Identifier: MPL-2.0

//! The app in other languages.
//!
//! Inside the app every text is English: names of switches, options and pages are keys, and other programs read them
//! through the MCP server. A text is only translated in the moment it is shown. [`prelude`] has a `child` and a
//! `children` that do that with every text they are given, so a new screen needs nothing but
//! `use crate::words::prelude::*` instead of GPUI's prelude, and lines in `assets/words`.
//!
//! The files there have the English text on the left and the translation on the right. `{}` stands for a part that
//! changes and is translated too if it is known, `{#}` for a number. A translation that needs the parts in another order
//! writes `{2}` and `{1}`. A text that is not in the file is taken apart at its commas, and what is not known then stays
//! English.
//!
//! What people wrote themselves goes through [`raw`].

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::OnceLock;

use gpui::SharedString;

/// The name of the choice, and of its page in the settings.
pub const CHOICE: &str = "Language";
/// What stands above the choice on that page.
pub const LIST: &str = "Language of the app";
/// Goes along with the system.
pub const SYSTEM: &str = "Like this device";
/// What can be chosen. Every language is called what its speakers call it.
pub const CHOICES: [&str; 4] = [SYSTEM, "English", "Deutsch", "Türkçe"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Language {
    English,
    German,
    Turkish,
}

impl Language {
    /// What its speakers call it. It is shown as it is, so that somebody finds it who reads nothing else on the screen.
    pub fn name(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::German => "Deutsch",
            Self::Turkish => "Türkçe",
        }
    }

    /// What was chosen in the settings.
    pub fn chosen(name: &str) -> Self {
        match name {
            "English" => Self::English,
            "Deutsch" => Self::German,
            "Türkçe" => Self::Turkish,
            _ => Self::of_system(),
        }
    }

    /// From names such as `de-AT`, `tr_TR.UTF-8` or `C`.
    fn of_locale(name: &str) -> Self {
        let language = name.split(['-', '_', '.', '@']).next().unwrap_or("");
        match language.to_ascii_lowercase().as_str() {
            "de" => Self::German,
            "tr" => Self::Turkish,
            _ => Self::English,
        }
    }

    pub fn of_system() -> Self {
        static SYSTEM: OnceLock<Language> = OnceLock::new();
        *SYSTEM.get_or_init(|| match system_locale() {
            // Tests read the English texts, wherever they run.
            Some(name) if !cfg!(test) => Self::of_locale(&name),
            _ => Self::English,
        })
    }

    fn words(self) -> Option<&'static Words> {
        static GERMAN: OnceLock<Words> = OnceLock::new();
        static TURKISH: OnceLock<Words> = OnceLock::new();
        let read = |text| Words::read(text).expect("a test reads the same file");
        match self {
            Self::English => None,
            Self::German => Some(GERMAN.get_or_init(|| read(FILES[0]))),
            Self::Turkish => Some(TURKISH.get_or_init(|| read(FILES[1]))),
        }
    }
}

const FILES: [&str; 2] = [
    include_str!("../assets/words/de.txt"),
    include_str!("../assets/words/tr.txt"),
];

fn system_locale() -> Option<String> {
    sys_locale::get_locale()
}

/// Remembered translations. Numbers that change all the time would make it grow without end.
/// The search alone needs three for every function.
const REMEMBERED: usize = 16384;

thread_local! {
    static LANGUAGE: Cell<Language> = const { Cell::new(Language::English) };
    static KNOWN: RefCell<HashMap<SharedString, SharedString>> = RefCell::new(HashMap::new());
}

pub fn language() -> Language {
    LANGUAGE.get()
}

pub fn set_language(language: Language) {
    if LANGUAGE.replace(language) != language {
        KNOWN.with_borrow_mut(HashMap::clear);
    }
}

/// Stands around a text that is shown as it is.
const RAW: char = '\u{2060}';
/// Stand for such texts while the rest is translated.
const HELD: std::ops::RangeInclusive<char> = '\u{f0000}'..='\u{f00ff}';

/// A text that somebody wrote, such as a remark or the name of a memory. It is never translated.
pub fn raw(text: impl AsRef<str>) -> SharedString {
    match text.as_ref() {
        "" => SharedString::default(),
        text => format!("{RAW}{text}{RAW}").into(),
    }
}

/// The text in the language of the app.
pub fn t(text: impl Into<SharedString>) -> SharedString {
    let text = text.into();
    #[cfg(test)]
    tests::note(&text);
    let Some(words) = language().words() else {
        return match text.contains(RAW) {
            true => text.replace(RAW, "").into(),
            false => text,
        };
    };
    if !text.contains(|c: char| c.is_ascii_alphabetic()) && !text.contains(RAW) {
        return text;
    }
    if let Some(known) = KNOWN.with_borrow(|k| k.get(&text).cloned()) {
        return known;
    }
    let translated: SharedString = words.translate(&text).into();
    #[cfg(test)]
    if translated == text {
        tests::miss(&text);
    }
    KNOWN.with_borrow_mut(|k| {
        if k.len() >= REMEMBERED {
            k.clear();
        }
        k.insert(text, translated.clone());
    });
    translated
}

/// One piece of a text with parts that change.
#[derive(Debug, PartialEq)]
enum Piece {
    Fixed(String),
    /// Anything, or only a number.
    Part {
        number: bool,
    },
}

/// A text with parts that change, taken apart.
struct Pattern {
    pieces: Vec<Piece>,
    /// Letters that have to be there. Of several that fit the one with the most is meant.
    fixed: usize,
    to: &'static str,
}

struct Words {
    whole: HashMap<&'static str, &'static str>,
    /// Those with the most fixed letters first.
    patterns: Vec<Pattern>,
    /// Turkish has two letters i.
    turkish: bool,
}

/// Letters below which a text with parts counts as short.
const SHORT: usize = 9;

/// What texts are taken apart at if they are not known as a whole.
const JOINTS: [&str; 6] = ["\n", " \u{b7} ", ". ", ", ", ": ", " / "];

impl Words {
    fn read(text: &'static str) -> Result<Self, String> {
        let mut words = Self {
            whole: HashMap::new(),
            patterns: Vec::new(),
            turkish: text.contains("in Turkish"),
        };
        for (number, line) in text.lines().enumerate() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (from, to) = line
                .strip_prefix('"')
                .and_then(|l| l.strip_suffix('"'))
                .and_then(|l| l.split_once("\" = \""))
                .ok_or_else(|| format!("line {}: {line}", number + 1))?;
            if from.contains("{}") || from.contains("{#}") {
                let pieces = pieces(from);
                let fixed = pieces.iter().map(|p| match p {
                    Piece::Fixed(text) => text.len(),
                    Piece::Part { .. } => 0,
                });
                let fixed = fixed.sum();
                words.patterns.push(Pattern { pieces, fixed, to });
            } else if words.whole.insert(from, to).is_some() {
                return Err(format!("line {}: {from} is there twice", number + 1));
            }
        }
        words.patterns.sort_by_key(|p| std::cmp::Reverse(p.fixed));
        Ok(words)
    }

    fn translate(&self, text: &str) -> String {
        // Every second piece is raw.
        let pieces: Vec<&str> = text.split(RAW).collect();
        let held = || pieces.iter().skip(1).step_by(2).zip(HELD);
        let mut open = String::new();
        let mut holds = HELD;
        for (i, piece) in pieces.iter().enumerate() {
            match i % 2 {
                0 => open += piece,
                _ => open.extend(holds.next()),
            }
        }
        let mut done = self.find(&open, 0).unwrap_or(open);
        for (own, hold) in held() {
            done = done.replace(hold, own);
        }
        done
    }

    fn find(&self, text: &str, depth: usize) -> Option<String> {
        if !text.contains(|c: char| c.is_ascii_alphabetic()) {
            return None;
        }
        if let Some(found) = self.whole.get(text) {
            return Some(found.to_string());
        }
        // Spaces and arrows only stand beside the words.
        let bare = text.trim_matches([' ', '"', '\n', '\u{25be}', '\u{203a}', '\u{2039}']);
        if bare.len() < text.len() && !bare.is_empty() {
            let found = self.find(bare, depth)?;
            return Some(text.replacen(bare, &found, 1));
        }
        if depth > 4 {
            return None;
        }
        // A sentence with a comma may stand before or after something else, first where both are known. But a sentence
        // of which most is known is one.
        let most = |p: &Pattern| p.fixed * 2 >= text.len();
        if let Some(found) = self.filled(text, depth, most) {
            return Some(found);
        }
        if let Some(found) = self.beside(text, depth, true) {
            return Some(found);
        }
        if let Some(found) = self.filled(text, depth, |_| true) {
            return Some(found);
        }
        if let Some(found) = self.beside(text, depth, false) {
            return Some(found);
        }
        // A callsign, a code or a number in front of words.
        if let Some((first, words)) = text.split_once(' ')
            && !first.contains(char::is_lowercase)
            && let Some(found) = self.whole.get(words.trim_start())
        {
            return Some(text.replacen(words.trim_start(), found, 1));
        }
        for joint in JOINTS {
            if text.contains(joint) {
                let mut any = false;
                let last = text.split(joint).count() - 1;
                let parts = text.split(joint).enumerate().map(|(i, part)| {
                    // The sentence may be known with its full stop.
                    let whole = format!("{part}.");
                    let stop = joint == ". " && i < last;
                    let ended = |f: String| f.trim_end_matches('.').to_string();
                    let found = match stop && self.whole.contains_key(whole.as_str()) {
                        true => None,
                        false => self.find(part, depth + 1),
                    };
                    let found = match stop {
                        true => found.or_else(|| self.find(&whole, depth + 1).map(ended)),
                        false => found,
                    };
                    any |= found.is_some();
                    found.unwrap_or_else(|| part.to_string())
                });
                let all = parts.collect::<Vec<_>>().join(joint);
                return any.then_some(all);
            }
        }
        self.otherwise_written(text)
    }

    /// What the first pattern that fits makes of the text.
    fn filled(&self, text: &str, depth: usize, may: impl Fn(&Pattern) -> bool) -> Option<String> {
        // Those with hardly a word of their own would swallow whole sentences.
        let sentence = |part: &&str| JOINTS.iter().any(|j| part.contains(j));
        // Most cannot fit, which is cheaper to see than to try.
        let long = self.patterns.partition_point(|p| p.fixed > text.len());
        let may = |p: &&Pattern| may(p) && ends_like(&p.pieces, text);
        self.patterns[long..]
            .iter()
            .filter(may)
            .find_map(|pattern| {
                let parts = fit(&pattern.pieces, text)?;
                if pattern.fixed < SHORT && parts.iter().any(sentence) {
                    return None;
                }
                let parts = parts
                    .into_iter()
                    .map(|p| self.find(p, depth + 1).unwrap_or_else(|| p.to_string()));
                Some(fill(pattern.to, &parts.collect::<Vec<_>>()))
            })
    }

    /// Two texts with a joint between them, of which one is known as a whole. With `both` the other is known too, or
    /// it is the value of what is known.
    fn beside(&self, text: &str, depth: usize, both: bool) -> Option<String> {
        JOINTS.iter().find_map(|joint| {
            let known = |whole: &str, other: &str, value: bool| {
                let found = self.whole.get(whole)?;
                match self.find(other, depth + 1) {
                    Some(other) => Some((*found, other)),
                    None if !both || value => Some((*found, other.to_string())),
                    None => None,
                }
            };
            let (before, after) = text.split_once(joint)?;
            let value = known(before, after, *joint == ": ");
            if let Some((name, value)) = value {
                return Some(format!("{name}{joint}{value}"));
            }
            if let Some((after, before)) = known(after, before, false) {
                return Some(format!("{before}{joint}{after}"));
            }
            let (before, after) = text.rsplit_once(joint)?;
            let (before, after) = known(before, after, false)?;
            Some(format!("{before}{joint}{after}"))
        })
    }

    /// The same words that begin with a small letter instead of a capital one, or the other way round.
    fn otherwise_written(&self, text: &str) -> Option<String> {
        let first = text.chars().next().filter(char::is_ascii_alphabetic)?;
        let small = first.is_ascii_lowercase();
        let other = match small {
            true => first.to_ascii_uppercase(),
            false => first.to_ascii_lowercase(),
        };
        let found = *self.whole.get(format!("{other}{}", &text[1..]).as_str())?;
        let begin = found.chars().next()?;
        let rest = &found[begin.len_utf8()..];
        Some(match (begin, small) {
            // A noun in German has a capital letter wherever it stands.
            (_, true) if !self.turkish => found.to_string(),
            ('I', true) => format!("\u{131}{rest}"),
            ('\u{130}', true) => format!("i{rest}"),
            ('i', false) if self.turkish => format!("\u{130}{rest}"),
            (_, true) => begin.to_lowercase().chain(rest.chars()).collect(),
            (_, false) => begin.to_uppercase().chain(rest.chars()).collect(),
        })
    }
}

fn pieces(text: &str) -> Vec<Piece> {
    let mut pieces = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find('{') {
        let (before, after) = rest.split_at(at);
        let number = after.starts_with("{#}");
        if !number && !after.starts_with("{}") {
            break;
        }
        if !before.is_empty() {
            pieces.push(Piece::Fixed(before.into()));
        }
        pieces.push(Piece::Part { number });
        rest = &after[if number { 3 } else { 2 }..];
    }
    if !rest.is_empty() {
        pieces.push(Piece::Fixed(rest.into()));
    }
    pieces
}

fn ends_like(pieces: &[Piece], text: &str) -> bool {
    match pieces.last() {
        Some(Piece::Fixed(end)) => text.ends_with(end.as_str()),
        _ => true,
    }
}

/// The parts of the text that change, if it is made like this.
fn fit<'a>(pieces: &[Piece], text: &'a str) -> Option<Vec<&'a str>> {
    match pieces {
        [] => text.is_empty().then(Vec::new),
        [Piece::Fixed(fixed), rest @ ..] => {
            let after = text.strip_prefix(fixed.as_str())?;
            // What is put right behind a word may be missing.
            let glued =
                !fixed.ends_with(' ') && rest.iter().all(|p| *p == Piece::Part { number: false });
            match after.is_empty() && glued {
                true => Some(vec![""; rest.len()]),
                false => fit(rest, after),
            }
        }
        [Piece::Part { number }, rest @ ..] => {
            let fits = |part: &str| !part.is_empty() && (!number || is_number(part));
            let ends: Vec<usize> = match rest.first() {
                None => vec![text.len()],
                Some(Piece::Fixed(next)) => {
                    text.match_indices(next.as_str()).map(|m| m.0).collect()
                }
                // Two parts without anything between them cannot be told apart, so the last one gets all.
                Some(Piece::Part { .. }) => {
                    let mut parts = fit(rest, text)?;
                    parts.insert(0, "");
                    return Some(parts);
                }
            };
            ends.into_iter().find_map(|end| {
                let (part, after) = text.split_at(end);
                let mut parts = fits(part).then(|| fit(rest, after))??;
                parts.insert(0, part);
                Some(parts)
            })
        }
    }
}

fn is_number(text: &str) -> bool {
    text.contains(|c: char| c.is_ascii_digit())
        && text
            .chars()
            .all(|c| c.is_ascii_digit() || " .,:+-\u{2212}\u{2013}".contains(c))
}

fn fill(to: &str, parts: &[String]) -> String {
    let mut text = String::new();
    let mut next = 0;
    let mut rest = to;
    while let Some(at) = rest.find('{') {
        text += &rest[..at];
        let end = rest[at..].find('}').map_or(rest.len(), |e| at + e + 1);
        let which = rest[at..end].trim_matches(['{', '}']).parse::<usize>();
        let part = which.map_or(next, |n| n - 1);
        next += 1;
        text += parts.get(part).map_or("", String::as_str);
        rest = &rest[end..];
    }
    text + rest
}

/// GPUI's prelude, with children that speak the language of the app.
pub mod prelude {
    use std::any::Any;
    use std::panic::Location;

    use gpui::{AnyElement, SharedString};

    pub use crate::reader::StatefulInteractiveElement;
    pub use gpui::{
        AppContext as _, InteractiveElement, IntoElement, Role, Styled, StyledImage,
        prelude::FluentBuilder,
    };

    /// A text in the language of the app, and everything else as it is.
    fn spoken<T: IntoElement + 'static>(child: T, at: &'static Location<'static>) -> AnyElement {
        let mut child = Some(child);
        let any: &mut dyn Any = &mut child;
        let text: Option<SharedString> =
            if let Some(text) = any.downcast_mut::<Option<&'static str>>() {
                text.take().map(Into::into)
            } else if let Some(text) = any.downcast_mut::<Option<String>>() {
                text.take().map(Into::into)
            } else if let Some(text) = any.downcast_mut::<Option<SharedString>>() {
                text.take()
            } else {
                None
            };
        match (text, child) {
            (Some(text), _) => crate::reader::text(super::t(text), at),
            (None, Some(child)) => child.into_any_element(),
            (None, None) => unreachable!("only a text is taken out"),
        }
    }

    /// Takes the place of the trait of GPUI with the same name.
    pub trait ParentElement: gpui::ParentElement + Sized {
        #[track_caller]
        fn child(mut self, child: impl IntoElement + 'static) -> Self {
            self.extend(std::iter::once(spoken(child, Location::caller())));
            self
        }

        /// A text that a screen reader leaves out, because it says nothing or was said before.
        fn silent(mut self, text: impl Into<SharedString>) -> Self {
            self.extend(std::iter::once(super::t(text).into_any_element()));
            self
        }

        #[track_caller]
        fn children<T: IntoElement + 'static>(
            mut self,
            children: impl IntoIterator<Item = T>,
        ) -> Self {
            let at = Location::caller();
            self.extend(children.into_iter().map(|c| spoken(c, at)));
            self
        }
    }

    impl<T: gpui::ParentElement> ParentElement for T {}
}

#[cfg(test)]
pub mod tests {
    use std::collections::HashSet;
    use std::io::Write;
    use std::sync::Mutex;

    use super::*;

    /// With PERFECT_SDR_WORDS=file the tests write down every text they show, to find those without a translation.
    pub fn note(text: &str) {
        static SEEN: OnceLock<Option<Mutex<(HashSet<String>, std::fs::File)>>> = OnceLock::new();
        let seen = SEEN.get_or_init(|| {
            let path = std::env::var_os("PERFECT_SDR_WORDS")?;
            let file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path);
            Some(Mutex::new((HashSet::new(), file.unwrap())))
        });
        if let Some(seen) = seen
            && let Ok(mut seen) = seen.lock()
            && seen.0.insert(text.to_string())
        {
            writeln!(seen.1, "{text:?}").unwrap();
        }
    }

    thread_local! {
        static MISSED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }

    pub fn miss(text: &str) {
        MISSED.with_borrow_mut(|m| m.push(text.into()));
    }

    /// The texts that were shown as they are, although another language was chosen.
    pub fn missed() -> Vec<String> {
        MISSED.take()
    }

    fn words(text: &'static str) -> Words {
        Words::read(text).unwrap()
    }

    #[test]
    fn finds_texts_with_parts_that_change() {
        let words = words(
            "\"Open\" = \"Auf\"\n\"{#} contacts\" = \"{} Kontakte\"\n\"{} of {}\" = \"{2}: {1}\"\n\
             \"Saved, {}\" = \"Gespeichert, {}\"\n\"Rises{}{}\" = \"Geht auf{}{}\"",
        );
        let find = |text| words.find(text, 0);
        assert_eq!(find("Open").as_deref(), Some("Auf"));
        assert_eq!(find("12 contacts").as_deref(), Some("12 Kontakte"));
        assert_eq!(find("My contacts"), None);
        assert_eq!(find("Open of 5").as_deref(), Some("5: Auf"));
        assert_eq!(find("DL1ABC, Open").as_deref(), Some("DL1ABC, Auf"));
        assert_eq!(
            find("Saved, 3 contacts").as_deref(),
            Some("Gespeichert, 3 Kontakte")
        );
        assert_eq!(find("DL1ABC, KN41"), None);
        assert_eq!(find("Rises").as_deref(), Some("Geht auf"));
        assert_eq!(find("Rises, Open").as_deref(), Some("Geht auf, Auf"));
        assert_eq!(find(" Open ").as_deref(), Some(" Auf "));
    }

    #[test]
    fn takes_real_sentences_apart() {
        set_language(Language::Turkish);
        for (text, translated) in [
            (
                "Listen, Search and Settings are always there. Change the rest later in Settings, Modules.",
                "Dinle, Ara ve Ayarlar her zaman vardır. Kalanını sonra Ayarlar, Modüller altında değiştir.",
            ),
            (
                "2026-12-20 - 2026-12-20. Most on 2026-12-20: 3.",
                "2026-12-20 - 2026-12-20. En çok 2026-12-20: 3.",
            ),
            ("ISS, in 13 h 02", "ISS, 13 sa 02 dk sonra"),
            ("Off, 1 report on this device", "Kapalı, bu cihazda 1 rapor"),
        ] {
            assert_eq!(t(text), translated);
        }
        set_language(Language::English);
    }

    #[test]
    fn leaves_alone_what_people_wrote() {
        set_language(Language::German);
        let known = "Waterfall";
        assert_ne!(t(known), known);
        assert_eq!(t(raw(known)), known);
        assert_eq!(
            t(format!("{}, {known}", raw(known))),
            format!("{known}, {}", t(known))
        );
        set_language(Language::English);
        assert_eq!(t(raw("Open")), "Open");
    }

    #[test]
    fn knows_the_language_of_the_system() {
        for (name, language) in [
            ("de-AT", Language::German),
            ("de_DE.UTF-8", Language::German),
            ("tr", Language::Turkish),
            ("en-US", Language::English),
            ("C", Language::English),
            ("fr-FR", Language::English),
        ] {
            assert_eq!(Language::of_locale(name), language, "{name}");
        }
    }

    /// Both files have the same texts, and no part of one is lost.
    #[test]
    fn files_are_complete() {
        let lines = |file: &'static str| -> Vec<(&'static str, &'static str)> {
            let lines = file.lines().filter(|l| l.starts_with('"'));
            lines
                .map(|l| l[1..l.len() - 1].split_once("\" = \"").unwrap())
                .collect()
        };
        let mut all: Vec<HashSet<&str>> = Vec::new();
        for file in FILES {
            words(file);
            let lines = lines(file);
            for (from, to) in &lines {
                let count = |text: &str| text.matches('{').count();
                assert_eq!(count(from), count(to), "{from}");
                assert!(!to.trim().is_empty(), "{from}");
            }
            all.push(lines.into_iter().map(|l| l.0).collect());
        }
        let missing: Vec<_> = all[0].symmetric_difference(&all[1]).collect();
        assert!(missing.is_empty(), "{missing:#?}");
    }
}
