// SPDX-License-Identifier: MPL-2.0

//! What the sun and the magnetic field of the earth do, from the files of NOAA's Space Weather Prediction Center.

use serde_json::Value;

/// How disturbed the magnetic field is, 0 to 9, over three hours.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Kp {
    /// When the three hours begin.
    pub time: f64,
    pub value: f64,
    /// Not measured, but expected.
    pub forecast: bool,
}

/// The sun on one day.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sun {
    /// Start of the day.
    pub time: f64,
    /// Its radio noise at 10.7 cm. The more, the better the high bands.
    pub flux: Option<f64>,
    pub spots: Option<f64>,
    /// Area of all spots, in millionths of the visible half.
    pub area: Option<f64>,
    /// Groups of spots that were not there the day before.
    pub regions: Option<f64>,
}

/// The magnetic field of the whole earth on one day.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Field {
    pub time: f64,
    /// The A index: the whole day in one number, 0 to 400. That of today is an estimate.
    pub a: Option<f64>,
    /// Kp of every three hours.
    pub kp: [Option<f64>; 8],
}

/// What the sun blows towards the earth.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Wind {
    /// km/s
    pub speed: Option<f64>,
    /// Strength of its magnetic field in nT.
    pub strength: Option<f64>,
    /// Its part from south to north. Far below zero it opens the field of the earth, and storms begin.
    pub north: Option<f64>,
}

/// NOAA's scales for disturbances, 0 (none) to 5.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Scales {
    /// Radio blackouts on the day side, from X-ray flares.
    pub blackout: u8,
    /// Particles from the sun that close the ways over the poles.
    pub radiation: u8,
    /// Storms in the magnetic field.
    pub storm: u8,
}

/// Seconds since 1970 at the start of a day.
pub(crate) fn day(year: i64, month: i64, day: i64) -> f64 {
    // Years that start in March put the leap day at the end.
    let (year, month) = if month > 2 {
        (year, month - 3)
    } else {
        (year - 1, month + 9)
    };
    let days = 365 * year + year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400);
    (days + (153 * month + 2) / 5 + day - 1 - 719_468) as f64 * 86_400.0
}

/// A time such as 2026-12-16T03:00:00.
pub(crate) fn moment(text: &str) -> Option<f64> {
    let (date, clock) = text.split_once(['T', ' '])?;
    let mut date = date.splitn(3, '-').map(|n| n.parse::<i64>().ok());
    let start = day(date.next()??, date.next()??, date.next()??);
    let mut clock = clock.split(':').map(|n| n.parse::<f64>().ok());
    Some(start + clock.next()?? * 3600.0 + clock.next()?? * 60.0)
}

/// Reads `noaa-planetary-k-index-forecast.json`: measured values and the forecast, the oldest first.
pub fn read_kp(json: &str) -> Vec<Kp> {
    let entries: Vec<Value> = serde_json::from_str(json).unwrap_or_default();
    let mut found: Vec<Kp> = entries
        .iter()
        .filter_map(|e| {
            Some(Kp {
                time: moment(e.get("time_tag")?.as_str()?)?,
                value: e.get("kp")?.as_f64().filter(|k| (0.0..=9.0).contains(k))?,
                forecast: e.get("observed")?.as_str()? == "predicted",
            })
        })
        .collect();
    found.sort_by(|a, b| a.time.total_cmp(&b.time));
    found
}

/// The value for the three hours of this time, or else the last one that was measured. NOAA publishes it when the three
/// hours are over, and the forecast begins with the next day.
pub fn kp_at(all: &[Kp], time: f64) -> Option<&Kp> {
    let within = |hours: f64| move |k: &&Kp| (k.time..k.time + hours * 3600.0).contains(&time);
    let last = || all.iter().rev().filter(|k| !k.forecast).find(within(9.0));
    all.iter().find(within(3.0)).or_else(last)
}

/// Reads the present values from `noaa-scales.json`.
pub fn read_scales(json: &str) -> Option<Scales> {
    let all: Value = serde_json::from_str(json).ok()?;
    let now = all.get("0")?;
    let scale = |name: &str| {
        let text = now.get(name)?.get("Scale")?.as_str()?;
        text.parse().ok().filter(|s| *s <= 5)
    };
    Some(Scales {
        blackout: scale("R")?,
        radiation: scale("S")?,
        storm: scale("G")?,
    })
}

/// Reads `daily-solar-indices.txt`, the oldest day first. Missing values are negative there.
pub fn read_sun(text: &str) -> Vec<Sun> {
    text.lines()
        .filter(|line| !line.starts_with(['#', ':']))
        .filter_map(|line| {
            let mut cells = line.split_whitespace();
            let mut number = || cells.next()?.parse::<f64>().ok();
            let time = day(number()? as i64, number()? as i64, number()? as i64);
            Some(Sun {
                time,
                flux: number().filter(|f| *f > 0.0),
                spots: number().filter(|s| *s >= 0.0),
                area: number().filter(|a| *a >= 0.0),
                regions: number().filter(|n| *n >= 0.0),
            })
        })
        .collect()
}

/// Reads `daily-geomagnetic-indices.txt`, the oldest day first.
pub fn read_field(text: &str) -> Vec<Field> {
    text.lines()
        .filter(|line| !line.starts_with(['#', ':']))
        .filter_map(|line| {
            let cells: Vec<&str> = line.split_whitespace().collect();
            let number = |i: usize| cells.get(i)?.parse::<i64>().ok();
            let time = day(number(0)?, number(1)?, number(2)?);
            // Those of the whole earth are the last nine. In front of them, missing ones have no space between them.
            let last = cells.get(3..)?.last_chunk::<9>()?;
            let known = |text: &str| text.parse::<f64>().ok().filter(|v| *v >= 0.0);
            Some(Field {
                time,
                a: known(last[0]),
                kp: std::array::from_fn(|i| known(last[i + 1]).filter(|k| *k <= 9.0)),
            })
        })
        .collect()
}

/// Reads `solar-wind-speed.json` and `solar-wind-mag-field.json`.
pub fn read_wind(speed: &str, field: &str) -> Wind {
    let value = |json: &str, name: &str| {
        let all: Value = serde_json::from_str(json).ok()?;
        // Older versions of the files had texts instead of numbers.
        let value = all.get(0)?.get(name)?;
        value.as_f64().or_else(|| value.as_str()?.parse().ok())
    };
    Wind {
        speed: value(speed, "proton_speed").filter(|v| *v > 0.0),
        strength: value(field, "bt").filter(|v| *v >= 0.0),
        north: value(field, "bz_gsm").filter(|v| v.abs() < 900.0),
    }
}

/// What a Kp value means.
pub fn field(kp: f64) -> &'static str {
    match kp {
        k if k < 2.5 => "Quiet",
        k if k < 3.5 => "Unsettled",
        k if k < 4.5 => "Active",
        k if k < 6.5 => "Storm",
        _ => "Strong storm",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: f64 = 1_798_070_400.0; // 24 December 2026

    #[test]
    fn reads_the_magnetic_field() {
        let json = r#"[{"time_tag":"2026-12-24T03:00:00","kp":5.00,"observed":"predicted","noaa_scale":"G1"},
            {"time_tag":"2026-12-24T00:00:00","kp":3.67,"observed":"estimated","noaa_scale":null},
            {"time_tag":"2026-12-23T21:00:00","kp":4.67,"observed":"observed","noaa_scale":"G1"},
            {"time_tag":"2026-12-23T18:00:00","kp":-1.0,"observed":"observed","noaa_scale":null}]"#;
        let kp = read_kp(json);
        assert_eq!(kp.len(), 3);
        assert_eq!(
            kp[1],
            Kp {
                time: DAY,
                value: 3.67,
                forecast: false
            }
        );
        assert!(kp[2].forecast);
        assert_eq!(kp_at(&kp, DAY + 3.5 * 3600.0), Some(&kp[2]));
        // Nothing is known for that time, so the last one that was measured counts for a while.
        assert_eq!(kp_at(&kp, DAY + 7.0 * 3600.0), Some(&kp[1]));
        assert_eq!(kp_at(&kp, DAY + 12.0 * 3600.0), None);
        assert!(read_kp("<html>").is_empty());
    }

    #[test]
    fn reads_the_scales() {
        let json = r#"{"0":{"DateStamp":"2026-12-23","TimeStamp":"22:13:00",
            "R":{"Scale":"1","Text":"minor","MinorProb":null,"MajorProb":null},
            "S":{"Scale":"0","Text":"none","Prob":null},"G":{"Scale":"2","Text":"moderate"}},
            "1":{"R":{"Scale":null}}}"#;
        let expected = Scales {
            blackout: 1,
            radiation: 0,
            storm: 2,
        };
        assert_eq!(read_scales(json), Some(expected));
        assert_eq!(read_scales("{}"), None);
    }

    #[test]
    fn reads_the_sun() {
        let text = ":Product: Daily Solar Data            DSD.txt\n#  comment\n#----\n\
            2026 12 22   -999     41      170      1    -999      *   0  0  0  0  0  0  0\n\
            2026 12 23   88     36      170      1    -999      *   0  0  0  0  0  0  0\n";
        let sun = read_sun(text);
        assert_eq!(sun.len(), 2);
        assert_eq!((sun[0].flux, sun[0].spots), (None, Some(41.0)));
        assert_eq!((sun[1].time, sun[1].flux), (DAY - 86_400.0, Some(88.0)));
        assert_eq!((sun[1].area, sun[1].regions), (Some(170.0), Some(1.0)));
    }

    #[test]
    fn reads_the_days_of_the_magnetic_field() {
        let text = ":Product: Daily Geomagnetic Data\n#  Date        A     K-indices\n\
            2026 12 23     8  2 2 3 2 2 2 2 2    20  2 2 4 5 5 3 1 2    14   3.33  2.67  3.33  2.33  3.00  2.67  2.33  3.00\n\
            2026 12 24    -1  1 2 1 1 1 1-1-1    -1  0 0 1 4 3 1-1-1     5   1.33  1.33  1.33  1.33  1.00  1.00 -1.00 -1.00\n";
        let days = read_field(text);
        assert_eq!(days.len(), 2);
        assert_eq!((days[0].a, days[0].kp[7]), (Some(14.0), Some(3.0)));
        assert_eq!((days[1].time, days[1].a), (DAY, Some(5.0)));
        assert_eq!((days[1].kp[5], days[1].kp[6]), (Some(1.0), None));
    }

    #[test]
    fn reads_the_wind_of_the_sun() {
        let speed = r#"[{"proton_speed": 406, "time_tag": "2026-12-27T18:28:00Z"}]"#;
        let field = r#"[{"bt": 4, "bz_gsm": -2, "time_tag": "2026-12-27T18:28:00Z"}]"#;
        let wind = read_wind(speed, field);
        assert_eq!(wind.speed, Some(406.0));
        assert_eq!((wind.strength, wind.north), (Some(4.0), Some(-2.0)));
        assert_eq!(read_wind("", "[]"), Wind::default());
    }
}
