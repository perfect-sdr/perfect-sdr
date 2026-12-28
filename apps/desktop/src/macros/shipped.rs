// SPDX-License-Identifier: MPL-2.0

//! The sets that are there at the first start, and the texts of version 0.55 and before, which become a set.

use std::collections::BTreeMap;

use super::set::{BUTTON, Macro, Set, Sets};

/// Title, button, group and text.
type Line = (&'static str, &'static str, &'static str, &'static str);

/// The first seven are where the eight ready texts of earlier versions had them, so that the same keys do the same.
const GENERAL: [Line; 23] = [
    (
        "CQ twice",
        "CQ x2",
        "CQ",
        "CQ CQ de {mycall} {mycall}\nCQ CQ de {mycall} {mycall} pse k",
    ),
    (
        "Call a station",
        "Call",
        "Contact",
        "{call} de {mycall} {mycall} k",
    ),
    (
        "Report",
        "RST",
        "Contact",
        "{call} de {mycall}\nYour report is {rst} {rst}\nName: {myname} {myname}\nQTH: {myplace}\nLocator: {mygrid} {mygrid}\nHow do you copy? {call} de {mycall} k",
    ),
    (
        "My station",
        "Station",
        "Contact",
        "Radio: {myradio}\nAntenna: {myantenna}\nPower: {mypower}\nInterface: {myinterface}\nComputer: {mycomputer}\nProgram: {program} {version}",
    ),
    (
        "73",
        "73",
        "End",
        "Thank you for the contact, {firstname}. 73 and all the best!\n{call} de {mycall} sk",
    ),
    ("Send it again", "Resend", "Contact", "{lastsent}"),
    ("Who is calling?", "QRZ", "CQ", "QRZ? de {mycall} k"),
    (
        "Back to you",
        "BTU",
        "Contact",
        "Back to you, {firstname}. {call} de {mycall} k",
    ),
    (
        "CQ three times",
        "CQ x3",
        "CQ",
        "CQ CQ CQ de {mycall} {mycall} {mycall}\nCQ CQ CQ de {mycall} {mycall} {mycall}\nCQ CQ CQ de {mycall} {mycall} {mycall} pse k",
    ),
    (
        "CQ DX",
        "CQ DX",
        "CQ",
        "CQ DX CQ DX de {mycall} {mycall}\nCQ DX CQ DX de {mycall} {mycall} DX only pse k",
    ),
    (
        "First answer",
        "QSO",
        "Contact",
        "{call} de {mycall}\nHello {firstname}, thank you for the call.\nYour report is {rst} {rst}\nName: {myname} {myname}\nQTH: {myplace}\nLocator: {mygrid}\n{call} de {mycall} k",
    ),
    (
        "Greeting",
        "Greeting",
        "Contact",
        "{call} de {mycall}\nHello {firstname}, nice to meet you on {band}. ",
    ),
    (
        "Name and QTH",
        "Name/QTH",
        "Contact",
        "Name: {myname} {myname}\nQTH: {myplace}\nLocator: {mygrid} {mygrid}",
    ),
    (
        "About me",
        "My info",
        "About me",
        "Name: {myname}\nAge: {myage}\nE-mail: {myemail}\nHomepage: {myhomepage}",
    ),
    (
        "My clubs",
        "Clubs",
        "About me",
        "I am a member of {myclubs}",
    ),
    (
        "QSL card",
        "QSL",
        "End",
        "The contact is in my log, and I will gladly confirm it with a QSL card.",
    ),
    ("Weather", "WX", "About me", "The weather here: {myother1}"),
    (
        "Sign off",
        "Sign-off",
        "End",
        "{call} de {mycall}\n73 {firstname}, good luck and see you again soon.\n{date} {time} UTC\n{call} de {mycall} sk sk",
    ),
    (
        "73 and into the logbook",
        "Auto-log",
        "End",
        "73 {firstname}, thank you. {call} de {mycall} sk{log}{erase}",
    ),
    (
        "CQ with a repeat",
        "CQ again",
        "CQ",
        "CQ CQ de {mycall} {mycall} pse k{repeat:15}",
    ),
    ("A short test", "Dit", "Test", "e"),
    (
        "Ask about my signal",
        "Overdriven?",
        "Test",
        "{call} de {mycall}\nIs my signal clean? What IMD do you read? k",
    ),
    (
        "Test",
        "Test",
        "Test",
        "Test test test de {mycall} {mycall}\nThe quick brown fox jumps over the lazy dog 1234567890\nTest de {mycall}",
    ),
];

const CONTEST: [Line; 12] = [
    (
        "CQ in the contest",
        "CQ",
        "Run",
        "CQ TEST de {mycall} {mycall} TEST",
    ),
    (
        "Exchange",
        "Exchange",
        "Run",
        "{call} {exchange} {exchange} {call}",
    ),
    (
        "Thanks, logged, next one",
        "TU",
        "Run",
        "{call} TU{log}\nQRZ? de {mycall} TEST",
    ),
    ("My callsign", "My call", "Search", "{mycall} {mycall}"),
    (
        "My exchange",
        "My exch",
        "Search",
        "{call} TU {exchange} {exchange} de {mycall}",
    ),
    (
        "Thanks and logged",
        "TU log",
        "Search",
        "TU 73 de {mycall}{log}",
    ),
    ("Again, please", "AGN?", "Repeat", "{call} AGN AGN pse k"),
    ("Your number again", "NR?", "Repeat", "{call} NR? NR? k"),
    (
        "My exchange again",
        "Again",
        "Repeat",
        "{exchange} {exchange} {exchange} k",
    ),
    (
        "Your callsign?",
        "Call?",
        "Repeat",
        "Your call? Call? de {mycall} k",
    ),
    (
        "Worked before",
        "Dupe",
        "Run",
        "{call} QSO before, sri. QRZ? de {mycall} TEST",
    ),
    ("Forget this contact", "Wipe", "Run", "{newcontact}{erase}"),
];

const MORSE: [Line; 13] = [
    (
        "CQ",
        "CQ",
        "CQ",
        "CQ CQ CQ de {mycall} {mycall} {mycall} pse k",
    ),
    (
        "Answer",
        "Answer",
        "Contact",
        "{call} de {mycall} {mycall} k",
    ),
    (
        "Report",
        "Report",
        "Contact",
        "{call} de {mycall} = ur rst {rst} {rst} = name {myname} {myname} = qth {myplace} = loc {mygrid} = hw? {call} de {mycall} k",
    ),
    (
        "Station",
        "Station",
        "Contact",
        "{call} de {mycall} = pwr {mypower} = ant {myantenna} = hw? {call} de {mycall} k",
    ),
    (
        "73",
        "73",
        "End",
        "{call} de {mycall} = tnx fer qso {firstname} = 73 = {call} de {mycall} sk",
    ),
    (
        "Again",
        "Again",
        "Contact",
        "{call} de {mycall} = sri pse rpt k",
    ),
    ("QRZ", "QRZ", "CQ", "QRZ? de {mycall} k"),
    ("Contest", "Contest", "Contest", "{call} {exchange}"),
    ("Contest, logged", "TU", "Contest", "tu{log} {mycall} test"),
    (
        "CQ test",
        "CQ test",
        "Contest",
        "cq test {mycall} {mycall} test",
    ),
    (
        "Greeting",
        "Greeting",
        "Contact",
        "{call} de {mycall} = gd om {firstname} tnx fer call =",
    ),
    ("Over", "Over", "Contact", "= ok? {call} de {mycall} kn"),
    ("Test", "Test", "Test", "vvv vvv vvv de {mycall}"),
];

pub const GENERAL_NAME: &str = "General";
const TAKEN: &str = "My texts";

fn set(name: &str, lines: &[Line]) -> Set {
    let macros = lines.iter().map(|(title, button, group, text)| Macro {
        button: button.to_string(),
        ..Macro::new(title, group, text)
    });
    Set {
        name: name.into(),
        macros: macros.collect(),
    }
}

/// The sets that come with the app.
pub fn shipped() -> Sets {
    let mut general = set(GENERAL_NAME, &GENERAL);
    for one in &mut general.macros {
        // They are the beginning of something that is typed on.
        one.stays = one.button == "Greeting";
    }
    Sets {
        all: vec![general, set("Contest", &CONTEST), set("Morse code", &MORSE)],
        in_use: 0,
    }
}

/// The eight texts of version 0.55 as they were until somebody changed them: a name, a colon and the text.
const EARLIER: [&str; 8] = [
    "CQ: CQ CQ CQ de {mycall} {mycall} {mycall} pse k",
    "Answer: {call} de {mycall} {mycall} k",
    "Report: {call} de {mycall} = ur rst {rst} {rst} = name {myname} {myname} = qth {myplace} = loc {mygrid} = hw? {call} de {mycall} k",
    "Station: {call} de {mycall} = pwr {mypower} = ant {myantenna} = hw? {call} de {mycall} k",
    "73: {call} de {mycall} = tnx fer qso {name} = 73 = {call} de {mycall} sk",
    "Again: {call} de {mycall} = sri pse rpt k",
    "QRZ: QRZ? de {mycall} k",
    "Contest: {call} {exchange}",
];

fn earlier(text: &str, number: usize) -> Macro {
    let (name, text) = match text.split_once(':') {
        Some((name, text)) if !name.trim().is_empty() => (name.trim().to_string(), text.trim()),
        _ => (format!("Text {}", number + 1), text.trim()),
    };
    Macro {
        button: name.chars().take(BUTTON).collect(),
        ..Macro::new(&name, "", text)
    }
    .tidy()
}

/// The sets at the first start of this version. Whoever wrote ready texts before finds all eight in a set of their own, on
/// the same keys. An empty one keeps its number, so that the others keep theirs.
pub fn first(settings: &BTreeMap<String, String>) -> Sets {
    let mut sets = shipped();
    let name = |i: usize| format!("Ready text {}", i + 1);
    if (0..EARLIER.len()).all(|i| !settings.contains_key(&name(i))) {
        return sets;
    }
    let texts = EARLIER.iter().enumerate().map(|(i, usual)| {
        let text = settings.get(&name(i)).map_or(*usual, String::as_str);
        earlier(text, i)
    });
    sets.in_use = sets.add(Set {
        name: TAKEN.into(),
        macros: texts.collect(),
    });
    sets
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::macros::fields::{Token, find, tokens};

    #[test]
    fn everything_that_is_shipped_makes_sense() {
        let mut sets = shipped();
        sets.all.push(Set {
            name: "Earlier".into(),
            macros: (0..8).map(|i| earlier(EARLIER[i], i)).collect(),
        });
        for set in &sets.all {
            let mut buttons: Vec<&str> = set.macros.iter().map(Macro::label).collect();
            let count = buttons.len();
            buttons.sort_unstable();
            buttons.dedup();
            assert_eq!(buttons.len(), count, "{}", set.name);
            for one in &set.macros {
                assert_eq!(one.clone().tidy(), *one, "too long");
                for token in tokens(&one.text).unwrap() {
                    if let Token::Field(name, _) = token {
                        assert!(find(&name).is_some(), "{name} in {}", one.title);
                    }
                }
            }
        }
    }

    #[test]
    fn earlier_texts_are_taken_over() {
        assert_eq!(first(&BTreeMap::new()), shipped());
        let settings = [
            ("Ready text 2", "Short: E{mycall}"),
            ("Ready text 3", ""),
            ("Ready text 4", "only words"),
        ];
        let settings = settings.map(|(n, t)| (n.to_string(), t.to_string()));
        let sets = first(&settings.into());
        assert_eq!(sets.all.len(), shipped().all.len() + 1);
        let mine = &sets.used().macros;
        assert_eq!(sets.used().name, TAKEN);
        assert_eq!(mine.len(), 8);
        assert_eq!((mine[0].label(), mine[7].label()), ("CQ", "Contest"));
        let texts = [&mine[1], &mine[2], &mine[3]].map(|m| (m.label(), m.text.as_str()));
        let wanted = [
            ("Short", "E{mycall}"),
            ("Text 3", ""),
            ("Text 4", "only words"),
        ];
        assert_eq!(texts, wanted);
    }
}
