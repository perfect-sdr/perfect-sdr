// SPDX-License-Identifier: MPL-2.0

//! What the reports of APRS mean: positions, objects, messages, weather and more.

use super::{Address, Packet};

const KMH_PER_KNOT: f32 = 1.852;
const KMH_PER_MILE: f32 = 1.609_344;
const METERS_PER_FOOT: f32 = 0.304_8;

/// A place on earth in degrees, north and east above zero.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place {
    pub latitude: f64,
    pub longitude: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Kind {
    Position,
    /// Something that a station reports, with its name. It may be gone again.
    Object {
        name: String,
        is_gone: bool,
    },
    Message {
        to: String,
        /// The number that the receiver answers with.
        number: Option<String>,
    },
    Status,
    Weather,
    Telemetry,
    /// A question to all stations.
    Question,
    #[default]
    Other,
}

/// Weather at a station.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Weather {
    /// Where the wind comes from, in degrees.
    pub direction: Option<f32>,
    /// In km/h.
    pub wind: Option<f32>,
    pub gust: Option<f32>,
    /// In °C.
    pub temperature: Option<f32>,
    /// In percent.
    pub humidity: Option<f32>,
    /// In hPa.
    pub pressure: Option<f32>,
    /// In mm in the last hour.
    pub rain: Option<f32>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    /// Who sent it first.
    pub from: String,
    pub kind: Kind,
    pub place: Option<Place>,
    /// The table and the sign in it.
    pub symbol: Option<(char, char)>,
    /// In degrees.
    pub course: Option<f32>,
    /// In km/h.
    pub speed: Option<f32>,
    /// In m.
    pub altitude: Option<f32>,
    pub weather: Option<Weather>,
    /// A comment, a message or a status.
    pub text: String,
}

/// What a symbol stands for, as far as it is a common one.
pub fn symbol_name((table, sign): (char, char)) -> Option<&'static str> {
    // Letters and digits are written over the signs of the second table.
    Some(match (table == '/', sign) {
        (true, '!') => "Police",
        (true, '#') | (false, '#') => "Relay",
        (true, '&') | (false, '&') => "Gateway",
        (true, '\'') => "Small aircraft",
        (true, '-') | (false, '-') => "House",
        (true, '.') => "Station",
        (true, ';') => "Camp",
        (true, '<') => "Motorcycle",
        (true, '=') => "Train",
        (true, '>') | (false, '>') => "Car",
        (true, '[') => "On foot",
        (true, 'I') => "Network",
        (true, 'O') => "Balloon",
        (false, 'O') => "Rocket",
        (true, 'R') => "Camper",
        (true, 'S') => "Space shuttle",
        (false, 'S') => "Satellite",
        (true, 'U') => "Bus",
        (true, 'X') => "Helicopter",
        (true, 'Y') => "Sailing boat",
        (true, '^') | (false, '^') => "Aircraft",
        (true, '_') | (false, '_') => "Weather station",
        (true, 'a') => "Ambulance",
        (true, 'b') => "Bicycle",
        (true, 'f') => "Fire engine",
        (true, 'g') => "Glider",
        (true, 'h') => "Hospital",
        (true, 'j') => "Jeep",
        (true, 'k') | (true, 'u') | (false, 'u') => "Truck",
        (true, 'r') => "Repeater",
        (true, 's') | (false, 's') => "Ship",
        (true, 'v') => "Van",
        (true, 'y') => "House with antenna",
        _ => return None,
    })
}

impl Packet {
    /// The report in it, if this is APRS.
    pub fn report(&self) -> Option<Report> {
        if !self.is_broadcast() || self.protocol != Some(0xf0) {
            return None;
        }
        understand(&self.from.to_string(), &self.to, &self.content, 0)
    }
}

fn understand(from: &str, to: &Address, content: &[u8], depth: u32) -> Option<Report> {
    let (first, rest) = content.split_first()?;
    let mut report = Report {
        from: from.to_string(),
        ..Report::default()
    };
    match first {
        b'!' | b'=' => {
            report.kind = Kind::Position;
            position(&mut report, rest)?;
        }
        b'/' | b'@' => {
            report.kind = Kind::Position;
            position(&mut report, rest.get(7..)?)?;
        }
        b'`' | b'\'' | 0x1c | 0x1d => {
            report.kind = Kind::Position;
            short(&mut report, to, rest)?;
        }
        b';' => {
            let name = text(rest.get(..9)?).trim_end().to_string();
            let is_gone = rest.get(9)? == &b'_';
            report.kind = Kind::Object { name, is_gone };
            position(&mut report, rest.get(17..)?)?;
        }
        b')' => {
            let end = rest.iter().take(10).position(|b| b"!_".contains(b))?;
            report.kind = Kind::Object {
                name: text(&rest[..end]),
                is_gone: rest[end] == b'_',
            };
            position(&mut report, &rest[end + 1..])?;
        }
        b':' => {
            let to = text(rest.get(..9)?).trim_end().to_string();
            let line = text(rest.get(9..)?.strip_prefix(b":")?);
            let (line, number) = match line.rsplit_once('{') {
                Some((line, number)) if (1..=5).contains(&number.len()) => {
                    (line.to_string(), Some(number.to_string()))
                }
                _ => (line, None),
            };
            report.kind = Kind::Message { to, number };
            report.text = line;
        }
        b'>' => {
            report.kind = Kind::Status;
            // It may begin with the time.
            let is_timed = rest.get(6) == Some(&b'z') && rest[..6].iter().all(u8::is_ascii_digit);
            report.text = text(if is_timed { &rest[7..] } else { rest });
        }
        b'_' => {
            report.kind = Kind::Weather;
            let (weather, rest) = weather(rest.get(8..)?);
            (report.weather, report.text) = (Some(weather), text(rest));
        }
        b'T' if rest.starts_with(b"#") => {
            report.kind = Kind::Telemetry;
            report.text = text(&rest[1..]);
        }
        b'?' => {
            report.kind = Kind::Question;
            report.text = text(rest);
        }
        b'}' if depth < 2 => {
            // Passed on from another network, with the whole frame as a text.
            let line = rest.iter().position(|b| *b == b':')?;
            let (from, way) = std::str::from_utf8(&rest[..line]).ok()?.split_once('>')?;
            let to = way.split(',').next()?.parse().ok()?;
            return understand(from, &to, &rest[line + 1..], depth + 1);
        }
        _ => {
            // Some send the position somewhere at the beginning of the text.
            let place = content.iter().take(40).position(|b| *b == b'!');
            let found = place.is_some_and(|i| position(&mut report, &content[i + 1..]).is_some());
            if found {
                report.kind = Kind::Position;
            } else {
                report.text = text(content);
            }
        }
    }
    Some(report)
}

fn text(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let clean = text.trim_end_matches(['\r', '\n', '\0']);
    let clean = clean.chars().map(|c| if c.is_control() { ' ' } else { c });
    clean.collect::<String>().trim().to_string()
}

fn number(bytes: &[u8]) -> Option<f32> {
    std::str::from_utf8(bytes).ok()?.trim().parse().ok()
}

/// Everything from the position on.
fn position(report: &mut Report, bytes: &[u8]) -> Option<()> {
    let is_plain = bytes.first()?.is_ascii_digit() || bytes[0] == b' ';
    let rest = if is_plain {
        let (place, symbol) = plain(bytes)?;
        (report.place, report.symbol) = (Some(place), Some(symbol));
        &bytes[19..]
    } else {
        packed(report, bytes)?;
        &bytes[13..]
    };
    let is_weather = report.symbol.is_some_and(|(_, sign)| sign == '_');
    if is_weather {
        let (mut weather, rest) = weather(rest);
        // With a packed position the wind stands where others have the course.
        if weather.wind.is_none() {
            (weather.direction, weather.wind) = (report.course, report.speed);
        }
        (report.course, report.speed) = (None, None);
        (report.weather, report.text) = (Some(weather), text(rest));
        if report.kind == Kind::Position {
            report.kind = Kind::Weather;
        }
        return Some(());
    }
    let mut rest = rest;
    if is_plain && rest.get(3) == Some(&b'/') {
        if let (Some(course), Some(speed)) = (number(&rest[..3]), rest.get(4..7).and_then(number)) {
            report.course = (course > 0.0).then_some(course);
            report.speed = Some(speed * KMH_PER_KNOT);
            rest = &rest[7..];
        }
    } else if is_plain && (rest.starts_with(b"PHG") || rest.starts_with(b"RNG")) {
        // Power and antenna, or how far the station reaches.
        rest = rest.get(7..).unwrap_or_default();
    }
    comment(report, &text(rest));
    Some(())
}

/// Takes the altitude out of a comment.
fn comment(report: &mut Report, line: &str) {
    let mut line = line.to_string();
    if let Some(at) = line.find("/A=")
        && let Some(feet) = line.get(at + 3..at + 9)
        && let Ok(feet) = feet.trim().parse::<f32>()
    {
        report.altitude = Some(feet * METERS_PER_FOOT);
        line.replace_range(at..at + 9, "");
    }
    report.text = line.trim().trim_start_matches('/').trim().to_string();
}

/// "4903.50N/07201.75W-", in degrees and minutes. Spaces stand for digits that are kept secret.
fn plain(bytes: &[u8]) -> Option<(Place, (char, char))> {
    let bytes = bytes.get(..19)?;
    let read = |part: &[u8], digits: usize| -> Option<f64> {
        let part: Vec<u8> = part
            .iter()
            .map(|b| if *b == b' ' { b'5' } else { *b })
            .collect();
        let part = std::str::from_utf8(&part).ok()?;
        let degrees: f64 = part.get(..digits)?.parse().ok()?;
        let minutes: f64 = part.get(digits..)?.parse().ok()?;
        (minutes < 60.0).then_some(degrees + minutes / 60.0)
    };
    let latitude = match bytes[7] {
        b'N' | b'n' => 1.0,
        b'S' | b's' => -1.0,
        _ => return None,
    } * read(&bytes[..7], 2)?;
    let longitude = match bytes[17] {
        b'E' | b'e' => 1.0,
        b'W' | b'w' => -1.0,
        _ => return None,
    } * read(&bytes[9..17], 3)?;
    let place = checked(latitude, longitude)?;
    Some((place, (bytes[8].into(), bytes[18].into())))
}

fn checked(latitude: f64, longitude: f64) -> Option<Place> {
    let is_there = latitude.abs() <= 90.0 && longitude.abs() <= 180.0;
    is_there.then_some(Place {
        latitude,
        longitude,
    })
}

/// "/5L!!<*e7>7P[": 91 signs are used as digits.
fn packed(report: &mut Report, bytes: &[u8]) -> Option<()> {
    let bytes = bytes.get(..13)?;
    if !bytes[1..9].iter().all(|b| (33..=123).contains(b)) {
        return None;
    }
    let value = |part: &[u8]| {
        part.iter()
            .fold(0.0, |all, b| all * 91.0 + f64::from(b - 33))
    };
    let latitude = 90.0 - value(&bytes[1..5]) / 380_926.0;
    let longitude = value(&bytes[5..9]) / 190_463.0 - 180.0;
    report.place = Some(checked(latitude, longitude)?);
    // Digits over the sign are written as letters here.
    let table = match bytes[0] {
        table @ b'a'..=b'j' => table - b'a' + b'0',
        table @ (b'/' | b'\\' | b'A'..=b'Z') => table,
        _ => return None,
    };
    report.symbol = Some((table.into(), bytes[9].into()));
    let (c, s) = (bytes[10], bytes[11]);
    if c == b' ' || c < 33 || s < 33 {
        return Some(());
    }
    let (c, s) = (f32::from(c - 33), f32::from(s - 33));
    if bytes[12].saturating_sub(33) & 0x18 == 0x10 {
        report.altitude = Some(1.002f32.powf(c * 91.0 + s) * METERS_PER_FOOT);
    } else if c < 90.0 {
        report.course = Some(if c == 0.0 { 360.0 } else { c * 4.0 });
        report.speed = Some((1.08f32.powf(s) - 1.0) * KMH_PER_KNOT);
    }
    Some(())
}

/// The shortest form: a part of the position stands where others have the address.
fn short(report: &mut Report, to: &Address, bytes: &[u8]) -> Option<()> {
    let head = bytes.get(..8)?;
    if to.call.len() != 6 {
        return None;
    }
    let mut digits = [0.0f64; 6];
    // Which of the letters are from the upper half of the alphabet.
    let mut is_high = [false; 6];
    for (i, letter) in to.call.bytes().enumerate() {
        (digits[i], is_high[i]) = match letter {
            b'0'..=b'9' => (f64::from(letter - b'0'), false),
            b'A'..=b'J' if i < 3 => (f64::from(letter - b'A'), false),
            b'P'..=b'Y' => (f64::from(letter - b'P'), true),
            b'K' if i < 3 => (5.0, false),
            b'L' => (5.0, false),
            b'Z' => (5.0, true),
            _ => return None,
        };
    }
    let [a, b, c, d, e, f] = digits;
    let latitude = a * 10.0 + b + (c * 10.0 + d + e / 10.0 + f / 100.0) / 60.0;
    let raw = |i: usize| head[i].checked_sub(28).map(f64::from);
    let mut degrees = raw(0)? + if is_high[4] { 100.0 } else { 0.0 };
    if (180.0..190.0).contains(&degrees) {
        degrees -= 80.0;
    } else if degrees >= 190.0 {
        degrees -= 190.0;
    }
    let minutes = raw(1)? % 60.0 + raw(2)? / 100.0;
    let longitude = degrees + minutes / 60.0;
    let north = if is_high[3] { 1.0 } else { -1.0 };
    let east = if is_high[5] { -1.0 } else { 1.0 };
    report.place = Some(checked(north * latitude, east * longitude)?);
    let (speed, both, course) = (raw(3)?, raw(4)?, raw(5)?);
    let speed = (speed * 10.0 + (both / 10.0).floor()) % 800.0;
    let course = ((both % 10.0) * 100.0 + course) % 400.0;
    report.speed = Some(speed as f32 * KMH_PER_KNOT);
    report.course = (course > 0.0).then_some(course as f32);
    report.symbol = Some((head[7].into(), head[6].into()));
    let mut rest = text(&bytes[8..]);
    // Radios put a sign for their type before the rest.
    if rest.starts_with(['>', ']', '`', '\'']) {
        rest.remove(0);
    }
    // The altitude: three digits of base 91 above a point 10 km below the sea.
    let signs = rest.as_bytes();
    if signs.get(3) == Some(&b'}') && signs[..3].iter().all(|b| (33..=123).contains(b)) {
        let meters = signs[..3]
            .iter()
            .fold(0.0, |all, b| all * 91.0 + f32::from(b - 33));
        report.altitude = Some(meters - 10_000.0);
        rest.drain(..4);
    }
    let altitude = report.altitude;
    comment(report, &rest);
    report.altitude = report.altitude.or(altitude);
    Some(())
}

/// "220/004g005t077r000p000P000h50b09900" and what comes after it.
fn weather(bytes: &[u8]) -> (Weather, &[u8]) {
    let mut weather = Weather::default();
    let mut rest = bytes;
    if rest.get(3) == Some(&b'/') && rest.len() >= 7 {
        weather.direction = number(&rest[..3]);
        weather.wind = number(&rest[4..7]).map(|x| x * KMH_PER_MILE);
        rest = &rest[7..];
    }
    while let Some((name, after)) = rest.split_first() {
        let length = match name {
            b'c' | b's' | b'g' | b't' | b'r' | b'p' | b'P' | b'L' | b'l' => 3,
            b'h' => 2,
            b'b' => 5,
            _ => break,
        };
        let Some(field) = after.get(..length) else {
            break;
        };
        let is_field = field
            .iter()
            .all(|b| b.is_ascii_digit() || b". -".contains(b));
        if !is_field {
            break;
        }
        let value = number(field);
        match name {
            b'c' => weather.direction = value,
            b's' => weather.wind = value.map(|x| x * KMH_PER_MILE),
            b'g' => weather.gust = value.map(|x| x * KMH_PER_MILE),
            b't' => weather.temperature = value.map(|x| (x - 32.0) / 1.8),
            b'r' => weather.rain = value.map(|x| x * 0.254),
            // Zero means a hundred.
            b'h' => weather.humidity = value.map(|x| if x == 0.0 { 100.0 } else { x }),
            b'b' => weather.pressure = value.map(|x| x / 10.0),
            _ => {}
        }
        rest = &after[length..];
    }
    (weather, rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(to: &str, content: &[u8]) -> Option<Report> {
        let mut packet = Packet::broadcast(
            "Q1ABC-9".parse().unwrap(),
            to.parse().unwrap(),
            Vec::new(),
            "",
        );
        packet.content = content.to_vec();
        packet.report()
    }

    fn is_near(report: &Report, latitude: f64, longitude: f64) -> bool {
        let place = report.place.unwrap();
        (place.latitude - latitude).abs() < 1e-3 && (place.longitude - longitude).abs() < 1e-3
    }

    #[test]
    fn understands_positions() {
        let plain = report("APRS", b"!4903.50N/07201.75W>088/036/A=001234 on the way\r").unwrap();
        assert!(is_near(&plain, 49.0583, -72.0292), "{plain:?}");
        assert_eq!(
            (plain.kind, plain.text.as_str()),
            (Kind::Position, "on the way")
        );
        assert_eq!((plain.course, plain.symbol), (Some(88.0), Some(('/', '>'))));
        assert!((plain.speed.unwrap() - 66.7).abs() < 0.1);
        assert!((plain.altitude.unwrap() - 376.1).abs() < 0.1);
        let timed = report("APRS", b"@092345z4903.50S/07201.75E-PHG5132Test").unwrap();
        assert!(is_near(&timed, -49.0583, 72.0292) && timed.text == "Test");
        let vague = report("APRS", b"=4903.  N/07201.  W-").unwrap();
        assert!(is_near(&vague, 49.0592, -72.0258), "{vague:?}");
        let packed = report("APRS", b"=/5L!!<*e7>7P[").unwrap();
        assert!(is_near(&packed, 49.5, -72.75) && packed.course == Some(88.0));
        assert!((packed.speed.unwrap() - 67.0).abs() < 0.2);
        let high = report("APRS", b"=/5L!!<*e7OS]S").unwrap();
        assert!((high.altitude.unwrap() - 3_049.0).abs() < 2.0, "{high:?}");
        let late = report("APRS", b"Hello !4903.50N/07201.75W-").unwrap();
        assert!(is_near(&late, 49.0583, -72.0292));
    }

    #[test]
    fn understands_the_shortest_form() {
        let found = report("S32U6T", b"`(_fn\"Oj/]\"4T}hello").unwrap();
        assert!(is_near(&found, 33.4273, -12.1290), "{found:?}");
        assert_eq!(found.symbol, Some(('/', 'j')));
        assert_eq!(found.text, "hello");
        // From the document: 20 knots to 251 degrees, 61 m high.
        assert!((found.speed.unwrap() - 37.04).abs() < 0.1, "{found:?}");
        assert_eq!(found.course, Some(251.0));
        assert_eq!(found.altitude, Some(61.0));
        assert_eq!(report("S32", b"`(_fn\"Oj/"), None);
    }

    #[test]
    fn understands_objects_messages_and_the_rest() {
        let object = report("APRS", b";LEADER   *092345z4903.50N/07201.75W>gone soon").unwrap();
        let name = String::from("LEADER");
        assert_eq!(
            object.kind,
            Kind::Object {
                name,
                is_gone: false
            }
        );
        let item = report("APRS", b")AID #2_4903.50N/07201.75WA").unwrap();
        assert!(matches!(item.kind, Kind::Object { is_gone: true, .. }));
        let message = report("APRS", b":Q9XYZ    :See you at 18{003").unwrap();
        assert_eq!(
            message.kind,
            Kind::Message {
                to: "Q9XYZ".into(),
                number: Some("003".into())
            }
        );
        assert_eq!(message.text, "See you at 18");
        assert_eq!(
            report("APRS", b">092345zAll fine").unwrap().text,
            "All fine"
        );
        let kind = |content: &[u8]| report("APRS", content).unwrap().kind;
        assert_eq!(kind(b"T#005,199,000,255,073,123,01101001"), Kind::Telemetry);
        assert_eq!(kind(b"?APRS?"), Kind::Question);
        assert_eq!(kind(b"free text"), Kind::Other);
        let other = report("APRS", b"}Q5NET>APRS,TCPIP,Q1ABC*:>from afar").unwrap();
        assert_eq!(
            (other.from.as_str(), other.text.as_str()),
            ("Q5NET", "from afar")
        );
    }

    #[test]
    fn understands_weather() {
        let content = b"!4903.50N/07201.75W_220/004g005t077r000p000P000h50b09900wRSW";
        let found = report("APRS", content).unwrap();
        let weather = found.weather.unwrap();
        assert_eq!((found.kind, found.text.as_str()), (Kind::Weather, "wRSW"));
        assert_eq!(
            (weather.direction, weather.humidity),
            (Some(220.0), Some(50.0))
        );
        assert_eq!(weather.pressure, Some(990.0));
        assert!((weather.temperature.unwrap() - 25.0).abs() < 0.01);
        assert!((weather.wind.unwrap() - 6.44).abs() < 0.01);
        let alone = report("APRS", b"_10090556c220s004g005t-07h00").unwrap();
        let weather = alone.weather.unwrap();
        assert_eq!(
            (weather.direction, weather.humidity),
            (Some(220.0), Some(100.0))
        );
        assert!((weather.temperature.unwrap() + 21.67).abs() < 0.01);
    }

    /// Whatever comes over the air, it must not stop the app.
    #[test]
    fn survives_nonsense() {
        let mut seed = 5u32;
        let mut next = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) as u8
        };
        for first in b"!=/@`';):>_T?}x" {
            for length in 0..40 {
                for is_text in [false, true] {
                    let rest = (0..length).map(|_| if is_text { 32 + next() % 95 } else { next() });
                    let content: Vec<u8> = std::iter::once(*first).chain(rest).collect();
                    for to in ["APRS", "S32U6T"] {
                        report(to, &content);
                    }
                }
            }
        }
    }
}
