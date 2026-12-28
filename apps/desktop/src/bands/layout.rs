// SPDX-License-Identifier: MPL-2.0

//! A band layout as data: which bands there are, what each part of them is for, and the text it is kept in.
//!
//! The files in `assets/bands/` have the same form as an exported layout. Frequencies in them are in kHz:
//!
//! ```text
//! layout My bands
//! band 40 m: 7000-7200 LSB 7100
//!   7000-7040 CW
//!   7050-7200 All
//! service Air: 118000-137000 AM 121500 off
//! ```

use std::fmt::Write;
use std::sync::OnceLock;

use crate::station::Mode;
use crate::words::raw;
use gpui::SharedString;

/// What a part of a band is for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Use {
    Cw,
    /// Narrow digital modes; Morse code is welcome there too.
    Digital,
    All,
    Beacons,
    Satellites,
    Fm,
    /// The licence or the plan leaves this part out.
    Closed,
}

impl Use {
    pub const EVERY: [Self; 7] = [
        Self::Cw,
        Self::Digital,
        Self::All,
        Self::Beacons,
        Self::Satellites,
        Self::Fm,
        Self::Closed,
    ];

    /// As in the files.
    pub fn name(self) -> &'static str {
        match self {
            Self::Cw => "CW",
            Self::Digital => "Digital",
            Self::All => "All",
            Self::Beacons => "Beacons",
            Self::Satellites => "Satellites",
            Self::Fm => "FM",
            Self::Closed => "Closed",
        }
    }

    /// For the screen.
    pub fn label(self) -> &'static str {
        match self {
            Self::Digital => "Digital modes",
            Self::All => "All modes",
            Self::Closed => "Not allowed",
            other => other.name(),
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Segment {
    /// In Hz, as everything here.
    pub from: f64,
    pub to: f64,
    pub usage: Use,
    /// The mode for it, if its use does not say that.
    pub mode: Option<Mode>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Band {
    pub name: String,
    pub from: f64,
    pub to: f64,
    /// What is usual there, and where its button goes at first.
    pub mode: Mode,
    pub home: f64,
    /// Whether it has a button. In a band that is off nothing is sent.
    pub on: bool,
    /// Something that is only received, such as the airband.
    pub service: bool,
    pub segments: Vec<Segment>,
}

impl Band {
    pub fn holds(&self, hz: f64) -> bool {
        (self.from..=self.to).contains(&hz)
    }

    pub fn segment(&self, hz: f64) -> Option<&Segment> {
        // On a border the upper one counts, as with frequencies that are typed.
        let all = self.segments.iter().rev();
        all.into_iter().find(|s| (s.from..=s.to).contains(&hz))
    }

    /// Whether something from `low` to `high` may be sent here.
    fn allows(&self, low: f64, high: f64) -> bool {
        let closed = |s: &Segment| s.usage == Use::Closed && low < s.to && high > s.from;
        self.on
            && !self.service
            && self.holds(low)
            && self.holds(high)
            && !self.segments.iter().any(closed)
    }

    /// The mode for this place, if the plan says one.
    pub fn mode_at(&self, hz: f64) -> Option<Mode> {
        let Some(segment) = self.segment(hz) else {
            return (self.service || self.segments.is_empty()).then_some(self.mode);
        };
        if segment.mode.is_some() {
            return segment.mode;
        }
        match segment.usage {
            Use::Cw | Use::Beacons => Some(Mode::Cw),
            Use::Digital => Some(Mode::Usb),
            Use::Fm => Some(Mode::Nfm),
            // Higher up there is much else beside voice in a sideband.
            Use::All if self.to <= 30e6 && matches!(self.mode, Mode::Usb | Mode::Lsb) => {
                Some(self.mode)
            }
            _ => None,
        }
    }

    /// The middle of its first part for this use.
    fn middle(&self, usage: Use) -> Option<f64> {
        let part = self.segments.iter().find(|s| s.usage == usage)?;
        Some(((part.from + part.to) / 2e3).round() * 1e3).filter(|hz| self.holds(*hz))
    }

    /// Three places to begin with: the usual one, one for Morse code and one for digital modes.
    pub fn places(&self) -> [(f64, Mode); 3] {
        let home = (self.home, self.mode);
        if self.service {
            return [home; 3];
        }
        let morse = self.middle(Use::Cw).map_or(home, |hz| (hz, Mode::Cw));
        let ft8 = crate::ft8::places(Default::default())
            .into_iter()
            .map(|p| p.1)
            .find(|hz| self.allows(*hz, *hz + 3e3));
        let digital = ft8.or_else(|| self.middle(Use::Digital));
        [home, morse, digital.map_or(home, |hz| (hz, Mode::Usb))]
    }

    /// Its name on the screen. One that somebody made up is not translated.
    pub fn title(&self) -> SharedString {
        let known = |l: &Layout| l.bands.iter().any(|b| b.name == self.name);
        match shipped().iter().any(known) {
            true => self.name.clone().into(),
            false => raw(&self.name),
        }
    }

    /// Its parts on one line, for the field in the editor.
    pub fn parts(&self) -> String {
        let all: Vec<String> = self.segments.iter().map(line).collect();
        all.join(", ")
    }

    /// What does not fit together, if anything.
    pub fn problem(&self) -> Option<String> {
        let name = raw(self.name.trim());
        if self.name.trim().is_empty() || self.name.contains([':', '\n', '\r']) {
            return Some("The band needs a name without a colon".into());
        }
        if !(1e3..=1e12).contains(&self.from) || !(self.from < self.to && self.to <= 1e12) {
            return Some(format!("{name}: the end has to be above the beginning"));
        }
        if !self.holds(self.home) {
            return Some(format!("{name}: the first frequency is outside"));
        }
        let mut last = self.from;
        for part in &self.segments {
            if part.from < last || part.to <= part.from || part.to > self.to {
                return Some(format!(
                    "{name}: {} overlaps another part or is outside",
                    line(part)
                ));
            }
            last = part.to;
        }
        None
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Layout {
    pub name: String,
    pub bands: Vec<Band>,
}

impl Layout {
    /// Whether all from `low` to `high` lies in a band and in no part that is closed.
    pub fn allows(&self, low: f64, high: f64) -> bool {
        self.bands.iter().any(|b| b.allows(low, high))
    }

    /// The band of a frequency, those of radio amateurs first.
    pub fn at(&self, hz: f64) -> Option<&Band> {
        let mut all: Vec<&Band> = self.bands.iter().filter(|b| b.holds(hz)).collect();
        all.sort_by_key(|b| b.service);
        all.first().copied()
    }

    pub fn band(&self, name: &str) -> Option<&Band> {
        let name = name.trim();
        // Also as in logbooks, such as 20m.
        let plain = |n: &str| n.replace(' ', "").to_lowercase();
        let same = |b: &&Band| plain(&b.name) == plain(name);
        self.bands.iter().find(same)
    }

    /// Reads one layout; further ones in the same text are left out.
    pub fn read(text: &str) -> Result<Self, String> {
        let mut layout: Option<Self> = None;
        for (i, all) in text.lines().enumerate() {
            let all = all.trim_start_matches('\u{feff}').trim();
            if all.is_empty() || all.starts_with('#') {
                continue;
            }
            let wrong = |why: &str| format!("Line {}: {why}", i + 1);
            if let Some(name) = all.strip_prefix("layout ") {
                if layout.is_some() {
                    break;
                }
                layout = Some(Self {
                    name: name.trim().into(),
                    bands: Vec::new(),
                });
                continue;
            }
            let Some(layout) = &mut layout else {
                return Err(
                    "This is no band layout. It has to begin with the word layout and its name"
                        .into(),
                );
            };
            let band = all.strip_prefix("band ").map(|rest| (rest, false));
            match band.or_else(|| all.strip_prefix("service ").map(|rest| (rest, true))) {
                Some((rest, service)) => {
                    let band = read_band(rest, service);
                    layout
                        .bands
                        .push(band.ok_or(wrong("this is not understood as a band"))?);
                }
                None => {
                    let band = layout.bands.last_mut();
                    let band = band.ok_or(wrong("a part needs a band above it"))?;
                    band.segments
                        .push(read_segment(all).ok_or(wrong("this is not understood"))?);
                }
            }
        }
        let layout = layout.ok_or("This file has no band layout")?;
        if layout.name.is_empty() || layout.bands.is_empty() {
            return Err("This band layout is empty".into());
        }
        match layout.bands.iter().find_map(Band::problem) {
            Some(problem) => Err(problem),
            None => Ok(layout),
        }
    }

    pub fn text(&self) -> String {
        let mut text = format!("layout {}\n", self.name);
        for band in &self.bands {
            let what = if band.service { "service" } else { "band" };
            let off = if band.on { "" } else { " off" };
            let _ = writeln!(
                text,
                "\n{what} {}: {}-{} {} {}{off}",
                band.name,
                khz(band.from),
                khz(band.to),
                band.mode.label(),
                khz(band.home)
            );
            for segment in &band.segments {
                let _ = writeln!(text, "  {}", line(segment));
            }
        }
        text
    }
}

fn khz(hz: f64) -> String {
    format!("{}", (hz * 10.0).round() / 1e4)
}

fn line(s: &Segment) -> String {
    let mode = s.mode.map_or(String::new(), |m| format!(" {}", m.label()));
    format!("{}-{} {}{mode}", khz(s.from), khz(s.to), s.usage.name())
}

/// In Hz. Also with a comma, as people type it.
fn hertz(text: &str) -> Option<f64> {
    let khz: f64 = text.trim().replace(',', ".").parse().ok()?;
    Some((khz * 1e4).round() / 10.0).filter(|hz| (0.0..=1e12).contains(hz))
}

fn range(text: &str) -> Option<(f64, f64)> {
    let (from, to) = text.split_once(['-', '\u{2013}'])?;
    Some((hertz(from)?, hertz(to)?))
}

pub fn mode_named(name: &str) -> Option<Mode> {
    let name = if name.eq_ignore_ascii_case("FM") {
        "NFM"
    } else {
        name
    };
    Mode::ALL
        .into_iter()
        .find(|m| m.label().eq_ignore_ascii_case(name))
}

fn read_band(text: &str, service: bool) -> Option<Band> {
    let (name, rest) = text.rsplit_once(':')?;
    let mut words = rest.split_whitespace();
    let (from, to) = range(words.next()?)?;
    Some(Band {
        name: name.trim().into(),
        from,
        to,
        mode: mode_named(words.next()?)?,
        home: hertz(words.next()?)?,
        on: words.next() != Some("off"),
        service,
        segments: Vec::new(),
    })
}

fn read_segment(text: &str) -> Option<Segment> {
    let mut words = text.split_whitespace();
    let (from, to) = range(words.next()?)?;
    let name = words.next()?;
    let mut uses = Use::EVERY.into_iter();
    let usage = uses.find(|u| u.name().eq_ignore_ascii_case(name))?;
    let mode = match words.next() {
        Some(name) => Some(mode_named(name)?),
        None => None,
    };
    Some(Segment {
        from,
        to,
        usage,
        mode,
    })
}

/// The parts as they are typed in the editor: `7000-7040 CW, 7050-7200 All`.
pub fn read_parts(text: &str) -> Result<Vec<Segment>, String> {
    let parts = text.split([',', ';']).map(str::trim);
    parts
        .filter(|p| !p.is_empty())
        .map(|p| read_segment(p).ok_or(format!("The part {} is not understood", raw(p))))
        .collect()
}

/// Name of the file, for the tests, and what is in it.
const FILES: [&str; 12] = [
    include_str!("../../assets/bands/iaru-1.txt"),
    include_str!("../../assets/bands/iaru-2.txt"),
    include_str!("../../assets/bands/iaru-3.txt"),
    include_str!("../../assets/bands/de-a.txt"),
    include_str!("../../assets/bands/de-e.txt"),
    include_str!("../../assets/bands/de-n.txt"),
    include_str!("../../assets/bands/tr-a.txt"),
    include_str!("../../assets/bands/tr-b.txt"),
    include_str!("../../assets/bands/tr-c.txt"),
    include_str!("../../assets/bands/us-technician.txt"),
    include_str!("../../assets/bands/us-general.txt"),
    include_str!("../../assets/bands/us-extra.txt"),
];
const SERVICES: &str = include_str!("../../assets/bands/services.txt");

/// The layouts of the app, those of the three regions first. Each has the services behind its bands.
pub fn shipped() -> &'static [Layout] {
    static ALL: OnceLock<Vec<Layout>> = OnceLock::new();
    ALL.get_or_init(|| {
        let read = |text| Layout::read(text).expect("a test reads the same file");
        let services = read(SERVICES).bands;
        let mut all: Vec<Layout> = FILES.into_iter().map(read).collect();
        for layout in &mut all {
            layout.bands.extend(services.clone());
        }
        all
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(name: &str) -> &'static Layout {
        shipped().iter().find(|l| l.name == name).unwrap()
    }

    /// Whether each of these can be sent on, in kHz.
    fn check(name: &str, inside: &[f64], outside: &[f64]) {
        let allows = |khz: &f64| layout(name).allows(khz * 1e3, khz * 1e3);
        for khz in inside {
            assert!(allows(khz), "{name}: {khz} is missing");
        }
        for khz in outside {
            assert!(!allows(khz), "{name}: {khz} is too much");
        }
    }

    #[test]
    fn every_plan_fits_together() {
        // `read` refuses parts that overlap or are outside.
        assert_eq!(shipped().len(), FILES.len());
        for layout in shipped() {
            let amateur: Vec<&Band> = layout.bands.iter().filter(|b| !b.service).collect();
            for pair in amateur.windows(2) {
                assert!(
                    pair[0].to < pair[1].from,
                    "{} {}",
                    layout.name,
                    pair[1].name
                );
            }
            for band in amateur {
                for (hz, _) in band.places() {
                    assert!(band.allows(hz, hz), "{} {} {hz}", layout.name, band.name);
                }
                // Everywhere in the app the same names are used.
                let known = perfect_sdr_logbook::band_of(band.home).unwrap();
                let name = band.name.replace(' ', "").replace("2200", "2190");
                assert_eq!(name, known, "{}", layout.name);
            }
        }
    }

    #[test]
    fn regions_have_all_bands() {
        let usual = "2200 m,630 m,160 m,80 m,60 m,40 m,30 m,20 m,17 m,15 m,12 m,10 m,6 m,2 m,70 cm,23 cm,13 cm,9 cm,6 cm,3 cm";
        for name in ["IARU Region 1", "IARU Region 2", "IARU Region 3"] {
            for band in usual.split(',') {
                assert!(layout(name).band(band).is_some(), "{name}: {band}");
            }
        }
        assert!(layout("IARU Region 1").band("4 m").is_some());
        check(
            "IARU Region 1",
            &[7199.0, 145_500.0],
            &[7201.0, 146_100.0, 29_515.0],
        );
        check("IARU Region 2", &[7299.0, 147_900.0, 3999.0], &[7301.0]);
        check("IARU Region 3", &[3899.0, 147_900.0], &[3901.0, 7201.0]);
    }

    #[test]
    fn licences_have_their_limits() {
        check(
            "Germany, class A",
            &[7001.0, 50_100.0, 5355.0],
            &[70_200.0, 7201.0, 2_310_000.0],
        );
        check(
            "Germany, class E",
            &[3700.0, 28_100.0],
            &[7100.0, 14_200.0, 50_100.0],
        );
        check(
            "Germany, class N",
            &[28_100.0, 145_500.0, 433_500.0],
            &[21_200.0, 1_296_200.0],
        );
        check(
            "Turkey, class A",
            &[1849.0, 433_500.0],
            &[1851.0, 434_000.0],
        );
        check("Turkey, class C", &[145_500.0], &[50_100.0]);
        check(
            "USA, Technician",
            &[3530.0, 7100.0, 28_400.0, 146_000.0],
            &[3700.0, 14_200.0, 28_501.0, 7126.0],
        );
        check(
            "USA, General",
            &[3801.0, 7176.0, 14_226.0, 5332.0],
            &[3799.0, 7174.0, 14_224.0, 7024.0, 5340.0],
        );
        check("USA, Extra", &[3500.0, 7000.0, 14_151.0], &[221_000.0]);
        // A signal that crosses a gap lies in two bands and in none.
        assert!(!layout("USA, General").allows(3599e3, 3801e3));
    }

    #[test]
    fn segments_say_the_mode() {
        let plan = layout("IARU Region 1");
        let mode = |khz: f64| plan.at(khz * 1e3).and_then(|b| b.mode_at(khz * 1e3));
        assert_eq!(mode(7010.0), Some(Mode::Cw));
        assert_eq!(mode(7045.0), Some(Mode::Usb));
        assert_eq!(mode(7100.0), Some(Mode::Lsb));
        assert_eq!(mode(14_200.0), Some(Mode::Usb));
        assert_eq!(mode(144_300.0), Some(Mode::Usb));
        assert_eq!(mode(145_500.0), Some(Mode::Nfm));
        assert_eq!(mode(100_000.0), Some(Mode::Wfm));
        // Here the plan leaves the choice.
        assert_eq!(mode(145_900.0), None);
        assert_eq!(mode(8000.0), None);
    }

    #[test]
    fn a_layout_comes_back_from_its_file() {
        for layout in shipped() {
            assert_eq!(&Layout::read(&layout.text()).unwrap(), layout);
        }
        let read = |text: &str| Layout::read(text).unwrap_err();
        assert!(read("hello").contains("no band layout"));
        assert!(read("layout A\nband X: 7000-6000 USB 6500").contains("above"));
        assert!(read("layout A\nband X: 7000-7100 USB 7050\n6990-7010 CW").contains("outside"));
        assert!(read("layout A\nband X: 7000-7100 USB 7050\nwhat").contains("Line 3"));
        assert!(read("layout A\n").contains("empty"));
        for wild in ["band : -", "band x: nan-inf USB nan", "service", "1-2"] {
            assert!(
                Layout::read(&format!("layout A\n{wild}")).is_err(),
                "{wild}"
            );
        }
    }

    #[test]
    fn parts_can_be_typed() {
        let band = &layout("IARU Region 1").bands[7];
        assert_eq!(read_parts(&band.parts()).unwrap(), band.segments);
        assert!(read_parts("7000-7010 Nothing").is_err());
        assert_eq!(read_parts(" ").unwrap(), []);
    }
}
