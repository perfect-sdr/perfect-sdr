// SPDX-License-Identifier: MPL-2.0

//! Macros from files: sets that this app has saved, and those of Ham Radio Deluxe.
//!
//! Its form is described nowhere. The names of what a macro has there are those of its window, such as Title, Toolbar
//! title, Group, Definition and Send immediately, so everything in an XML file that has such names is taken for a macro,
//! however it is nested. If nothing has, the file is refused.

use roxmltree::{Document, Node, ParsingOptions};

use super::fields::tokens;
use super::set::{Macro, Set, Sets};

/// Larger ones have no macros in them.
pub const LARGEST: u64 = 5_000_000;

/// The text of a file. Programs for Windows also write two bytes for a letter.
pub fn decoded(bytes: &[u8]) -> String {
    let wide = |bytes: &[u8], of: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = bytes.chunks_exact(2).map(|b| of([b[0], b[1]])).collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xff, 0xfe, rest @ ..] => wide(rest, u16::from_le_bytes),
        [0xfe, 0xff, rest @ ..] => wide(rest, u16::from_be_bytes),
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest).into(),
        [b'<', 0, ..] => wide(bytes, u16::from_le_bytes),
        bytes => match std::str::from_utf8(bytes) {
            Ok(text) => text.into(),
            // The letters of western Windows are nearly those of Latin 1.
            Err(_) => bytes.iter().map(|b| char::from(*b)).collect(),
        },
    }
}

/// The name of something without what makes it look different.
fn bare(name: &str) -> String {
    let letters = name.chars().filter(|c| c.is_ascii_alphanumeric());
    letters.map(|c| c.to_ascii_lowercase()).collect()
}

/// The names and texts that stand directly at a node: its attributes, and what is in elements without others in them.
fn parts(node: Node) -> Vec<(String, String)> {
    let own = node
        .attributes()
        .map(|a| (bare(a.name()), a.value().to_string()));
    let inside = node.children().filter(|c| c.is_element());
    let inside = inside.filter(|c| !c.children().any(|n| n.is_element()));
    let inside = inside.flat_map(|c| {
        let text: String = c
            .descendants()
            .filter_map(|n| n.is_text().then(|| n.text()).flatten())
            .collect();
        let name = bare(c.tag_name().name());
        // A pair such as <Value Name="Title">CQ</Value>, or name="Title" value="CQ".
        let named = c.attribute("Name").or(c.attribute("name")).map(bare);
        let value = c.attribute("Value").or(c.attribute("value"));
        let named = named.map(|n| (n, value.unwrap_or(&text).to_string()));
        [Some((name, text.clone())), named]
    });
    own.chain(inside.flatten()).collect()
}

fn is_yes(text: &str) -> bool {
    ["1", "true", "yes", "on", "-1"].contains(&text.trim().to_lowercase().as_str())
}

/// The names of our families for what another program calls a mode.
fn family(name: &str) -> Option<&'static str> {
    let wanted = bare(name);
    let wanted = match wanted.as_str() {
        "qpsk" | "bpsk" => "psk",
        "domino" => "dominoex",
        "fsk" => "rtty",
        other => other,
    };
    super::families().into_iter().find(|f| bare(f) == wanted)
}

fn read_macro(node: Node) -> Option<Macro> {
    let parts = parts(node);
    let find = |names: &[&str]| {
        let found = names
            .iter()
            .find_map(|n| parts.iter().find(|p| p.0 == *n && !p.1.trim().is_empty()));
        found.map(|p| p.1.clone())
    };
    let text = find(&["definition", "macrodefinition", "text", "macrotext"])?;
    let title = find(&["title", "macrotitle", "name"])?;
    let button = find(&[
        "toolbartitle",
        "toolbar",
        "buttontitle",
        "shorttitle",
        "button",
    ]);
    let on = |names: &[&str]| find(names).map(|t| is_yes(&t));
    let modes = find(&["modes", "mode"]).unwrap_or_default();
    let modes = modes.split([',', ';', '|', ' ']).filter_map(family);
    let mut one = Macro {
        button: button.unwrap_or_default(),
        modes: modes.map(String::from).collect(),
        is_off: on(&["enable", "enabled"]) == Some(false),
        waits: on(&["sendimmediately", "immediate", "sendimmediate"]) == Some(false),
        stays: on(&["autostop"]) == Some(false),
        new_line: on(&["startonnewline", "newline", "startnewline"]) == Some(true),
        clears: on(&["erasetxwindow", "erasetx", "erase"]) == Some(true),
        ..Macro::new(
            &title,
            &find(&["group", "groupname"]).unwrap_or_default(),
            text.trim(),
        )
    };
    one.modes.dedup();
    // With its own way to end nothing more is needed.
    if tokens(&one.text).is_ok_and(|t| format!("{t:?}").contains("\"stop\"")) {
        one.stays = false;
    }
    Some(one.tidy())
}

fn from_xml(text: &str, name: &str) -> Result<Set, String> {
    let options = ParsingOptions {
        allow_dtd: false,
        nodes_limit: 200_000,
        ..Default::default()
    };
    let document = Document::parse_with_options(text, options)
        .map_err(|e| format!("This XML file is damaged: {e}"))?;
    let elements = document.descendants().filter(|n| n.is_element());
    let macros: Vec<Macro> = elements
        .filter_map(read_macro)
        .take(super::set::MOST)
        .collect();
    if macros.is_empty() {
        return Err(
            "There are no macros in this file: nothing in it has a title and a definition".into(),
        );
    }
    let root = parts(document.root_element());
    let title = root.into_iter().find(|p| {
        ["title", "settitle", "name", "setname"].contains(&p.0.as_str()) && !p.1.trim().is_empty()
    });
    Ok(Set {
        name: title.map_or(name.into(), |t| t.1),
        macros,
    })
}

/// The sets in a file. `name` is for one that has none of its own.
pub fn read(bytes: &[u8], name: &str) -> Result<Vec<Set>, String> {
    let text = decoded(bytes);
    let text = text.trim_start_matches('\u{feff}').trim_start();
    if text.starts_with('<') {
        // It is decoded already, so what it says about its letters is not true any more.
        let text = match text.strip_prefix("<?xml") {
            Some(rest) => rest.split_once("?>").map_or(rest, |r| r.1),
            None => text,
        };
        return from_xml(text, name).map(|s| vec![s]);
    }
    match Sets::read(text) {
        Ok(sets) => Ok(sets.all),
        Err(e) if text.contains("[[set]]") => Err(e),
        Err(_) => Err(
            "There are no macros in this file. It has to be one that this app has saved, or an XML file of Ham Radio Deluxe"
                .into(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Made up from the names in the windows of the other program, because its form is described nowhere.
    const NESTED: &str = r#"<?xml version="1.0" encoding="utf-16"?>
<MacroSet Title="Shortwave">
  <Macros>
    <Macro>
      <Enable>1</Enable><Group>CQ</Group><Title>CQ twice</Title>
      <ToolbarTitle>CQ x2</ToolbarTitle><Mode>PSK, RTTY</Mode>
      <Definition>CQ CQ de &lt;my:callsign&gt; &lt;stop&gt;</Definition>
      <SendImmediately>0</SendImmediately><StartOnNewLine>1</StartOnNewLine>
    </Macro>
    <Macro><Title>Empty</Title><Definition/></Macro>
  </Macros>
</MacroSet>"#;

    #[test]
    fn xml_files_are_read_however_they_are_written() {
        let one = &read(NESTED.as_bytes(), "file").unwrap()[0];
        assert_eq!((one.name.as_str(), one.macros.len()), ("Shortwave", 1));
        let first = &one.macros[0];
        assert_eq!(first.label(), "CQ x2");
        assert_eq!(first.text, "CQ CQ de <my:callsign> <stop>");
        assert_eq!(first.modes, ["PSK", "RTTY"]);
        assert!(first.waits && first.new_line && !first.is_off && !first.stays);

        let units = NESTED.encode_utf16().flat_map(u16::to_le_bytes);
        let wide: Vec<u8> = [0xff, 0xfe].into_iter().chain(units).collect();
        assert_eq!(&read(&wide, "file").unwrap()[0], one);

        let flat = r#"<x><m Title="A" Definition="a b" Enabled="0" AutoStop="0"/></x>"#;
        let flat = &read(flat.as_bytes(), "file").unwrap()[0];
        assert_eq!(flat.name, "file");
        assert!(flat.macros[0].is_off && flat.macros[0].stays);

        let pairs = r#"<x><m><v Name="Title">B</v><v Name="Definition">b</v></m></x>"#;
        assert_eq!(read(pairs.as_bytes(), "").unwrap()[0].macros[0].title, "B");
    }

    #[test]
    fn a_file_without_macros_is_refused() {
        for (file, says) in [
            ("<a><b>c</b></a>", "no macros"),
            ("<a>", "damaged"),
            ("hello", "no macros"),
            ("", "no macros"),
            ("[[set]]\n", "no set"),
        ] {
            let error = read(file.as_bytes(), "x").unwrap_err();
            assert!(error.contains(says), "{file}: {error}");
        }
        assert!(read(&[0xff, 0xfe, 1], "x").is_err());
    }

    #[test]
    fn own_files_are_read() {
        let sets = super::super::shipped::shipped();
        assert_eq!(read(sets.write().as_bytes(), "x").unwrap(), sets.all);
    }
}
