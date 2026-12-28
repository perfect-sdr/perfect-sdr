// SPDX-License-Identifier: MPL-2.0

//! The steps of a macro as a text that people type, one in each line.
//!
//! | Line                            | What it does                                           |
//! |---------------------------------|--------------------------------------------------------|
//! | `FA00014200000;`, `06-01`       | sends a command as the manual of the radio has it      |
//! | `raw anything`                  | the same, whatever it looks like                       |
//! | `# text`                        | nothing, it is a remark                                |
//! | `@ 250`, `pause 2 s`            | waits, in ms unless it says something else             |
//! | `mode USB-D`                    | one of the modes of the radio                          |
//! | `frequency 14.200 MHz`          | tunes the radio                                        |
//! | `frequency +5 kHz`              | tunes it from where it is                              |
//! | `power 50`, `agc Fast`          | sets something of the radio, by its name or its label  |
//! | `nb toggle`                     | the other way round                                    |
//! | `press swap`                    | does something that the radio does once                |
//! | `menu 048 005`                  | an entry of the menu of the radio                      |
//! | `morse CQ CQ`                   | sends this with the keyer of the radio                 |
//! | `transmit on`, `transmit off`   | holds the key and lets it go                           |
//! | `macro Low power`               | runs another macro                                     |
//! | `try nb_level 5`                | goes on even if the radio refuses this                 |

use std::sync::OnceLock;
use std::time::Duration;

use perfect_sdr_rig as rig;

/// The longest pause. Nobody means more, and the macro would seem to hang.
const LONGEST: Duration = Duration::from_secs(3600);

#[derive(Clone, PartialEq, Debug)]
pub enum Step {
    Command(String),
    /// A control of the radio by its name or label, and what it becomes. Nothing for what is only pressed.
    Set(String, String),
    Mode(String),
    /// In Hz.
    Frequency(f64),
    /// From where the radio is, in Hz.
    Shift(f64),
    Pause(Duration),
    Menu(String, String),
    Morse(String),
    Transmit(bool),
    Macro(String),
}

/// A line that does something.
#[derive(Clone, PartialEq, Debug)]
pub struct Line {
    /// Counted from 1, with the remarks.
    pub number: usize,
    pub text: String,
    pub step: Step,
    /// The macro goes on even if the radio refuses it.
    pub lenient: bool,
}

/// The names and labels of everything any radio has, so that a line is understood while none is connected.
fn names() -> &'static [(String, String)] {
    static NAMES: OnceLock<Vec<(String, String)>> = OnceLock::new();
    NAMES.get_or_init(|| {
        let controls = rig::definitions().iter().flat_map(|d| d.controls());
        let mut all: Vec<_> = controls.map(|c| (c.name, c.label)).collect();
        all.sort();
        all.dedup();
        all
    })
}

/// The rest of the text if it begins with this word or these words, no matter how they are capitalised.
fn after<'a>(text: &'a str, start: &str) -> Option<&'a str> {
    let head = text.get(..start.len())?;
    let rest = &text[start.len()..];
    let ends = rest.is_empty() || rest.starts_with([' ', '\t', '=', ':']);
    (head.eq_ignore_ascii_case(start) && ends)
        .then(|| rest.trim_start_matches([' ', '\t', '=', ':']).trim_end())
}

/// The control a line begins with, and what follows.
fn control<'a>(text: &'a str, more: &[(String, String)]) -> Option<(String, &'a str)> {
    let known = more.iter().chain(names());
    let known = known.flat_map(|(name, label)| {
        // One letter is more likely a command.
        [(name, name), (name, label)]
            .into_iter()
            .filter(|(_, written)| written.len() > 1)
    });
    let found = known.filter_map(|(name, written)| {
        let rest = after(text, written).or_else(|| after(text, &written.replace('_', " ")))?;
        Some((written.len(), name, rest))
    });
    // `nb level` is not the blanker, set to "level".
    let (_, name, rest) = found.max_by_key(|f| f.0)?;
    Some((name.clone(), rest))
}

/// A frequency as people write it: `14.200 MHz`, `14200 kHz`, `14.200.000` or `14200000`.
pub fn frequency(text: &str) -> Result<f64, String> {
    let wrong = || format!("\"{text}\" is no frequency");
    let (number, factor) = number_and_unit(text).ok_or_else(wrong)?;
    let hz = match factor {
        Some(factor) => number * factor,
        None if text.matches('.').count() > 1 => number,
        None if number < 1000.0 => number * 1e6,
        None if number >= 100_000.0 => number,
        None => return Err(format!("Write MHz, kHz or Hz behind {text}")),
    };
    match (1e3..=1e12).contains(&hz) {
        true => Ok(hz.round()),
        false => Err(wrong()),
    }
}

/// The number, and what its unit is worth in Hz if there is one.
fn number_and_unit(text: &str) -> Option<(f64, Option<f64>)> {
    let text = text.trim();
    let end = text.find(|c: char| c.is_alphabetic()).unwrap_or(text.len());
    let (number, unit) = text.split_at(end);
    let factor = match unit.trim().to_lowercase().as_str() {
        "" => None,
        "hz" => Some(1.0),
        "khz" | "k" => Some(1e3),
        "mhz" | "m" => Some(1e6),
        "ghz" => Some(1e9),
        _ => return None,
    };
    let number = number.trim().replace(',', ".");
    let points = number.matches('.').count();
    // With two points as on the display of a radio: 14.200.000 is in Hz, whatever is written behind it.
    let (number, factor) = match points {
        0 | 1 => (number, factor),
        2 => (number.replace('.', ""), Some(1.0)),
        _ => return None,
    };
    let number: f64 = number.replace(' ', "").parse().ok()?;
    number.is_finite().then_some((number, factor))
}

fn pause(text: &str) -> Result<Step, String> {
    let wrong = || format!("\"{text}\" is no time. Write for example @ 250, in ms");
    let end = text.find(|c: char| c.is_alphabetic());
    let (number, unit) = text.split_at(end.unwrap_or(text.len()));
    let number: f64 = number
        .trim()
        .replace(',', ".")
        .parse()
        .map_err(|_| wrong())?;
    let factor = match unit.trim().to_lowercase().as_str() {
        "" | "ms" => 0.001,
        "s" | "sec" | "seconds" => 1.0,
        "min" | "minutes" => 60.0,
        _ => return Err(wrong()),
    };
    let time = Duration::try_from_secs_f64(number * factor).map_err(|_| wrong())?;
    match time > LONGEST {
        true => Err("A pause can last an hour at most".into()),
        false => Ok(Step::Pause(time)),
    }
}

/// Whether this can be meant as a command for a radio and not as a word that is spelled wrong.
fn is_command(text: &str) -> bool {
    let first = text.split_whitespace().next().unwrap_or("");
    let is_word = first.len() > 3
        && first.chars().all(|c| c.is_ascii_alphabetic())
        && first.chars().any(|c| c.is_ascii_lowercase());
    !is_word || first.len() % 2 == 0 && first.chars().all(|c| c.is_ascii_hexdigit())
}

/// What one line means. Nothing for a remark. `more` are the names and labels of the connected radio.
pub fn read_line(text: &str, more: &[(String, String)]) -> Result<Option<(Step, bool)>, String> {
    let text = text.trim();
    if text.is_empty() || text.starts_with('#') {
        return Ok(None);
    }
    if let Some(rest) = after(text, "try") {
        let inner = read_line(rest, more)?;
        let (step, _) = inner.ok_or("After try comes what is to be tried")?;
        return Ok(Some((step, true)));
    }
    let text = after(text, "set").unwrap_or(text);
    let step = if let Some(time) = text.strip_prefix('@') {
        pause(time)?
    } else if text.ends_with(';') {
        Step::Command(text.into())
    } else if let Some(command) = after(text, "raw") {
        match command {
            "" => return Err("After raw comes a command from the manual of your radio".into()),
            command => Step::Command(command.into()),
        }
    } else if let Some(rest) = after(text, "press") {
        match control(rest, more) {
            Some((name, "")) => Step::Set(name, String::new()),
            _ => return Err(format!("There is no \"{rest}\" to press")),
        }
    } else if let Some((name, value)) = control(text, more) {
        let value = after(value, "to").unwrap_or(value);
        Step::Set(name, value.into())
    } else if let Some(mode) = after(text, "mode") {
        match mode {
            "" => return Err("After mode comes a mode of the radio, such as USB".into()),
            mode => Step::Mode(mode.into()),
        }
    } else if let Some(place) = after(text, "frequency").or_else(|| after(text, "freq")) {
        if place.starts_with(['+', '-', '\u{2212}']) {
            let place = place.replace('\u{2212}', "-");
            let read = number_and_unit(&place);
            let (number, factor) = read.ok_or(format!("\"{place}\" is no frequency"))?;
            Step::Shift((number * factor.unwrap_or(1.0)).round())
        } else {
            Step::Frequency(frequency(place)?)
        }
    } else if let Some(time) = after(text, "pause").or_else(|| after(text, "wait")) {
        pause(time)?
    } else if let Some(rest) = after(text, "menu") {
        let (number, value) = rest.split_once([' ', '=']).unwrap_or((rest, ""));
        let digits = |t: &str| t.chars().all(|c| c.is_ascii_alphanumeric());
        let value = value.trim();
        if number.is_empty() || value.is_empty() || !digits(number) {
            return Err("After menu come the number of the entry and its new value".into());
        }
        Step::Menu(number.into(), value.into())
    } else if let Some(words) = after(text, "morse") {
        match words {
            "" => return Err("After morse comes the text".into()),
            words => Step::Morse(words.into()),
        }
    } else if let Some(state) = after(text, "transmit") {
        match state.to_lowercase().as_str() {
            "on" | "" => Step::Transmit(true),
            "off" => Step::Transmit(false),
            _ => return Err("Transmit can be on or off".into()),
        }
    } else if let Some(name) = after(text, "macro").or_else(|| after(text, "run")) {
        match name {
            "" => return Err("After macro comes the name of another macro".into()),
            name => Step::Macro(name.into()),
        }
    } else if is_command(text) {
        Step::Command(text.into())
    } else {
        return Err("This is not understood. Write raw in front of a command".into());
    };
    Ok(Some((step, false)))
}

/// All lines that do something, or the number of the first one that is not understood and why.
pub fn read(text: &str, more: &[(String, String)]) -> Result<Vec<Line>, (usize, String)> {
    let mut all = Vec::new();
    for (number, line) in (1..).zip(text.lines()) {
        if let Some((step, lenient)) = read_line(line, more).map_err(|e| (number, e))? {
            all.push(Line {
                number,
                text: line.trim().into(),
                step,
                lenient,
            });
        }
    }
    Ok(all)
}

/// A frequency as it is written in a step.
pub fn written(hz: f64) -> String {
    format!("{:.6} MHz", hz / 1e6)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(text: &str) -> Step {
        let read = read_line(text, &[]).unwrap_or_else(|e| panic!("{text}: {e}"));
        read.unwrap().0
    }

    fn set(name: &str, value: &str) -> Step {
        Step::Set(name.into(), value.into())
    }

    #[test]
    fn reads_every_example_of_the_manual_of_ham_radio_deluxe() {
        let text = "# Set mode to USB.\nMD2\n# Set frequency to 50.150 MHz\nFA00050150000\n@ 250\n";
        let lines = read(text, &[]).unwrap();
        let steps: Vec<_> = lines.iter().map(|l| (l.number, l.step.clone())).collect();
        let command = |c: &str| Step::Command(c.into());
        assert_eq!(
            steps,
            [
                (2, command("MD2")),
                (4, command("FA00050150000")),
                (5, Step::Pause(Duration::from_millis(250)))
            ]
        );
        for text in [
            "MD1",
            "AG0100",
            "FT1",
            "06-00",
            "14-01-00",
            "1A-05-00-31-07",
            "*M2",
            "*Ox01",
            "*Ux20",
            "*Wx1D",
            "00-00-00-00-0C",
            "FA00014200000;",
            "md2",
            "FE FE 94 E0 06 01 FD",
        ] {
            assert_eq!(step(text), command(text));
        }
        assert_eq!(read_line("# Some interesting text.", &[]), Ok(None));
    }

    #[test]
    fn reads_words() {
        assert_eq!(step("mode USB-D"), Step::Mode("USB-D".into()));
        for text in [
            "frequency 14.200 MHz",
            "freq 14200 kHz",
            "Frequency: 14.200.000",
            "frequency 14200000",
            "frequency 14,2",
            "frequency 14.200.000 MHz",
        ] {
            assert_eq!(step(text), Step::Frequency(14.2e6), "{text}");
        }
        assert_eq!(step("frequency +5 kHz"), Step::Shift(5000.0));
        assert_eq!(step("frequency -500"), Step::Shift(-500.0));
        assert_eq!(step("pause 2 s"), Step::Pause(Duration::from_secs(2)));
        assert_eq!(step("power 50"), set("power", "50"));
        assert_eq!(step("Set power to 50 %"), set("power", "50 %"));
        assert_eq!(step("Noise blanker level = 5"), set("nb_level", "5"));
        assert_eq!(step("nb level 5"), set("nb_level", "5"));
        assert_eq!(step("nb on"), set("nb", "on"));
        assert_eq!(step("press swap"), set("swap", ""));
        assert_eq!(step("menu 048 005"), Step::Menu("048".into(), "005".into()));
        assert_eq!(step("morse CQ CQ"), Step::Morse("CQ CQ".into()));
        // Not a text to be sent.
        assert_eq!(step("Morse speed 20"), set("speed", "20"));
        assert_eq!(step("transmit off"), Step::Transmit(false));
        assert_eq!(step("macro Low power"), Step::Macro("Low power".into()));
        assert_eq!(step("raw powr"), Step::Command("powr".into()));
        let tried = read_line("try agc Fast", &[]);
        assert_eq!(tried, Ok(Some((set("agc", "Fast"), true))));
        let own = [("cat_whisker".to_string(), "Cat whisker".to_string())];
        let read = read_line("cat whisker 3", &own).unwrap().unwrap();
        assert_eq!(read.0, set("cat_whisker", "3"));
    }

    #[test]
    fn says_what_is_wrong_and_where() {
        for wrong in [
            "powr 50",
            "frequency 14200",
            "frequency high",
            "mode",
            "@ soon",
            "@ 99999999",
            "press nothing",
            "transmit maybe",
            "macro",
            "try",
            "menu 048",
            "raw",
        ] {
            let read = read(&format!("# first\n{wrong}"), &[]);
            assert_eq!(read.unwrap_err().0, 2, "{wrong}");
        }
        // Letters outside of ASCII must not be cut in the middle.
        for strange in ["\u{fc}", "pr\u{e9}amp", "@", "\u{2212}5", "=", ""] {
            let _ = read_line(strange, &[]);
        }
    }
}
