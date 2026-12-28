// SPDX-License-Identifier: MPL-2.0

//! How a combination of keys is written, and which ones cannot be used.
//!
//! In the settings it is written like `secondary-shift-a`: secondary is Ctrl, on a Mac Cmd, so that the same file fits both.

use gpui::Keystroke;

/// What the keys do that nobody can change.
pub const STAY: [(&str, &str); 10] = [
    ("Tab", "Next button or field"),
    ("Space or Enter", "Press the button"),
    ("Digits in MHz, then Enter", "Type a frequency"),
    (crate::search::KEYS, "Search"),
    ("F11", "Full screen"),
    ("Escape", "Close what is open"),
    ("Alt + arrow up or down", "Next or previous spot"),
    (
        "Alt + Shift + arrow up or down",
        "Next or previous new spot",
    ),
    (
        "Shift and the wheel",
        "Twice as far, and through the time in the waterfall",
    ),
    (
        if cfg!(target_os = "macos") {
            "Cmd and the wheel"
        } else {
            "Ctrl and the wheel"
        },
        "Five times as far",
    ),
];

const ORDER: [&str; 5] = ["secondary", "ctrl", "alt", "shift", "win"];

fn join(on: [bool; 5], key: &str) -> String {
    let mut text = String::new();
    for (name, on) in ORDER.into_iter().zip(on) {
        if on {
            text += name;
            text.push('-');
        }
    }
    text + &key.to_lowercase()
}

/// A key as it was pressed.
pub fn written(key: &Keystroke, mac: bool) -> String {
    let m = &key.modifiers;
    let on = match mac {
        true => [m.platform, m.control, m.alt, m.shift, false],
        false => [m.control, false, m.alt, m.shift, m.platform],
    };
    join(on, &key.key)
}

/// Splits it into its parts. The key itself can be a minus.
fn parts(text: &str) -> (Vec<&str>, &str) {
    let (before, key) = match text.strip_suffix('-') {
        Some(before) => (before.strip_suffix('-').unwrap_or(before), "-"),
        None => text.rsplit_once('-').unwrap_or(("", text)),
    };
    (before.split('-').filter(|p| !p.is_empty()).collect(), key)
}

/// Reads a combination as a person or a program writes it, such as `Ctrl+Shift+A`.
pub fn parse(text: &str) -> Result<String, String> {
    let mac = cfg!(target_os = "macos");
    let wrong = || format!("\"{}\" is no key", text.trim());
    let lower = text.trim().to_lowercase();
    // A plus between the names, but not the key itself.
    let unified = match lower.strip_suffix('+') {
        Some(before) => before.replace('+', "-") + "+",
        None => lower.replace(['+', ' '], "-"),
    };
    let (modifiers, key) = parts(&unified);
    let mut on = [false; 5];
    for part in modifiers {
        let place = match part {
            "secondary" => 0,
            "cmd" | "command" => 0,
            "ctrl" | "control" if !mac => 0,
            "ctrl" | "control" => 1,
            "alt" | "option" => 2,
            "shift" => 3,
            "win" | "super" => 4,
            _ => return Err(wrong()),
        };
        on[place] = true;
    }
    let known = key.chars().count() == 1 || NAMES.iter().any(|n| n.0 == key) || is_function(key);
    if !known || key.chars().any(char::is_whitespace) {
        return Err(wrong());
    }
    Ok(join(on, key))
}

fn is_function(key: &str) -> bool {
    let number = key.strip_prefix('f').and_then(|n| n.parse::<u8>().ok());
    number.is_some_and(|n| (1..=35).contains(&n))
}

/// Keys with a name, and how they are shown.
const NAMES: [(&str, &str); 17] = [
    ("up", "Arrow up"),
    ("down", "Arrow down"),
    ("left", "Arrow left"),
    ("right", "Arrow right"),
    ("space", "Space"),
    ("tab", "Tab"),
    ("enter", "Enter"),
    ("escape", "Escape"),
    ("backspace", "Backspace"),
    ("delete", "Delete"),
    ("insert", "Insert"),
    ("home", "Home"),
    ("end", "End"),
    ("pageup", "Page up"),
    ("pagedown", "Page down"),
    ("back", "Back key"),
    ("forward", "Forward key"),
];

/// A combination for the screen, such as `Ctrl Shift A`.
pub fn shown(key: &str) -> String {
    let (modifiers, key) = parts(key);
    let mac = cfg!(target_os = "macos");
    let modifiers = modifiers.into_iter().map(|m| match m {
        "secondary" if mac => "Cmd",
        "secondary" | "ctrl" => "Ctrl",
        "alt" if mac => "Option",
        "alt" => "Alt",
        "shift" => "Shift",
        _ => "Win",
    });
    let name = NAMES.iter().find(|n| n.0 == key).map(|n| n.1.to_string());
    let name = name.unwrap_or_else(|| key.to_uppercase());
    let mut all: Vec<String> = modifiers.map(String::from).collect();
    all.push(name);
    all.join(" ")
}

/// Whether it is a key alone, or only with Shift, as somebody who types would press it.
pub fn plain(key: &str) -> bool {
    parts(key).0.iter().all(|m| *m == "shift")
}

/// Why a combination cannot be used. `held` if letting it go has to be noticed.
pub fn refusal(key: &str, held: bool) -> Option<&'static str> {
    let mac = cfg!(target_os = "macos");
    let (modifiers, name) = parts(key);
    let is = |all: &[&str]| modifiers == all;
    if plain(key) {
        let digit = name.len() == 1 && name.as_bytes()[0].is_ascii_digit();
        match name {
            _ if digit && modifiers.is_empty() => {
                return Some("The digits are for typing a frequency");
            }
            "." | "," => return Some("The digits are for typing a frequency"),
            "backspace" => return Some("This key takes back what was typed"),
            "tab" => return Some("Tab goes to the next button or field"),
            "enter" => return Some("Enter presses the button"),
            "escape" => return Some("Escape closes what is open and ends sending"),
            _ => {}
        }
    }
    if name == "f11" {
        return Some("F11 fills the screen");
    }
    if (is(&["alt"]) || is(&["alt", "shift"])) && ["up", "down"].contains(&name) {
        return Some("This goes to the next spot");
    }
    if is(&["secondary"]) {
        match name {
            "k" => return Some("This opens the search"),
            "enter" => return Some("This sends what was typed"),
            "c" | "v" | "x" | "a" | "z" => return Some("This is for copying and pasting text"),
            _ => {}
        }
    }
    if mac {
        if crate::menus::has_key(key) {
            return Some("The menu at the top uses this");
        }
        let system = matches!(
            (modifiers.as_slice(), name),
            (["secondary"], "tab" | "space" | "m" | "h" | "q" | "w" | "`")
                | (["secondary", "alt"], "escape" | "h" | "d")
                | (["ctrl"], "up" | "down" | "left" | "right" | "space")
                | (["secondary", "ctrl"], "q" | "f" | "space")
                | (["secondary", "shift"], "3" | "4" | "5" | "q")
        );
        if system {
            return Some("The system uses this itself");
        }
        if held && modifiers.contains(&"secondary") {
            return Some("A Mac does not tell when a key is let go while Cmd is down");
        }
    } else {
        let system = modifiers.contains(&"win")
            || matches!(
                (modifiers.as_slice(), name),
                (["alt"], "tab" | "f4" | "space" | "escape")
                    | (["alt", "shift"], "tab")
                    | (["secondary"], "escape")
                    | (["secondary", "shift"], "escape")
                    | (["secondary", "alt"], "delete" | "tab")
            );
        if system {
            return Some("The system uses this itself");
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::Modifiers;

    #[test]
    fn combinations_are_read_and_shown() {
        for (text, key) in [
            ("Alt+Shift+A", "alt-shift-a"),
            ("shift-alt-a", "alt-shift-a"),
            ("Cmd+-", "secondary--"),
            ("secondary--", "secondary--"),
            ("+", "+"),
            ("alt++", "alt-+"),
            ("-", "-"),
            ("F12", "f12"),
            ("Page up", ""),
            ("pageup", "pageup"),
            ("hyper-a", ""),
            ("", ""),
            ("f99", ""),
        ] {
            let read = parse(text);
            assert_eq!(read.clone().unwrap_or_default(), key, "{text}");
            if let Ok(read) = read {
                assert_eq!(parse(&read).as_deref(), Ok(key));
            }
        }
        assert_eq!(shown("alt-shift-pageup"), {
            let alt = if cfg!(target_os = "macos") {
                "Option"
            } else {
                "Alt"
            };
            format!("{alt} Shift Page up")
        });
    }

    #[test]
    fn a_pressed_key_is_written_the_same_way() {
        let key = Keystroke {
            modifiers: Modifiers {
                control: true,
                shift: true,
                ..Default::default()
            },
            key: "A".into(),
            key_char: None,
        };
        assert_eq!(written(&key, false), "secondary-shift-a");
        assert_eq!(written(&key, true), "ctrl-shift-a");
    }

    #[test]
    fn some_keys_are_not_free() {
        for key in [
            "5",
            ",",
            "tab",
            "escape",
            "secondary-k",
            "secondary-v",
            "f11",
            "alt-f11",
        ] {
            assert!(refusal(key, false).is_some(), "{key}");
        }
        for key in [
            "alt-5",
            "space",
            "secondary-j",
            "f1",
            "shift-up",
            "+",
            "alt-1",
        ] {
            assert_eq!(refusal(key, false), None, "{key}");
        }
        #[cfg(not(target_os = "macos"))]
        assert!(refusal("win-a", false).is_some() && refusal("alt-f4", false).is_some());
    }
}
