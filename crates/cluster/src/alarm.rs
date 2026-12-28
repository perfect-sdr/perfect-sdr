// SPDX-License-Identifier: MPL-2.0

//! Alarms: which spots somebody wants to be told about, and how.

use crate::order::Titled;
use crate::{Facts, Filter, Kind, Level, Members, Pattern, Source, Spot, Thing, Wants};

/// The time in seconds in which a new rule does not ring again for the same reason.
pub const EVERY: f64 = 1800.0;

/// What happens when an alarm rings. The app does it.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Ways {
    /// A message of the system.
    pub notify: bool,
    /// The name of a sound.
    pub sound: Option<String>,
    pub speak: bool,
    pub mail: bool,
    /// A lamp on the desk.
    pub light: bool,
    /// Tells other programs on the network.
    pub network: bool,
}

/// One alarm. It rings for a station that is meant by `calls`, `countries` or `wants`, whichever comes first, if
/// everything else fits as well. If none of the three is chosen, it never rings.
#[derive(Clone, PartialEq, Debug)]
pub struct Rule {
    pub title: String,
    pub on: bool,
    /// Callsigns, and also the numbers of parks, summits and islands.
    pub calls: Pattern,
    /// The main prefixes of countries, as in [`crate::Place`].
    pub countries: Vec<String>,
    pub wants: Wants,
    /// Only stations that are a member of one of these.
    pub members: Members,
    /// The title of a filter that has to let the spot through, or empty. If there is no such filter, the alarm does
    /// not ring.
    pub filter: String,
    /// It does not ring again for the same reason before this time, in seconds.
    pub every: f64,
    /// Not for a station that is in the logbook on this band and in this kind of mode.
    pub not_in_log: bool,
    /// A note for the user.
    pub comment: String,
    pub ways: Ways,
}

impl Default for Rule {
    fn default() -> Self {
        Self {
            title: String::new(),
            on: true,
            calls: Pattern::default(),
            countries: Vec::new(),
            wants: Wants::default(),
            members: Members::default(),
            filter: String::new(),
            every: EVERY,
            not_in_log: false,
            comment: String::new(),
            ways: Ways {
                notify: true,
                ..Ways::default()
            },
        }
    }
}

impl Titled for Rule {
    fn title(&self) -> &str {
        &self.title
    }

    fn set_title(&mut self, title: String) {
        self.title = title;
    }
}

/// Why an alarm rings.
struct Reason {
    /// Ringing for the same key again would be a repetition.
    key: String,
    text: String,
}

impl Rule {
    /// Whether nothing is chosen that it could ring for.
    pub fn is_empty(&self) -> bool {
        self.calls.is_empty() && self.countries.is_empty() && self.wants.is_empty()
    }

    fn reasons(&self, spot: &Spot, facts: &Facts, filters: &[Filter], now: f64) -> Vec<Reason> {
        let filtered = || match self.filter.as_str() {
            "" => true,
            title => (filters.iter().find(|f| f.title == title))
                .is_some_and(|f| f.fits(spot, facts, now)),
        };
        let fits = self.on
            && spot.source != Source::Own
            && (self.members.is_empty() || self.members.meets(facts.members))
            && !(self.not_in_log && facts.worked_here);
        let mut reasons = Vec::new();
        if fits && !self.is_empty() && filtered() {
            reasons.extend(self.named(spot));
            reasons.extend(self.of_country(spot, facts));
            let news = |thing| news(thing, self.wants, spot, facts);
            reasons.extend(Thing::ALL.into_iter().filter_map(news));
        }
        reasons
    }

    fn named(&self, spot: &Spot) -> Option<Reason> {
        if self.calls.is_empty() {
            return None;
        }
        let reference = spot.reference.as_ref().map(|r| &r.1);
        let reference = reference.filter(|r| self.calls.whole(r));
        let (name, text) = if self.calls.call(&spot.call) {
            (&spot.call, spot.call.clone())
        } else {
            let reference = reference?;
            (reference, format!("{} at {reference}", spot.call))
        };
        Some(Reason {
            key: format!("{name} on {}", spot.band_name()),
            text,
        })
    }

    fn of_country(&self, spot: &Spot, facts: &Facts) -> Option<Reason> {
        let place = facts.dx.as_ref()?;
        let mut countries = self.countries.iter();
        countries.find(|c| c.eq_ignore_ascii_case(&place.prefix))?;
        Some(Reason {
            key: format!("From {}", place.prefix),
            text: format!("{} in {}", spot.call, place.country),
        })
    }
}

/// What is new of a kind of thing. Only the best of it counts: a new country is also new on the band.
fn news(thing: Thing, wants: Wants, spot: &Spot, facts: &Facts) -> Option<Reason> {
    let both = |l: &Level| wants.has(thing, *l) && facts.new.has(thing, *l);
    let level = Level::ALL.into_iter().find(both)?;
    let name = name(thing, spot, facts);
    let (key, text) = match level {
        Level::Ever => (String::new(), format!("New {name}")),
        Level::Band => (
            format!(" on {}", spot.band_name()),
            format!("New on {}: {name}", spot.band_name()),
        ),
        Level::Mode => {
            let kind = spot.kind().map_or("this mode", Kind::label);
            (format!(" in {kind}"), format!("New in {kind}: {name}"))
        }
    };
    Some(Reason {
        key: format!("New {name}{key}"),
        text,
    })
}

/// Such as "country Japan". If the app does not know the name, the callsign stands for it.
fn name(thing: Thing, spot: &Spot, facts: &Facts) -> String {
    let place = facts.dx.as_ref();
    let zone = |zone: Option<u8>| zone.filter(|z| *z > 0).map(|z| z.to_string());
    let text = |text: &str| (!text.is_empty()).then(|| text.to_string());
    let (what, which) = match thing {
        Thing::Country => ("country", place.and_then(|p| text(&p.country))),
        Thing::State => ("state", text(&facts.state)),
        Thing::County => ("county", text(&facts.county)),
        Thing::Continent => ("continent", place.and_then(|p| text(&p.continent))),
        Thing::CqZone => ("CQ zone", zone(place.map(|p| p.cq))),
        Thing::ItuZone => ("ITU zone", zone(place.map(|p| p.itu))),
        Thing::Grid => ("grid", spot.grid.get(..4).map(str::to_uppercase)),
        Thing::Prefix => ("prefix", text(&facts.wpx)),
        Thing::Reference => ("reference", spot.reference.as_ref().map(|r| r.1.clone())),
    };
    match which {
        Some(which) => format!("{what} {which}"),
        None => format!("{what} of {}", spot.call),
    }
}

/// An alarm that rings.
#[derive(Clone, PartialEq, Debug)]
pub struct Rung {
    /// The position in [`Rules::all`].
    pub rule: usize,
    pub title: String,
    /// In plain English, such as "New country Japan" or "Q1ABC".
    pub why: String,
}

/// All alarms, and when they rang.
#[derive(Clone, Default, Debug)]
pub struct Rules {
    pub all: Vec<Rule>,
    /// Nothing rings while this is on.
    pub silent: bool,
    /// Nothing rings before this time.
    pub silent_until: Option<f64>,
    /// The title of the alarm, the reason and the time.
    rung: Vec<(String, String, f64)>,
}

impl Rules {
    pub fn new(all: Vec<Rule>) -> Self {
        Self {
            all,
            ..Self::default()
        }
    }

    pub fn is_silent(&self, now: f64) -> bool {
        self.silent || self.silent_until.is_some_and(|until| now < until)
    }

    /// How many can ring.
    pub fn active(&self) -> usize {
        self.all.iter().filter(|r| r.on && !r.is_empty()).count()
    }

    /// The alarms that ring for a spot now. Each rings once in its time for the same reason: for a callsign or a park on
    /// a band, for a country, or for something that is new for the logbook. What comes while they are silent can ring
    /// later.
    pub fn rings(&mut self, spot: &Spot, facts: &Facts, filters: &[Filter], now: f64) -> Vec<Rung> {
        if self.is_silent(now) {
            return Vec::new();
        }
        let longest = self.all.iter().map(|r| r.every).fold(EVERY, f64::max);
        self.rung.retain(|r| now - r.2 < longest);
        let mut rings = Vec::new();
        for (i, rule) in self.all.iter().enumerate() {
            let reasons = rule.reasons(spot, facts, filters, now);
            let quiet = |reason: &Reason| {
                let same = |r: &&(String, String, f64)| r.0 == rule.title && r.1 == reason.key;
                self.rung
                    .iter()
                    .filter(same)
                    .any(|r| now - r.2 < rule.every)
            };
            let fresh: Vec<Reason> = reasons.into_iter().filter(|r| !quiet(r)).collect();
            let Some(first) = fresh.first() else { continue };
            rings.push(Rung {
                rule: i,
                title: rule.title.clone(),
                why: first.text.clone(),
            });
            // One message tells about the station, whatever else it would ring for.
            let noted = fresh.into_iter().map(|r| (rule.title.clone(), r.key, now));
            self.rung.extend(noted);
        }
        rings
    }

    /// The alarms that would ring for a spot, whether they are silent or rang just now. Nothing is noted.
    pub fn test(&self, spot: &Spot, facts: &Facts, filters: &[Filter], now: f64) -> Vec<Rung> {
        let rules = self.all.iter().enumerate();
        rules
            .filter_map(|(i, rule)| {
                let first = rule.reasons(spot, facts, filters, now).into_iter().next()?;
                Some(Rung {
                    rule: i,
                    title: rule.title.clone(),
                    why: first.text,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Member, Place, read_line};

    const NOW: f64 = 1_798_342_500.0;

    fn spot(rest: &str) -> Spot {
        read_line(&format!("DX de Q2XYZ: {rest} 0335Z"), NOW).unwrap()
    }

    fn calls(title: &str, calls: &str) -> Rule {
        Rule {
            title: title.into(),
            calls: Pattern::read(calls).unwrap(),
            ..Rule::default()
        }
    }

    fn wants(all: &[(Thing, Level)]) -> Rule {
        let wants = all
            .iter()
            .fold(Wants::default(), |w, (t, l)| w.with(*t, *l));
        Rule {
            title: "New".into(),
            wants,
            ..Rule::default()
        }
    }

    /// From Japan, where these are new.
    fn japan(new: &[(Thing, Level)]) -> Facts {
        Facts {
            dx: Some(Place {
                country: "Japan".into(),
                prefix: "JA".into(),
                continent: "AS".into(),
                cq: 25,
                itu: 45,
            }),
            new: wants(new).wants,
            ..Facts::default()
        }
    }

    fn whys(rung: Vec<Rung>) -> Vec<String> {
        rung.into_iter().map(|r| r.why).collect()
    }

    #[test]
    fn rings_once_for_a_band() {
        let mut rules = Rules::new(vec![calls("One", "Q1*, DE-0001")]);
        let mut rings = |rest: &str, later: f64| {
            whys(rules.rings(&spot(rest), &Facts::default(), &[], NOW + later))
        };
        assert_eq!(rings("14025.0 Q1ABC", 0.0), ["Q1ABC"]);
        assert!(rings("14040.0 Q1ABC", 60.0).is_empty());
        assert_eq!(rings("7010.0 Q1ABC", 60.0), ["Q1ABC"]);
        assert!(rings("7010.0 Q3ABC", 60.0).is_empty());
        assert_eq!(rings("14040.0 Q1ABC", 1900.0), ["Q1ABC"]);
        assert_eq!(rings("14040.0 Q3ABC DE-0001", 0.0), ["Q3ABC at DE-0001"]);
        assert!(rings("14050.0 Q4ABC DE-0001", 0.0).is_empty());
    }

    #[test]
    fn rings_once_for_what_is_new() {
        use {Level::*, Thing::*};
        let mut rules = Rules::new(vec![wants(&[
            (Country, Ever),
            (Country, Band),
            (Country, Mode),
            (CqZone, Ever),
        ])]);
        let mut rings = |rest: &str, new: &[(Thing, Level)]| {
            whys(rules.rings(&spot(rest), &japan(new), &[], NOW))
        };
        assert!(rings("14025.0 Q1ABC", &[]).is_empty());
        assert!(rings("14025.0 Q1ABC", &[(Continent, Ever)]).is_empty());
        let all = [(Country, Ever), (Country, Band), (Country, Mode)];
        assert_eq!(rings("14025.0 Q1ABC", &all), ["New country Japan"]);
        // Somebody else of the country, also on another band.
        assert!(rings("7025.0 Q3ABC", &all).is_empty());
        let band = [(Country, Band)];
        assert_eq!(rings("7025.0 Q3ABC", &band), ["New on 40 m: country Japan"]);
        assert!(rings("7025.0 Q4ABC", &band).is_empty());
        let mode = [(Country, Mode)];
        assert_eq!(rings("7025.0 Q4ABC", &mode), ["New in CW: country Japan"]);
        assert_eq!(rings("7025.0 Q4ABC", &[(CqZone, Ever)]), ["New CQ zone 25"]);
    }

    #[test]
    fn names_what_is_new() {
        let spot = Spot {
            grid: "jo40ab".into(),
            ..spot("14025.0 Q1ABC DE-0001")
        };
        let facts = Facts {
            state: "NY".into(),
            wpx: "Q1".into(),
            ..japan(&[])
        };
        let names = Thing::ALL.map(|t| name(t, &spot, &facts));
        assert_eq!(
            names,
            [
                "country Japan",
                "state NY",
                "county of Q1ABC",
                "continent AS",
                "CQ zone 25",
                "ITU zone 45",
                "grid JO40",
                "prefix Q1",
                "reference DE-0001"
            ]
        );
    }

    #[test]
    fn everything_else_has_to_fit() {
        let filter = Filter {
            title: "20 m".into(),
            low: Some(14e6),
            high: Some(14.35e6),
            ..Filter::default()
        };
        let good = Rule {
            countries: vec!["ja".into()],
            members: Members::default().with(Member::Lotw),
            filter: "20 m".into(),
            not_in_log: true,
            ..calls("One", "")
        };
        let facts = Facts {
            members: Members::default().with(Member::Lotw),
            ..japan(&[])
        };
        let test = |rule: &Rule, rest: &str, facts: &Facts| {
            let rules = Rules::new(vec![rule.clone()]);
            whys(rules.test(&spot(rest), facts, std::slice::from_ref(&filter), NOW))
        };
        assert_eq!(test(&good, "14025.0 Q1ABC", &facts), ["Q1ABC in Japan"]);
        assert!(test(&good, "7025.0 Q1ABC", &facts).is_empty());
        assert!(test(&good, "14025.0 Q1ABC", &japan(&[])).is_empty());
        let worked = Facts {
            worked_here: true,
            ..facts.clone()
        };
        assert!(test(&good, "14025.0 Q1ABC", &worked).is_empty());
        type Change = fn(&mut Rule);
        let changes: [Change; 3] = [
            |r| r.on = false,
            |r| r.filter = "Gone".into(),
            |r| r.countries.clear(),
        ];
        for change in changes {
            let mut rule = good.clone();
            change(&mut rule);
            assert!(test(&rule, "14025.0 Q1ABC", &facts).is_empty());
        }
        let own = Spot {
            source: Source::Own,
            ..spot("14025.0 Q1ABC")
        };
        let rules = Rules::new(vec![calls("One", "Q1*")]);
        assert!(rules.test(&own, &facts, &[], NOW).is_empty());
    }

    #[test]
    fn can_be_silent() {
        let mut rules = Rules::new(vec![
            calls("One", "Q1*"),
            calls("Two", "/^Q1/"),
            Rule::default(),
        ]);
        assert_eq!(rules.active(), 2);
        let (spot, facts) = (spot("14025.0 Q1ABC"), Facts::default());
        rules.silent = true;
        assert!(rules.rings(&spot, &facts, &[], NOW).is_empty());
        rules.silent = false;
        rules.silent_until = Some(NOW + 60.0);
        assert!(rules.rings(&spot, &facts, &[], NOW).is_empty());
        assert_eq!(rules.test(&spot, &facts, &[], NOW).len(), 2);
        // Nothing was noted meanwhile, and every alarm rings for itself.
        let rung = rules.rings(&spot, &facts, &[], NOW + 60.0);
        let all: Vec<_> = rung.iter().map(|r| (r.rule, &*r.title)).collect();
        assert_eq!(all, [(0, "One"), (1, "Two")]);
        assert!(rules.rings(&spot, &facts, &[], NOW + 61.0).is_empty());
    }

    #[test]
    fn each_has_its_own_time() {
        let mut rules = Rules::new(vec![calls("Slow", "Q1*"), calls("Fast", "Q1*")]);
        rules.all[0].every = 7200.0;
        rules.all[1].every = 60.0;
        let mut rings = |later: f64| {
            let rung = rules.rings(&spot("14025.0 Q1ABC"), &Facts::default(), &[], NOW + later);
            rung.into_iter().map(|r| r.rule).collect::<Vec<_>>()
        };
        assert_eq!(rings(0.0), [0, 1]);
        assert!(rings(59.0).is_empty());
        assert_eq!(rings(7100.0), [1]);
        assert_eq!(rings(7200.0), [0, 1]);
    }
}
