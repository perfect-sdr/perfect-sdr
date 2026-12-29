// SPDX-License-Identifier: MPL-2.0

//! Visitors choose which band a radio with several bands has, if the owner lets them.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;

use serde_json::{Value, json};

/// So long a chosen band stays at least, and so long a vote counts.
pub const HOLD: f64 = 300.0;

/// Who may change the band of a radio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// Only somebody who is the only listener of the radio.
    Alone,
    /// More than half of those who listen to the radio.
    Most,
}

impl Rule {
    pub fn read(word: &str) -> Result<Option<Self>, String> {
        match word {
            "" | "clock" => Ok(None),
            "alone" => Ok(Some(Self::Alone)),
            "most" => Ok(Some(Self::Most)),
            other => Err(format!(
                "choose = \"{other}\" is unknown, it is \"alone\", \"most\" or \"clock\""
            )),
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Self::Alone => "alone",
            Self::Most => "most",
        }
    }
}

/// What visitors have made of one radio.
#[derive(Default)]
struct Chosen {
    /// The band, since when, and which one the clock had then.
    band: Option<(usize, f64, usize)>,
    /// Who wants which band, and since when.
    votes: HashMap<IpAddr, (usize, f64)>,
}

/// The bands that visitors have chosen, for each radio by its name.
#[derive(Default)]
pub struct Choices {
    radios: Mutex<HashMap<String, Chosen>>,
}

impl Choices {
    fn radios(&self) -> std::sync::MutexGuard<'_, HashMap<String, Chosen>> {
        self.radios.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The band the radio has: what visitors chose, or `clock`. A choice ends when the clock changes the band, and when
    /// nobody has listened any more after its time.
    pub fn active(&self, radio: &str, clock: usize, listeners: usize, now: f64) -> usize {
        let mut radios = self.radios();
        let Some(chosen) = radios.get_mut(radio) else {
            return clock;
        };
        match chosen.band {
            Some((_, _, then)) if then != clock => chosen.band = None,
            Some((_, since, _)) if listeners == 0 && now >= since + HOLD => chosen.band = None,
            _ => {}
        }
        chosen.band.map_or(clock, |b| b.0)
    }

    /// Until when the band of this radio stays, if visitors chose it.
    pub fn held(&self, radio: &str, now: f64) -> Option<f64> {
        let (_, since, _) = self.radios().get(radio)?.band?;
        Some(since + HOLD).filter(|until| *until > now)
    }

    /// Somebody wants the band `to`, while the radio has `active` and the clock would have `clock`. Says what came of it.
    pub fn wish(
        &self,
        rule: Rule,
        radio: &str,
        (to, active, clock): (usize, usize, usize),
        who: IpAddr,
        listeners: usize,
        now: f64,
    ) -> Value {
        let mut radios = self.radios();
        let chosen = radios.entry(radio.to_string()).or_default();
        if to == active {
            return json!({"moved": false, "why": "there"});
        }
        let until = chosen.band.map(|b| b.1 + HOLD).filter(|until| *until > now);
        if let Some(until) = until {
            return json!({"moved": false, "why": "held", "until": until.round()});
        }
        let wins = match rule {
            Rule::Alone => listeners <= 1,
            Rule::Most => {
                chosen.votes.retain(|_, vote| vote.1 + HOLD > now);
                chosen.votes.insert(who, (to, now));
                let votes = chosen.votes.values().filter(|v| v.0 == to).count();
                if votes * 2 <= listeners {
                    let needed = listeners / 2 + 1;
                    return json!({"moved": false, "why": "votes", "votes": votes, "needed": needed});
                }
                true
            }
        };
        if !wins {
            return json!({"moved": false, "why": "others", "listeners": listeners});
        }
        chosen.votes.clear();
        chosen.band = Some((to, now, clock));
        json!({"moved": true, "until": (now + HOLD).round()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn who(last: u8) -> IpAddr {
        IpAddr::from([192, 0, 2, last])
    }

    #[test]
    fn somebody_alone_chooses_and_the_band_stays_a_while() {
        let choices = Choices::default();
        assert_eq!(choices.active("", 0, 1, 0.0), 0);
        let told = choices.wish(Rule::Alone, "", (1, 0, 0), who(1), 2, 10.0);
        assert_eq!(told["why"], "others", "{told}");
        let told = choices.wish(Rule::Alone, "", (1, 0, 0), who(1), 1, 10.0);
        assert_eq!(told["moved"], true, "{told}");
        assert_eq!(choices.active("", 0, 1, 11.0), 1);
        assert_eq!(choices.held("", 11.0), Some(310.0));
        // Not back at once, also by the one who chose.
        let told = choices.wish(Rule::Alone, "", (0, 1, 0), who(1), 1, 20.0);
        assert_eq!(
            (&told["why"], &told["until"]),
            (&json!("held"), &json!(310.0))
        );
        // While somebody listens it stays, and after that the clock has the radio again.
        assert_eq!(choices.active("", 0, 1, 900.0), 1);
        assert_eq!(choices.held("", 900.0), None);
        assert_eq!(choices.active("", 0, 0, 900.0), 0);
        assert_eq!(choices.active("", 0, 1, 901.0), 0);
        // Other radios have their own.
        assert_eq!(choices.active("second", 3, 1, 11.0), 3);
    }

    #[test]
    fn most_of_those_who_listen_choose() {
        let choices = Choices::default();
        let wish = |last: u8, now: f64| choices.wish(Rule::Most, "", (1, 0, 0), who(last), 4, now);
        let told = wish(1, 0.0);
        assert_eq!((&told["votes"], &told["needed"]), (&json!(1), &json!(3)));
        // The same one again is no second vote.
        assert_eq!(wish(1, 1.0)["votes"], 1);
        assert_eq!(wish(2, 2.0)["votes"], 2);
        assert_eq!(wish(3, 3.0)["moved"], true);
        assert_eq!(choices.active("", 0, 4, 4.0), 1);
        // The clock goes first: when it changes the band, the choice is over.
        assert_eq!(choices.active("", 2, 4, 5.0), 2);
        // Old votes do not count.
        let other = Choices::default();
        let wish = |last: u8, now: f64| other.wish(Rule::Most, "", (1, 0, 0), who(last), 3, now);
        assert_eq!(wish(1, 0.0)["votes"], 1);
        assert_eq!(wish(2, 400.0)["votes"], 1);
    }

    #[test]
    fn reads_the_rule() {
        assert_eq!(Rule::read("most"), Ok(Some(Rule::Most)));
        assert_eq!(Rule::read("clock"), Ok(None));
        assert!(Rule::read("all").is_err());
        assert_eq!(Rule::Alone.word(), "alone");
    }
}
