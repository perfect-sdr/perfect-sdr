// SPDX-License-Identifier: MPL-2.0

//! Texts that are ready to be sent with one press, in Morse code and in the digital modes. Words in braces are filled in
//! from the settings and from what is typed for the contact.

use crate::log_tools;
use crate::station::*;
use crate::tablet::quick_log::usual_report;

/// The names of the settings. The keys F1 to F8 send them.
pub const READY: [&str; 8] = [
    "Ready text 1",
    "Ready text 2",
    "Ready text 3",
    "Ready text 4",
    "Ready text 5",
    "Ready text 6",
    "Ready text 7",
    "Ready text 8",
];

/// What they are until somebody changes them: the name for the button, a colon and the text.
const USUAL: [&str; 8] = [
    "CQ: CQ CQ CQ de {mycall} {mycall} {mycall} pse k",
    "Answer: {call} de {mycall} {mycall} k",
    "Report: {call} de {mycall} = ur rst {rst} {rst} = name {myname} {myname} = qth {myplace} = loc {mygrid} = hw? {call} de {mycall} k",
    "Station: {call} de {mycall} = pwr {mypower} = ant {myantenna} = hw? {call} de {mycall} k",
    "73: {call} de {mycall} = tnx fer qso {name} = 73 = {call} de {mycall} sk",
    "Again: {call} de {mycall} = sri pse rpt k",
    "QRZ: QRZ? de {mycall} k",
    "Contest: {call} {exchange}",
];

pub const HELP: &str = "The name of the button, a colon and the text. The buttons are below what is read on the Listen screen, and F1 to F8 send them too. \
     Filled in are {mycall}, {myname}, {myplace}, {mygrid}, {mypower} and {myantenna} from the settings and the cards, {call}, {name} and {rst} \
     from the line for a new contact, {exchange} from the contest, {date} and {time} in UTC.";

pub fn texts() -> impl Iterator<Item = (&'static str, String)> {
    READY.into_iter().zip(USUAL.map(String::from))
}

/// The name of the button and the text.
fn parts(setting: &str, number: usize) -> (String, &str) {
    match setting.split_once(':') {
        Some((name, text)) if !name.trim().is_empty() => {
            (name.trim().chars().take(12).collect(), text.trim())
        }
        _ => (format!("Text {}", number + 1), setting.trim()),
    }
}

/// Puts the values into the braces.
fn filled(text: &str, value: impl Fn(&str) -> Result<String, String>) -> Result<String, String> {
    let (mut done, mut rest) = (String::new(), text);
    while let Some((before, after)) = rest.split_once('{') {
        let (name, after) = after
            .split_once('}')
            .ok_or("A brace is not closed in this text")?;
        done += before;
        done += &value(name.trim())?;
        rest = after;
    }
    done += rest;
    // An empty value leaves two spaces.
    let words: Vec<&str> = done.split(' ').filter(|w| !w.is_empty()).collect();
    Ok(words.join(" "))
}

impl Station {
    /// The buttons: the number of the text and its name. Empty ones have none.
    pub fn ready_names(&self) -> Vec<(usize, String)> {
        let all = READY.iter().enumerate();
        let all = all.map(|(i, name)| (i, parts(self.text(name), i)));
        let all = all.filter(|(_, (_, text))| !text.is_empty());
        all.map(|(i, (name, _))| (i, name)).collect()
    }

    /// The text with this number, from 0, with everything filled in.
    pub fn ready_text(&self, number: usize, mode: &str) -> Result<String, String> {
        let name = READY
            .get(number)
            .ok_or("There are eight ready texts, 1 to 8")?;
        match parts(self.text(name), number).1 {
            "" => Err(format!("{name} is empty. Write it in the settings")),
            text => self.fill_in(text, mode),
        }
    }

    /// The station that is written down now.
    fn other_station(&self) -> (String, String, String) {
        let line = self.quick_line();
        let call = line.calls.first().cloned().unwrap_or_default();
        let typed = |field: &str| self.text(field).trim().to_string();
        let first = |a: String, b: String| if a.is_empty() { b } else { a };
        let call = first(call, typed("Call"));
        let known = |call: &str| self.known_as(call, |c| &c.name);
        let name = first(line.name, typed("Name"));
        let name = if name.is_empty() { known(&call) } else { name };
        (call, name, line.sent)
    }

    /// Fills in the braces of a text for this mode.
    pub fn fill_in(&self, text: &str, mode: &str) -> Result<String, String> {
        if !text.contains('{') {
            return Ok(text.to_string());
        }
        let (call, name, sent) = self.other_station();
        let own = |field: &str| self.text(field).trim().to_string();
        let on_card = |key: &str| {
            let field = crate::cards::OWN.iter().find(|o| o.1 == key);
            field.map_or(String::new(), |f| own(f.0))
        };
        let needed = |value: String, else_: &str| match value.is_empty() {
            true => Err(else_.to_string()),
            false => Ok(value),
        };
        let now = now();
        filled(text, |field| match field.to_lowercase().as_str() {
            "mycall" => needed(
                own("Callsign"),
                "Enter your callsign in Settings, Station first",
            ),
            "mygrid" => Ok(own("Grid locator")),
            "call" => needed(
                call.clone(),
                "Type the callsign of the other station into the line for a new contact first",
            ),
            "name" => Ok(name.clone()),
            "rst" => Ok(match sent.is_empty() {
                true => usual_report(mode).to_string(),
                false => sent.clone(),
            }),
            "exchange" => needed(
                self.next_exchange(),
                &format!(
                    "Type what you send in the contest into {}",
                    log_tools::EXCHANGE
                ),
            ),
            "date" => Ok(date_at(now)),
            "time" => Ok(clock_at(now).chars().take(5).collect()),
            field @ ("myname" | "myplace" | "mypower" | "myantenna") => {
                Ok(on_card(&field.replacen("my", "my_", 1)))
            }
            other => Err(format!("Nobody knows what {{{other}}} is")),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_has_a_name() {
        assert_eq!(
            parts("CQ: test de Q1ABC", 0),
            ("CQ".into(), "test de Q1ABC")
        );
        assert_eq!(parts("only words", 3), ("Text 4".into(), "only words"));
        assert_eq!(parts("", 1), ("Text 2".into(), ""));
        assert_eq!(parts("A name far too long: x", 1).0, "A name far t");
    }

    #[test]
    fn braces_are_filled_in() {
        let value = |name: &str| match name {
            "call" => Ok("Q1ABC".to_string()),
            "name" => Ok(String::new()),
            _ => Err("unknown".to_string()),
        };
        let done = |text| filled(text, value);
        assert_eq!(done("{call} de {name} me").unwrap(), "Q1ABC de me");
        assert_eq!(done("nothing").unwrap(), "nothing");
        assert!(done("{what}").is_err() && done("{call").is_err());
    }

    #[test]
    fn all_usual_texts_have_names_and_known_words() {
        let known =
            "mycall myname myplace mygrid mypower myantenna call name rst exchange date time";
        for (i, text) in USUAL.iter().enumerate() {
            assert!(!parts(text, i).0.starts_with("Text"));
            filled(text, |f| {
                assert!(known.split(' ').any(|k| k == f), "{f}");
                assert!(HELP.contains(&format!("{{{f}}}")), "{f}");
                Ok(String::new())
            })
            .unwrap();
        }
    }
}
