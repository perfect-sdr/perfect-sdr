// SPDX-License-Identifier: MPL-2.0

//! Picks out the spots that somebody wants to see, or to be told about.

use regex::{Regex, RegexBuilder};

use crate::order::Titled;
use crate::{Facts, Level, Members, Place, Program, Source, Spot, Thing, Wants};

/// The most letters of a regular expression.
const LONGEST: usize = 1000;

/// Modes that are received in the same way.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    Morse,
    Voice,
    /// FT8 and FT4, which most spots are.
    Ft,
    /// Pictures.
    Sstv,
    /// All others that need a computer.
    Data,
}

impl Kind {
    pub const ALL: [Kind; 5] = [Kind::Morse, Kind::Voice, Kind::Ft, Kind::Sstv, Kind::Data];

    pub fn label(self) -> &'static str {
        match self {
            Kind::Morse => "CW",
            Kind::Voice => "Voice",
            Kind::Ft => "FT8, FT4",
            Kind::Sstv => "SSTV",
            Kind::Data => "Other data",
        }
    }

    pub fn of(mode: &str) -> Option<Self> {
        Some(match mode {
            "" => return None,
            "CW" => Kind::Morse,
            "SSB" | "USB" | "LSB" | "FM" | "AM" | "DV" => Kind::Voice,
            "FT8" | "FT4" => Kind::Ft,
            "SSTV" => Kind::Sstv,
            _ => Kind::Data,
        })
    }
}

/// Everything that is not `None` or empty has to fit. Of a list, one is enough.
#[derive(Clone, PartialEq, Default, Debug)]
pub struct Filter {
    pub title: String,
    /// Positions in [`crate::BANDS`].
    pub bands: Vec<usize>,
    /// The frequency in Hz, from and to.
    pub low: Option<f64>,
    pub high: Option<f64>,
    pub kinds: Vec<Kind>,
    pub sources: Vec<Source>,
    pub programs: Vec<Program>,
    /// In seconds.
    pub age: Option<f64>,
    /// A part of anything in the spot, or of the country.
    pub text: String,
    pub call: Pattern,
    /// Whole words of the comment, or several words in a row.
    pub words: Vec<String>,
    /// So many spots are shown. That is for whoever shows them, [`Filter::fits`] does not count.
    pub most: Option<usize>,
    pub wants: Wants,
    /// Leaves out who is in the logbook on this band and in this kind of mode.
    pub not_worked_here: bool,
    pub members: Members,
    /// Where the station is: two letters, and the main prefixes of countries as in [`Place`].
    pub continents: Vec<String>,
    pub countries: Vec<String>,
    /// Where it was heard.
    pub by_continents: Vec<String>,
    pub by_countries: Vec<String>,
    pub by_cq: Vec<u8>,
    /// Callsigns with stars that are left out, as a station and as one that heard it.
    pub without: Vec<String>,
    /// Leaves out what a skimmer may have misread, see [`Spot::doubtful`].
    pub no_doubtful: bool,
}

impl Titled for Filter {
    fn title(&self) -> &str {
        &self.title
    }

    fn set_title(&mut self, title: String) {
        self.title = title;
    }
}

impl Filter {
    pub fn fits(&self, spot: &Spot, facts: &Facts, now: f64) -> bool {
        let one_of = |all: &[String], one: &str| all.iter().any(|a| a.eq_ignore_ascii_case(one));
        let place = |all: &[String], place: &Option<Place>, part: fn(&Place) -> &String| {
            all.is_empty() || place.as_ref().is_some_and(|p| one_of(all, part(p)))
        };
        (self.bands.is_empty() || spot.band().is_some_and(|b| self.bands.contains(&b)))
            && self.low.is_none_or(|low| spot.frequency >= low)
            && self.high.is_none_or(|high| spot.frequency <= high)
            && (self.kinds.is_empty() || spot.kind().is_some_and(|k| self.kinds.contains(&k)))
            && (self.sources.is_empty() || self.sources.contains(&spot.source))
            && (self.programs.is_empty()
                || (spot.reference.as_ref()).is_some_and(|r| self.programs.contains(&r.0)))
            && self.age.is_none_or(|a| now - spot.time <= a)
            && (self.wants.is_empty() || self.wants.meets(facts.new))
            && !(self.not_worked_here && facts.worked_here)
            && (self.members.is_empty() || self.members.meets(facts.members))
            && !(self.no_doubtful && spot.doubtful)
            && place(&self.continents, &facts.dx, |p| &p.continent)
            && place(&self.countries, &facts.dx, |p| &p.prefix)
            && place(&self.by_continents, &facts.by, |p| &p.continent)
            && place(&self.by_countries, &facts.by, |p| &p.prefix)
            && (self.by_cq.is_empty()
                || (facts.by.as_ref()).is_some_and(|p| self.by_cq.contains(&p.cq)))
            && (self.call.is_empty() || self.call.call(&spot.call))
            && !self.leaves_out(spot)
            && (self.words.is_empty() || self.words.iter().any(|w| says(&spot.comment, w)))
            && self.finds(spot, facts)
    }

    fn leaves_out(&self, spot: &Spot) -> bool {
        // Q2XYZ-# and Q2XYZ-2 are both of Q2XYZ.
        let spotter = spot.spotter.split('-').next().unwrap_or_default();
        self.without
            .iter()
            .map(|p| p.trim())
            // An unfinished one leaves out nothing.
            .filter(|p| p.chars().any(char::is_alphanumeric))
            .any(|p| {
                call_like(p, &spot.call)
                    || call_like(p, spotter)
                    || matches(p.as_bytes(), spot.spotter.as_bytes())
            })
    }

    fn finds(&self, spot: &Spot, facts: &Facts) -> bool {
        let text = self.text.trim().to_uppercase();
        let country = facts.dx.iter().flat_map(|p| [&p.country, &p.prefix]);
        let reference = spot.reference.iter().map(|r| &r.1);
        text.is_empty()
            || [
                &spot.call,
                &spot.spotter,
                &spot.comment,
                &spot.place,
                &spot.grid,
            ]
            .into_iter()
            .chain(reference)
            .chain(country)
            .any(|t| t.to_uppercase().contains(&text))
    }
}

/// The filters that everybody has at first.
pub fn ready() -> Vec<Filter> {
    let named = |title: &str| Filter {
        title: title.into(),
        ..Filter::default()
    };
    let between = |title: &str, low: f64, high: f64| Filter {
        low: Some(low * 1e6),
        high: Some(high * 1e6),
        ..named(title)
    };
    let only = |title: &str, kinds: &[Kind]| Filter {
        kinds: kinds.to_vec(),
        ..named(title)
    };
    let new = (Level::ALL.into_iter()).fold(Wants::default(), |w, l| w.with(Thing::Country, l));
    vec![
        named("All"),
        between("HF", 1.8, 30.0),
        between("HF + 6 m", 1.8, 54.0),
        between("VHF", 30.0, 300.0),
        between("UHF", 300.0, 3000.0),
        only("Voice", &[Kind::Voice]),
        only("CW", &[Kind::Morse]),
        only("Digital", &[Kind::Ft, Kind::Data]),
        only("SSTV", &[Kind::Sstv]),
        Filter {
            wants: new,
            ..named("New for the log")
        },
        Filter {
            programs: vec![Program::Pota, Program::Sota, Program::Wwff],
            ..named("Parks and summits")
        },
    ]
}

/// Whether a comment has these words, not only as a part of longer ones.
fn says(comment: &str, words: &str) -> bool {
    let (comment, words) = (comment.to_uppercase(), words.trim().to_uppercase());
    let ends = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
    !words.is_empty()
        && comment.match_indices(&words).any(|(at, found)| {
            ends(comment[..at].chars().next_back())
                && ends(comment[at + found.len()..].chars().next())
        })
}

/// Callsigns and references somebody waits for: `Q1ABC, 3Y*, DE-0001`. A star stands for anything.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Alarm(Vec<String>);

impl Alarm {
    pub fn read(text: &str) -> Self {
        let words = text.split(|c: char| c == ',' || c == ';' || c.is_whitespace());
        // A star alone would ring for every spot.
        let useful = words.filter(|w| w.chars().any(char::is_alphanumeric));
        Self(useful.map(str::to_uppercase).collect())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The pattern that a callsign fits. Somebody who waits for Q1ABC also wants DL/Q1ABC/P.
    pub fn call(&self, call: &str) -> Option<&str> {
        self.find(|p| call_like(p, call))
    }

    /// The pattern that a whole text fits.
    pub fn whole(&self, text: &str) -> Option<&str> {
        self.find(|p| matches(p.as_bytes(), text.as_bytes()))
    }

    /// What was waited for, if the spot is that.
    pub fn rings(&self, spot: &Spot) -> Option<&str> {
        let reference = spot.reference.as_ref();
        self.call(&spot.call).or_else(|| self.whole(&reference?.1))
    }

    fn find(&self, fits: impl Fn(&str) -> bool) -> Option<&str> {
        self.0.iter().map(String::as_str).find(|p| fits(p))
    }
}

/// Whether a callsign or a part of it, such as Q1ABC in DL/Q1ABC/P, is like a pattern with stars.
fn call_like(pattern: &str, call: &str) -> bool {
    matches(pattern.as_bytes(), call.as_bytes())
        || call.contains('/')
            && call
                .split('/')
                .any(|part| matches(pattern.as_bytes(), part.as_bytes()))
}

/// Which callsigns are meant: some with stars as in [`Alarm`], or a regular expression between two slashes such as
/// `/^[2GM]Z/`. The expression may fit anywhere in the callsign unless it says otherwise with `^` and `$`. Capital and
/// small letters are the same.
#[derive(Clone, Default)]
pub struct Pattern {
    text: String,
    stars: Alarm,
    expression: Option<Regex>,
}

impl Pattern {
    /// Reads what somebody typed, or says in plain English what is wrong with it.
    pub fn read(text: &str) -> Result<Self, String> {
        let text = text.trim();
        let Some(rest) = text.strip_prefix('/') else {
            return Ok(Self {
                text: text.into(),
                stars: Alarm::read(text),
                expression: None,
            });
        };
        let Some(inner) = rest.strip_suffix('/') else {
            return Err("A regular expression ends with a slash, such as /^Q1/".into());
        };
        if inner.is_empty() {
            return Ok(Self::default());
        }
        if inner.len() > LONGEST {
            return Err("The regular expression is too long".into());
        }
        let expression = RegexBuilder::new(inner)
            .case_insensitive(true)
            .size_limit(1 << 20)
            .dfa_size_limit(1 << 20)
            .nest_limit(50)
            .build()
            .map_err(|e| plain(&e))?;
        Ok(Self {
            text: text.into(),
            stars: Alarm::default(),
            expression: Some(expression),
        })
    }

    /// As it was typed.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Whether nothing is meant.
    pub fn is_empty(&self) -> bool {
        self.expression.is_none() && self.stars.is_empty()
    }

    /// Whether the callsign or a part of it, such as Q1ABC in DL/Q1ABC/P, is meant.
    pub fn call(&self, call: &str) -> bool {
        match &self.expression {
            Some(e) => {
                e.is_match(call) || call.contains('/') && call.split('/').any(|p| e.is_match(p))
            }
            None => self.stars.call(call).is_some(),
        }
    }

    /// Whether a whole text, such as the number of a park, is meant.
    pub fn whole(&self, text: &str) -> bool {
        match &self.expression {
            Some(e) => e.is_match(text),
            None => self.stars.whole(text).is_some(),
        }
    }
}

impl PartialEq for Pattern {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text
    }
}

impl std::fmt::Debug for Pattern {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Pattern({:?})", self.text)
    }
}

/// The last line of an error says what is wrong, those before it draw where.
fn plain(error: &regex::Error) -> String {
    match error {
        regex::Error::CompiledTooBig(_) => "The regular expression is too large".into(),
        e => {
            let text = e.to_string();
            let last = text.lines().last().unwrap_or_default();
            let last = last.strip_prefix("error: ").unwrap_or(last);
            format!("The regular expression is wrong: {last}")
        }
    }
}

/// Whether a text is like a pattern in which stars stand for any letters. Capital and small ones are the same.
fn matches(pattern: &[u8], text: &[u8]) -> bool {
    // The last star, and how much of the text it covers so far.
    let mut star: Option<(usize, usize)> = None;
    let (mut p, mut t) = (0, 0);
    while t < text.len() {
        match pattern.get(p) {
            Some(b'*') => {
                star = Some((p, t));
                p += 1;
            }
            Some(c) if c.eq_ignore_ascii_case(&text[t]) => (p, t) = (p + 1, t + 1),
            _ => {
                let Some((at, covered)) = star else {
                    return false;
                };
                star = Some((at, covered + 1));
                (p, t) = (at + 1, covered + 1);
            }
        }
    }
    pattern[p..].iter().all(|c| *c == b'*')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Member, read_line};

    const NOW: f64 = 1_798_342_500.0;

    fn spot(rest: &str) -> Spot {
        read_line(&format!("DX de Q2XYZ-#: {rest} 0335Z"), NOW).unwrap()
    }

    fn place(country: &str, prefix: &str, continent: &str, cq: u8) -> Option<Place> {
        Some(Place {
            country: country.into(),
            prefix: prefix.into(),
            continent: continent.into(),
            cq,
            itu: 0,
        })
    }

    #[test]
    fn everything_has_to_fit() {
        let spot = Spot {
            doubtful: true,
            ..spot("14025.0 DL/Q1ABC cw up 2 oe/ti-001")
        };
        let facts = Facts {
            dx: place("Japan", "JA", "AS", 25),
            by: place("Austria", "OE", "EU", 15),
            new: Wants::default().with(Thing::Grid, Level::Band),
            members: Members::default().with(Member::Lotw),
            worked_here: true,
            ..Facts::default()
        };
        let fits = |filter: &Filter| filter.fits(&spot, &facts, NOW + 600.0);
        assert!(fits(&Filter::default()));
        let words = |all: &[&str]| all.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        type Change = fn(&mut Filter);
        let all = Filter {
            title: "Mine".into(),
            bands: vec![0, spot.band().unwrap()],
            low: Some(14.025e6),
            high: Some(14.025e6),
            kinds: vec![Kind::Voice, Kind::Morse],
            sources: vec![Source::Skimmer],
            programs: vec![Program::Sota],
            age: Some(600.0),
            text: " ti-00".into(),
            call: Pattern::read("q1*").unwrap(),
            words: words(&["qsx", "UP 2"]),
            most: Some(0),
            wants: Wants::default()
                .with(Thing::Grid, Level::Band)
                .with(Thing::Country, Level::Ever),
            not_worked_here: false,
            members: Members::default().with(Member::Lotw).with(Member::Eqsl),
            continents: words(&["EU", "as"]),
            countries: words(&["JA"]),
            by_continents: words(&["EU"]),
            by_countries: words(&["DL", "OE"]),
            by_cq: vec![14, 15],
            without: words(&["Q3*", "", "*"]),
            no_doubtful: false,
        };
        assert!(fits(&all));
        let changes: [Change; 21] = [
            |f| f.bands = vec![0],
            |f| f.low = Some(14.026e6),
            |f| f.high = Some(14.024e6),
            |f| f.kinds = vec![Kind::Voice],
            |f| f.sources = vec![Source::Pota],
            |f| f.programs = vec![Program::Pota],
            |f| f.age = Some(599.0),
            |f| f.text = "Q3".into(),
            |f| f.call = Pattern::read("Q3*").unwrap(),
            |f| f.words = vec!["U".into(), "ti-00".into(), "".into()],
            |f| f.wants = Wants::default().with(Thing::Grid, Level::Ever),
            |f| f.not_worked_here = true,
            |f| f.members = Members::default().with(Member::Skcc),
            |f| f.continents = vec!["EU".into()],
            |f| f.countries = vec!["DL".into()],
            |f| f.by_continents = vec!["AS".into()],
            |f| f.by_countries = vec!["JA".into()],
            |f| f.by_cq = vec![25],
            |f| f.without = vec!["q1ab*".into()],
            |f| f.without = vec!["Q2XYZ".into()],
            |f| f.no_doubtful = true,
        ];
        for (i, change) in changes.iter().enumerate() {
            let mut wrong = all.clone();
            change(&mut wrong);
            assert!(!fits(&wrong), "{i}");
        }
        // A place that is not known does not fit if one is asked for.
        assert!(!all.fits(&spot, &Facts::default(), NOW));
    }

    #[test]
    fn finds_a_country_too() {
        let facts = Facts {
            dx: place("Japan", "JA", "AS", 25),
            ..Facts::default()
        };
        let find = |text: &str| {
            let filter = Filter {
                text: text.into(),
                ..Filter::default()
            };
            filter.fits(&spot("14025.0 Q1ABC loud"), &facts, NOW)
        };
        assert!(find("jap") && find("LOU") && find("q2x"));
        assert!(!find("japans"));
    }

    #[test]
    fn ready_filters_pick_what_they_say() {
        let facts = Facts {
            new: Wants::default().with(Thing::Country, Level::Mode),
            ..Facts::default()
        };
        let which = |rest: &str, facts: &Facts| -> Vec<String> {
            let spot = spot(rest);
            let fit = ready().into_iter().filter(|f| f.fits(&spot, facts, NOW));
            fit.map(|f| f.title).collect()
        };
        let known = Facts::default();
        assert_eq!(
            which("14025.0 Q1ABC", &facts),
            ["All", "HF", "HF + 6 m", "CW", "New for the log"]
        );
        assert_eq!(
            which("14230.0 Q1ABC SSTV", &known),
            ["All", "HF", "HF + 6 m", "SSTV"]
        );
        assert_eq!(
            which("50313.0 Q1ABC FT8", &known),
            ["All", "HF + 6 m", "VHF", "Digital"]
        );
        assert_eq!(
            which("432200.0 Q1ABC SSB DE-0001", &known),
            ["All", "UHF", "Voice", "Parks and summits"]
        );
    }

    #[test]
    fn rings_for_what_was_waited_for() {
        let alarm = Alarm::read("q1abc, 3y* DE-0001; *,");
        let rings = |rest: &str| alarm.rings(&spot(rest)).map(str::to_string);
        assert_eq!(rings("14025.0 Q1ABC"), Some("Q1ABC".into()));
        assert_eq!(rings("14025.0 DL/Q1ABC/P"), Some("Q1ABC".into()));
        assert_eq!(rings("14025.0 3Y0Q"), Some("3Y*".into()));
        assert_eq!(rings("14025.0 Q3ABC pota de-0001"), Some("DE-0001".into()));
        assert_eq!(rings("14025.0 Q1ABCD"), None);
        assert!(Alarm::read(" * ,").is_empty());
    }

    #[test]
    fn a_pattern_can_be_an_expression() {
        let pattern = Pattern::read(" /^[2GM]Z.*/ ").unwrap();
        assert_eq!(pattern.text(), "/^[2GM]Z.*/");
        assert!(pattern.call("GZ1ABC") && pattern.call("mz1abc") && pattern.call("DL/2Z1ABC"));
        assert!(!pattern.call("QGZ1ABC") && !pattern.is_empty());
        assert!(Pattern::read("/^DE-00\\d+$/").unwrap().whole("DE-0001"));
        let stars = Pattern::read("Q1*, DL/Q3ABC").unwrap();
        assert!(stars.call("Q1ABC/P") && stars.call("DL/Q3ABC") && !stars.call("Q3ABC"));
        for nothing in ["", " , ", "*", "//"] {
            let pattern = Pattern::read(nothing).unwrap();
            assert!(pattern.is_empty() && !pattern.call("Q1ABC"), "{nothing}");
        }
        assert_ne!(stars, pattern);
    }

    #[test]
    fn says_what_is_wrong_with_an_expression() {
        let wrong = |text: &str| Pattern::read(text).unwrap_err();
        assert!(wrong("/^Q1").contains("ends with a slash"));
        assert!(wrong("/").contains("ends with a slash"));
        assert!(wrong("/[2G/").contains("unclosed character class"));
        assert!(wrong("/((a{100}){100}){100}/").contains("too large"));
        assert!(wrong(&format!("/{}/", "a".repeat(2000))).contains("too long"));
        assert!(!wrong(&format!("/{}/", "(".repeat(900))).is_empty());
    }

    #[test]
    fn an_expression_is_fast_enough() {
        let filter = Filter {
            call: Pattern::read("/^(Q[1-5]|3Y).*[A-C]$/").unwrap(),
            ..Filter::default()
        };
        let (spot, facts) = (spot("14025.0 Q1ABC"), Facts::default());
        let start = std::time::Instant::now();
        assert!((0..10_000).all(|_| filter.fits(&spot, &facts, NOW)));
        // It takes a few milliseconds; a busy machine gets much more.
        assert!(start.elapsed().as_secs_f64() < 2.0);
    }

    #[test]
    fn stars_stand_for_anything() {
        for (pattern, text, fits) in [
            ("A*C", "ABBC", true),
            ("A*C", "AC", true),
            ("*B*", "ABA", true),
            ("*AB", "AAAB", true),
            ("a*c", "ABC", true),
            ("A*C", "ABCB", false),
            ("AB", "ABC", false),
            ("", "", true),
        ] {
            assert_eq!(
                matches(pattern.as_bytes(), text.as_bytes()),
                fits,
                "{pattern}"
            );
        }
    }
}
