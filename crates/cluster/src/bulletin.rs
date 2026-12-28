// SPDX-License-Identifier: MPL-2.0

//! What a cluster tells besides spots: announcements, and how the sun and the magnetic field of the earth are.
//!
//! They arrive as they are sent, and as rows of a list if somebody asks for the last ones:
//!
//! ```text
//! To ALL de Q2XYZ: Net on 3650 tonight
//! WWV de Q2XYZ <18Z> :   SFI=88, A=5, K=1, No Storms -> No Storms
//! WCY de DK0WCY-1 <18> : K=2 expK=3 A=8 R=45 SFI=112 SA=qui GMF=qui Au=no
//! 27-Dec-2026   18    88   5   1 No Storms -> No Storms            <Q2XYZ>
//! 27-Dec-2026   18   112   8   2     3  45 qui qui     no       <DK0WCY-1>
//! ```

use crate::line::{clock, day, is_fresh, latest, word};

#[derive(Clone, PartialEq, Debug)]
pub struct Bulletin {
    pub time: f64,
    /// The callsign of whoever sent it.
    pub from: String,
    /// What is left to be shown as it is. The numbers are in `topic`.
    pub text: String,
    pub topic: Topic,
}

/// A number is `None` if the bulletin does not say it.
#[derive(Clone, PartialEq, Debug)]
pub enum Topic {
    /// To everybody, or to those that are named, such as ALL, LOCAL or a group. WX is the weather.
    Announcement { to: String },
    /// From the station WWV in Colorado.
    Wwv {
        sfi: Option<u16>,
        a: Option<u16>,
        k: Option<u16>,
    },
    /// From the beacon DK0WCY near Kiel.
    Wcy {
        k: Option<u16>,
        expected_k: Option<u16>,
        a: Option<u16>,
        /// Sunspots.
        r: Option<u16>,
        sfi: Option<u16>,
        /// How active the sun is, such as qui, eru or act.
        sa: String,
        /// How active the magnetic field of the earth is.
        gmf: String,
        aurora: String,
    },
    /// To this user alone.
    Talk,
}

impl Topic {
    pub fn label(&self) -> &'static str {
        match self {
            Topic::Announcement { .. } => "Announcement",
            Topic::Wwv { .. } => "WWV",
            Topic::Wcy { .. } => "WCY",
            Topic::Talk => "Talk",
        }
    }
}

/// Reads a line of a cluster. `now` is needed because a new bulletin only says the time of day.
pub fn read_bulletin(line: &str, now: f64) -> Option<Bulletin> {
    let line: String = line
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let line = line.trim();
    if is_fresh(line) {
        return None;
    }
    match dated(line) {
        Some((midnight, rest)) => row(midnight, rest),
        None => live(line, now),
    }
}

/// The date at the beginning, as the last midnight before it.
fn dated(line: &str) -> Option<(f64, &str)> {
    let (date, rest) = word(line)?;
    Some((day(date)?, rest))
}

fn row(midnight: f64, rest: &str) -> Option<Bulletin> {
    let (first, behind) = word(rest)?;
    if let Some(minutes) = clock(first) {
        let time = midnight + f64::from(minutes) * 60.0;
        return announcement(behind.trim(), time).or_else(|| pointed(behind, time));
    }
    let hour: u32 = first.parse().ok().filter(|h| *h < 24)?;
    let time = midnight + f64::from(hour) * 3600.0;
    let (body, from) = behind.trim().strip_suffix('>')?.rsplit_once('<')?;
    let words: Vec<&str> = body.split_whitespace().collect();
    let number = |i: usize| words.get(i).and_then(|w| w.parse::<u16>().ok());
    let (sfi, a, k) = (number(0)?, number(1)?, number(2)?);
    // Two more numbers are the expected K and the sunspots.
    let (topic, text) = match (number(3), number(4), words.len()) {
        (Some(expected), Some(r), 8..) => {
            let topic = Topic::Wcy {
                k: Some(k),
                expected_k: Some(expected),
                a: Some(a),
                r: Some(r),
                sfi: Some(sfi),
                sa: words[5].into(),
                gmf: words[6].into(),
                aurora: words[7..].join(" "),
            };
            (topic, String::new())
        }
        _ => {
            let topic = Topic::Wwv {
                sfi: Some(sfi),
                a: Some(a),
                k: Some(k),
            };
            (topic, words[3..].join(" "))
        }
    };
    Some(Bulletin {
        time,
        from: sender(from)?,
        text,
        topic,
    })
}

/// Q2XYZ -> ALL text
fn pointed(line: &str, time: f64) -> Option<Bulletin> {
    let (from, rest) = word(line)?;
    let (arrow, rest) = word(rest)?;
    let (to, text) = word(rest)?;
    (arrow == "->").then_some(())?;
    Some(Bulletin {
        time,
        from: sender(from)?,
        text: tidy(text),
        topic: Topic::Announcement {
            to: to.to_ascii_uppercase(),
        },
    })
}

fn live(line: &str, now: f64) -> Option<Bulletin> {
    if let Some(found) = announcement(line, now) {
        return Some(found);
    }
    let head = Head::read(line)?;
    let time = head.time(now);
    let whole = head.text;
    let from = sender(head.from)?;
    let (topic, text) = match head.to.to_ascii_uppercase().as_str() {
        "WWV" => wwv(whole)?,
        "WCY" => (wcy(whole)?, String::new()),
        "WX" => (Topic::Announcement { to: "WX".into() }, tidy(whole)),
        // The prompt of a node also begins with "Q1ABC de Q0NODE", but has no colon there.
        to if crate::is_call(to.split('-').next()?) => (Topic::Talk, tidy(whole)),
        _ => return None,
    };
    Some(Bulletin {
        time,
        from,
        text,
        topic,
    })
}

/// To ALL de Q2XYZ: text
fn announcement(line: &str, now: f64) -> Option<Bulletin> {
    let (to, rest) = word(line)?;
    if !to.eq_ignore_ascii_case("to") {
        return None;
    }
    let head = Head::read(rest)?;
    Some(Bulletin {
        time: head.time(now),
        from: sender(head.from)?,
        text: tidy(head.text),
        topic: Topic::Announcement {
            to: head.to.to_ascii_uppercase(),
        },
    })
}

/// ALL de Q2XYZ <1818Z> : text
struct Head<'a> {
    to: &'a str,
    from: &'a str,
    /// What is between < and >.
    stamp: &'a str,
    text: &'a str,
}

impl<'a> Head<'a> {
    fn read(line: &'a str) -> Option<Self> {
        let (to, rest) = word(line)?;
        let (de, rest) = word(rest)?;
        let (left, text) = rest.split_once(':')?;
        let (from, stamp) = left.split_once('<').unwrap_or((left, ">"));
        let stamp = stamp.trim().strip_suffix('>')?;
        de.eq_ignore_ascii_case("de").then_some(Self {
            to,
            from,
            stamp,
            text,
        })
    }

    fn time(&self, now: f64) -> f64 {
        let digits = self.stamp.trim().trim_end_matches(['Z', 'z']);
        let number: Option<u32> = digits.parse().ok();
        let minutes = match (digits.len(), number) {
            (1 | 2, Some(hour)) if hour < 24 => Some(hour * 60),
            (4, _) => clock(&format!("{digits}Z")),
            _ => None,
        };
        minutes.map_or(now, |m| latest(m, now))
    }
}

/// A callsign, or the name of a program that sends by itself.
fn sender(text: &str) -> Option<String> {
    let text = text.trim();
    let fits = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '/' | '#');
    ((2..=20).contains(&text.len()) && text.chars().all(fits)).then(|| text.to_ascii_uppercase())
}

fn tidy(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// SFI=88, A=5, K=1, No Storms -> No Storms
fn wwv(text: &str) -> Option<(Topic, String)> {
    let (values, rest) = values(text);
    let number = |name| number(&values, name);
    let topic = Topic::Wwv {
        sfi: number("SFI").or(number("SF")),
        a: number("A"),
        k: number("K"),
    };
    let nothing = Topic::Wwv {
        sfi: None,
        a: None,
        k: None,
    };
    (topic != nothing).then_some((topic, rest))
}

/// K=2 expK=3 A=8 R=45 SFI=112 SA=qui GMF=qui Au=no
fn wcy(text: &str) -> Option<Topic> {
    let (values, _) = values(text);
    let number = |name| number(&values, name);
    let word = |name: &str| {
        let found = values.iter().find(|v| v.0 == name);
        found.map(|v| v.1.clone()).unwrap_or_default()
    };
    (!values.is_empty()).then(|| Topic::Wcy {
        k: number("K"),
        expected_k: number("EXPK"),
        a: number("A"),
        r: number("R"),
        sfi: number("SFI"),
        sa: word("SA"),
        gmf: word("GMF"),
        aurora: word("AU"),
    })
}

fn number(values: &[(String, String)], name: &str) -> Option<u16> {
    values.iter().find(|v| v.0 == name)?.1.parse().ok()
}

/// All that has the form name=value, with the name in capitals, and the rest.
fn values(text: &str) -> (Vec<(String, String)>, String) {
    // Some write "SFI = 88".
    let mut text = tidy(text);
    while text.contains(" =") || text.contains("= ") {
        text = text.replace(" =", "=").replace("= ", "=");
    }
    let mut values = Vec::new();
    let mut rest = Vec::new();
    for word in text.split_whitespace() {
        // Both "A=5, K=1" and "A=5,K=1".
        for part in word.split_inclusive(',') {
            match part.trim_end_matches([',', ';']).split_once('=') {
                Some((name, value)) => values.push((name.to_ascii_uppercase(), value.into())),
                None => rest.push(part),
            }
        }
    }
    let rest = rest.join(" ");
    (values, rest.trim_matches([',', ' ']).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-12-27 18:20 UTC.
    const NOW: f64 = 1_798_395_600.0;
    const SIX: f64 = NOW - 1200.0;

    fn read(line: &str) -> Bulletin {
        read_bulletin(line, NOW).unwrap_or_else(|| panic!("{line}"))
    }

    #[test]
    fn reads_announcements() {
        let one = read("To ALL de Q2XYZ-2: Net on  3650: tonight\x07");
        assert_eq!((one.from.as_str(), one.time), ("Q2XYZ-2", NOW));
        assert_eq!(one.text, "Net on 3650: tonight");
        assert_eq!(one.topic, Topic::Announcement { to: "ALL".into() });
        let one = read("To LOCAL de Q2XYZ <1818Z> : hello");
        assert_eq!((one.text.as_str(), one.time), ("hello", NOW - 120.0));
        let one = read("26-Dec-2026 1820Z To ALL de Q2XYZ: hello");
        assert_eq!((one.text.as_str(), one.time), ("hello", NOW - 86_400.0));
        let one = read("26-Dec-2026 1820Z Q2XYZ -> ALL hello all");
        assert_eq!(
            (one.text.as_str(), one.from.as_str()),
            ("hello all", "Q2XYZ")
        );
        let one = read("WX de Q2XYZ <18Z> : rain");
        assert_eq!(one.topic, Topic::Announcement { to: "WX".into() });
        let one = read("Q1ABC de Q2XYZ: good evening");
        assert_eq!((one.topic, one.text), (Topic::Talk, "good evening".into()));
    }

    #[test]
    fn reads_wwv() {
        let topic = Topic::Wwv {
            sfi: Some(88),
            a: Some(5),
            k: Some(1),
        };
        for line in [
            "WWV de Q2XYZ <18Z> :   SFI=88, A=5, K=1, No Storms -> No Storms",
            "WWV de Q2XYZ <18> : SFI = 88 A = 5 K = 1 No Storms -> No Storms",
            "WWV de Q2XYZ <1800Z> : sfi=88,a=5,k=1,No Storms -> No Storms",
            "27-Dec-2026   18    88   5   1 No Storms -> No Storms      <Q2XYZ>",
        ] {
            let one = read(line);
            assert_eq!((one.time, one.from.as_str()), (SIX, "Q2XYZ"), "{line}");
            assert_eq!(one.text, "No Storms -> No Storms", "{line}");
            assert_eq!(one.topic, topic, "{line}");
        }
    }

    #[test]
    fn reads_wcy() {
        for line in [
            "WCY de DK0WCY-1 <18> : K=2 expK=3 A=8 R=45 SFI=112 SA=qui GMF=act Au=no",
            "27-Dec-2026   18   112   8   2     3  45 qui act     no      <DK0WCY-1>",
        ] {
            let one = read(line);
            assert_eq!((one.time, one.from.as_str()), (SIX, "DK0WCY-1"), "{line}");
            let topic = Topic::Wcy {
                k: Some(2),
                expected_k: Some(3),
                a: Some(8),
                r: Some(45),
                sfi: Some(112),
                sa: "qui".into(),
                gmf: "act".into(),
                aurora: "no".into(),
            };
            assert_eq!(one.topic, topic, "{line}");
        }
    }

    #[test]
    fn leaves_out_the_rest() {
        for line in [
            "",
            "To",
            "To ALL",
            "To ALL de Q2XYZ",
            "To use the filters: read the help",
            "DX de Q2XYZ: 14025.0 Q1ABC 0333Z",
            " 14025.0 Q1ABC 27-Dec-2026 0333Z x <Q2XYZ>",
            "Q1ABC de Q0NODE 27-Dec-2026 1813Z dxspider >",
            "WWV de Q2XYZ <18Z> : hello",
            "WWV de Q2XYZ <18Z : SFI=88",
            "Date        Hour   SFI   A   K Forecast          Logger",
            "27-Dec-2026",
            "27-Dec-2026 99 88 5 1 x <Q2XYZ>",
            "27-Dec-2026 18 88 <Q2XYZ>",
            "27-Dec-2026 18 ü ü ü <>",
        ] {
            assert_eq!(read_bulletin(line, NOW), None, "{line}");
        }
    }
}
