// SPDX-License-Identifier: MPL-2.0

//! For writing the file of a radio: the files that come with the program, what is wrong with a text and in which line,
//! and what an answer of the radio means.

use std::path::Path;
use std::sync::Arc;

use crate::definition::{Definition, Kind, Protocol, built_in};
use crate::pattern::{Content, same_code};

/// What is wrong with the text of a file.
#[derive(Clone, PartialEq, Debug)]
pub struct Problem {
    /// Counted from 1. `None` if it is in the file this one is based on.
    pub line: Option<usize>,
    pub text: String,
}

/// The text of a file that comes with the program.
pub fn text_of(id: &str) -> Option<String> {
    built_in().remove(id)
}

/// A file name that is one on every system.
pub fn is_name(id: &str) -> bool {
    let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    (1..=60).contains(&id.len()) && id.chars().all(plain) && !id.starts_with('-')
}

/// Reads a text as the file `id`. It may be based on the files of the program and on those in the folder.
pub fn check(id: &str, text: &str, folder: Option<&Path>) -> Result<Arc<Definition>, Problem> {
    if let Err(e) = text.parse::<toml::Table>() {
        let before = e.span().and_then(|s| text.get(..s.start));
        return Err(Problem {
            line: before.map(|t| t.matches('\n').count() + 1),
            text: e.message().trim().to_string(),
        });
    }
    let mut files = built_in();
    let own = folder.and_then(|f| std::fs::read_dir(f).ok());
    for path in own.into_iter().flatten().flatten().map(|e| e.path()) {
        if path.extension().is_some_and(|e| e == "toml")
            && let Some(name) = path.file_stem().and_then(|s| s.to_str())
            && let Ok(text) = std::fs::read_to_string(&path)
        {
            files.insert(name.into(), text);
        }
    }
    files.insert(id.into(), text.into());
    Definition::read(id, &files).map(Arc::new).map_err(|e| {
        let e = e.strip_prefix(&format!("{id}: ")).unwrap_or(&e);
        let e = e.strip_prefix(&format!("{id}, ")).unwrap_or(e);
        Problem {
            line: line_of(text, e),
            text: e.into(),
        }
    })
}

/// The line a message is about, such as `power: "set" is not understood`.
fn line_of(text: &str, message: &str) -> Option<usize> {
    let place = message.split_once(": ").map(|(place, _)| place);
    let place = place.filter(|p| !p.contains('"'));
    let words: Vec<&str> = message.split('"').skip(1).step_by(2).collect();
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let key = |line: &str| {
        let key = line.split('=').next().unwrap_or_default().trim();
        key.trim_matches('"').to_string()
    };
    let is_part = |line: &str, name: &str| {
        line == format!("[item.{name}]")
            || line == format!("[{name}]")
            || (key(line) == name || key(line).starts_with(&format!("item.{name}")))
                && line.contains('=')
    };
    let start = match place {
        Some(name) => lines.iter().position(|l| is_part(l, name))?,
        None => 0,
    };
    let ends = |l: &&str| l.starts_with('[') && l.ends_with(']');
    let end = lines[start..].iter().skip(1).position(|l| ends(&l));
    let end = match place {
        Some(_) => end.map_or(lines.len(), |e| start + 1 + e),
        None => lines.len(),
    };
    let part = || lines[start..end].iter().enumerate();
    let found = words
        .iter()
        .find_map(|w| part().find(|(_, l)| key(l) == *w));
    let found = found.or_else(|| {
        // The long word is the whole command, the short one what is wrong in it.
        let mut words = words.clone();
        words.sort_by_key(|w| std::cmp::Reverse(w.len()));
        words
            .iter()
            .find_map(|w| part().find(|(_, l)| l.contains(w)))
    });
    match (found, place) {
        (Some((i, _)), _) => Some(start + i + 1),
        (None, Some(_)) => Some(start + 1),
        (None, None) => None,
    }
}

/// The names of what can be asked, in the order of the radio.
pub fn questions(radio: &Definition) -> Vec<(String, String)> {
    let all = radio.items.iter().filter(|i| i.is_readable());
    all.map(|i| (i.control.name.clone(), i.control.label.clone()))
        .collect()
}

/// The question of an item, written as [`crate::Rig::raw`] takes it.
pub fn question(radio: &Definition, item: &str) -> Option<String> {
    let item = radio.item(item)?;
    let hex = |bytes: &Vec<u8>| -> String {
        let all: Vec<String> = bytes.iter().map(|b| format!("{b:02X}")).collect();
        all.join(" ")
    };
    let all: Vec<String> = match radio.protocol {
        Protocol::Nothing => return None,
        Protocol::Text => item
            .ask
            .iter()
            .map(|a| {
                String::from_utf8_lossy(a)
                    .replace('\r', "\\r")
                    .replace('\n', "\\n")
            })
            .collect(),
        _ => item.ask.iter().map(hex).collect(),
    };
    let all = all.join(match radio.protocol {
        Protocol::Text => "",
        Protocol::Civ => " FD ",
        _ => " ",
    });
    Some(all).filter(|a| !a.is_empty())
}

/// What an answer to that question means, in the words of the app.
pub fn understood(radio: &Definition, item: &str, answer: &str) -> Option<String> {
    let item = radio.item(item)?;
    let heard: Vec<Vec<u8>> = answer
        .lines()
        .filter_map(|line| match radio.protocol {
            Protocol::Text => {
                let mut bytes = line.as_bytes().to_vec();
                if bytes.last() != Some(&radio.end) {
                    bytes.push(radio.end);
                }
                Some(bytes)
            }
            _ => {
                let all = line.split_whitespace();
                all.map(|b| u8::from_str_radix(b, 16).ok()).collect()
            }
        })
        .collect();
    let mut all: Option<Content> = None;
    for pattern in &item.answer {
        let found = heard.iter().find_map(|h| pattern.find(h))?;
        match &mut all {
            None => all = Some(found),
            Some(all) => all.code.extend(found.code),
        }
    }
    let found = all?;
    if item.control.name == "mode" {
        let mut modes = radio.modes.iter();
        return modes
            .find(|m| same_code(&m.1, &found.code))
            .map(|m| m.0.clone());
    }
    let value = item.value(&found)?;
    let number = |unit: &str| format!("{} {unit}", (value * 100.0).round() / 100.0);
    Some(match &item.control.kind {
        Kind::Frequency => format!("{} MHz", value / 1e6),
        Kind::Level { unit, .. } | Kind::Meter { unit, .. } => number(unit).trim().into(),
        Kind::Choice(all) => all.get(value as usize)?.clone(),
        Kind::Switch | Kind::Action => if value != 0.0 { "On" } else { "Off" }.into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn problem(text: &str) -> Problem {
        check("mine", text, None).unwrap_err()
    }

    #[test]
    fn every_file_of_the_program_is_right() {
        for radio in crate::definitions() {
            let text = text_of(&radio.id).unwrap();
            assert_eq!(check(&radio.id, &text, None).unwrap(), *radio);
        }
    }

    #[test]
    fn mistakes_have_a_line() {
        let start = "base = \"icom-modern\"\nname = \"Mine\"\naddress = 0x94\n";
        assert!(check("mine", start, None).is_ok());
        for (more, line, word) in [
            ("colour = 3\n", 4, "colour"),
            ("name 3\n", 4, ""),
            ("[item.power]\nset = \"14 {q:2}\"\n", 5, "q:2"),
            ("\n[item.power]\nset = 5\n", 6, "set"),
            ("[item.power]\nlabel = \"Watts\"\nsteps = 2\n", 6, "steps"),
            ("[item.fan]\nlabel = \"Fan\"\n", 4, "kind"),
            (
                "[item]\nfan = { label = \"Fan\", kind = \"tap\" }\n",
                5,
                "kind",
            ),
        ] {
            let found = problem(&format!("{start}{more}"));
            assert_eq!(found.line, Some(line), "{more}: {found:?}");
            assert!(found.text.contains(word), "{found:?}");
        }
        assert_eq!(
            problem("base = \"nothing-like-it\"\nname = \"X\"").line,
            Some(1)
        );
        assert!(problem("maker = \"X\"").line.is_none());
    }

    #[test]
    fn a_question_and_its_answer() {
        let icom = crate::definition("icom-ic-7300").or_else(|| crate::definition("icom-modern"));
        let icom = icom.unwrap();
        let ask = question(&icom, "a").unwrap();
        assert!(["03", "25 00"].contains(&ask.as_str()), "{ask}");
        let answer = format!("{ask} 00 00 20 14 00");
        assert_eq!(understood(&icom, "a", &answer).as_deref(), Some("14.2 MHz"));
        assert_eq!(understood(&icom, "a", "Not accepted"), None);

        let kenwood = crate::definitions()
            .iter()
            .find(|d| d.id.starts_with("kenwood-ts-590"));
        let kenwood = kenwood.unwrap();
        assert_eq!(question(kenwood, "a").as_deref(), Some("FA;"));
        let heard = understood(kenwood, "a", "FA00007100000;");
        assert_eq!(heard.as_deref(), Some("7.1 MHz"));
        assert!(questions(kenwood).iter().any(|q| q.0 == "a"));
    }

    #[test]
    fn names_of_files() {
        for name in ["icom-ic-7300", "x"] {
            assert!(is_name(name), "{name}");
        }
        for name in ["", "../x", "A", "a b", "-x", "a.toml", "a/b"] {
            assert!(!is_name(name), "{name}");
        }
    }
}
