// SPDX-License-Identifier: MPL-2.0

//! Names of frequencies that the owner has written into a file beside the settings, such as beacons, nets and repeaters. The page shows
//! them in the waterfall.
//!
//! A line is a frequency in kHz, a mode if it is wanted, and the name: `14100cw International beacons`. That is also how
//! WebSDR writes them in its `stationinfo.txt`, so an owner can take that file along.

use perfect_sdr_engine::Mode;
use serde_json::{Value, json};

use super::ranges::Ranges;
use super::signals::usual_mode;

/// More would fill the screen, and make the page slow.
const MOST: usize = 5000;
/// Longest name.
const LONGEST: usize = 60;

#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    /// In Hz.
    pub frequency: f64,
    pub mode: Mode,
    pub name: String,
}

impl Label {
    /// Empty lines, comments and what makes no sense are left out.
    pub fn read_all(text: &str) -> Vec<Self> {
        let lines = text.trim_start_matches('\u{feff}').lines();
        let mut all: Vec<Self> = lines.filter_map(Self::read).take(MOST).collect();
        all.sort_by(|a, b| a.frequency.total_cmp(&b.frequency));
        all
    }

    fn read(line: &str) -> Option<Self> {
        let line = line.trim();
        let ends = line
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(line.len());
        let (khz, rest) = line.split_at(ends);
        let frequency = khz.parse::<f64>().ok().filter(|k| *k > 0.0)? * 1e3;
        let (word, name) = rest.split_once(char::is_whitespace)?;
        let mode = mode(word);
        // Without a space in front it is no mode, but the name begins at once.
        let name = match mode.is_some() || word.is_empty() {
            true => name,
            false => rest,
        };
        let name: String = name
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(LONGEST)
            .collect();
        (!name.is_empty()).then(|| Self {
            frequency,
            mode: mode.unwrap_or_else(|| usual_mode(frequency, 2700.0)),
            name,
        })
    }

    /// The line that says it.
    pub fn line(&self) -> String {
        let (khz, mode) = (self.frequency / 1e3, self.mode.label().to_lowercase());
        format!("{khz}{mode} {}", self.name)
    }

    fn json(&self) -> Value {
        json!({"frequency": self.frequency, "mode": self.mode.label(), "name": self.name})
    }
}

/// `fm` is what most programs call the narrow one.
pub fn mode(word: &str) -> Option<Mode> {
    let name = match word.to_ascii_lowercase().as_str() {
        "fm" => "nfm".into(),
        "cwu" | "cwl" => "cw".to_string(),
        other => other.to_string(),
    };
    (Mode::ALL.into_iter()).find(|m| m.label().eq_ignore_ascii_case(&name))
}

/// What visitors may know: only what is in a band, from its lower to its upper edge, and open to them.
pub fn json(text: &str, bands: &[(f64, f64)], open: &Ranges) -> String {
    let all = Label::read_all(text).into_iter().filter(|label| {
        let hz = label.frequency;
        bands.iter().any(|(low, high)| (*low..=*high).contains(&hz))
            && open.allow(hz, label.mode, Some(1.0))
    });
    Value::Array(all.map(|l| l.json()).collect()).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_file_of_a_websdr() {
        let all = Label::read_all(
            "# mine\n\n14100cw International beacons\n7090 Meeting of the club\n3699.5lsb  Net\r\n145500fm Call\nnonsense\n5 \n10136usb\n28074USB FT8\n1.2.3 x",
        );
        let told: Vec<_> = all
            .iter()
            .map(|l| (l.frequency, l.mode, l.name.as_str()))
            .collect();
        assert_eq!(
            told,
            [
                (3_699_500.0, Mode::Lsb, "Net"),
                (7_090_000.0, Mode::Lsb, "Meeting of the club"),
                (14_100_000.0, Mode::Cw, "International beacons"),
                (28_074_000.0, Mode::Usb, "FT8"),
                (145_500_000.0, Mode::Nfm, "Call"),
            ]
        );
        let again: Vec<String> = all.iter().map(Label::line).collect();
        assert_eq!(Label::read_all(&again.join("\n")), all);
    }

    #[test]
    fn says_only_what_is_open() {
        let text = "7090 A\n7300am B\n14100cw C";
        let told = json(text, &[(6.5e6, 7.5e6)], &Ranges::default());
        assert!(told.contains("\"A\"") && !told.contains("\"B\"") && !told.contains("\"C\""));
    }
}
