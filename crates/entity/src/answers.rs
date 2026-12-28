// SPDX-License-Identifier: MPL-2.0

//! The answers of callbooks. How to ask is described at
//! - HamQTH: <https://www.hamqth.com/developers.php>, JSON of version 2
//! - QRZ.com: <https://www.qrz.com/docs/xml/current_spec.html>, XML of version 1.34
//! - QRZCQ: <https://www.qrzcq.com/docs/api/xml/>, which is nearly the same
//! - callook.info: <https://callook.info/api_reference.php>
//! - HamCall: <https://hamcall.net/layoutcsv.txt> has the fields. How to ask was told by them in a letter that stands at
//!   <https://dl2rum.de/forum/viewtopic.php?t=1603>.

use perfect_sdr_logbook::is_call;
use serde_json::Value;

use crate::person::{Mail, Person};

/// An answer of HamQTH.
#[derive(Clone, Debug, PartialEq)]
pub enum HamQth {
    Token(String),
    Person(Box<Person>),
}

/// An answer of QRZ or QRZCQ.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Qrz {
    /// Without one the person has to sign in again.
    pub key: Option<String>,
    pub person: Option<Person>,
    pub error: Option<String>,
    /// Such as that a subscription is needed.
    pub message: Option<String>,
}

/// A field for the QSL manager has a callsign in it, or whatever people want to say about cards.
pub(crate) fn manager(text: &str) -> (String, String) {
    let text = text.trim();
    if text.eq_ignore_ascii_case("none") {
        return Default::default();
    }
    let capital = text.to_uppercase();
    if is_call(&capital) {
        return (capital, String::new());
    }
    let mut words = capital.split([' ', ',', ':', ';', '.']);
    // "QSL via DL0XYZ" names somebody, "Not via DL0XYZ" does not.
    let refuses = capital.contains("NOT ") || capital.contains("NO ");
    let named = words
        .find(|w| *w == "VIA")
        .and_then(|_| words.find(|w| !w.is_empty()));
    let named = named.filter(|w| is_call(w) && !refuses);
    (named.unwrap_or_default().into(), text.into())
}

/// The name that is used on the air, out of a whole name.
pub(crate) fn first_name(name: &str) -> String {
    let name = match name.split_once(',') {
        Some((_, first)) => first,
        None => name,
    };
    name.split_whitespace().next().unwrap_or_default().into()
}

/// The words for the letters of an American license.
pub(crate) fn american_class(letter: &str) -> &'static str {
    match letter.trim() {
        "E" => "Extra",
        "A" => "Advanced",
        "G" => "General",
        "P" => "Technician Plus",
        "T" => "Technician",
        "N" => "Novice",
        _ => "",
    }
}

/// A date without the parts that are not known: 20261224 or 19660000.
fn day(text: &str) -> String {
    let text = text.trim();
    if text.len() != 8 || !text.bytes().all(|b| b.is_ascii_digit()) {
        return String::new();
    }
    let (year, month, day) = (&text[..4], &text[4..6], &text[6..]);
    match (year, month, day) {
        ("0000", ..) => String::new(),
        (_, "00", _) | (_, _, "00") => year.into(),
        _ => format!("{year}-{month}-{day}"),
    }
}

/// 12/08/2020 as Americans write it.
pub(crate) fn american_day(text: &str) -> String {
    let parts: Vec<&str> = text.trim().split('/').collect();
    match parts[..] {
        [month, day, year] if year.len() == 4 => format!("{year}-{month:0>2}-{day:0>2}"),
        _ => String::new(),
    }
}

/// Only what can be opened in a browser.
fn link(text: &str) -> String {
    let text = text.trim();
    let small = text.to_lowercase();
    match text {
        "" => String::new(),
        _ if small.starts_with("http://") || small.starts_with("https://") => text.into(),
        _ if text.contains('.') && !text.contains([' ', ':', '@']) => format!("https://{text}"),
        _ => String::new(),
    }
}

fn joined(parts: &[&str]) -> String {
    let parts = parts.iter().map(|p| p.trim()).filter(|p| !p.is_empty());
    parts.collect::<Vec<_>>().join(" ")
}

pub fn read_hamqth(text: &str) -> Option<HamQth> {
    let all: Value = serde_json::from_str(text).ok()?;
    if let Some(token) = all.get("token").and_then(Value::as_str) {
        return Some(HamQth::Token(token.into()));
    }
    let text = |path: &str| match all.pointer(path) {
        Some(Value::String(t)) => t.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    };
    let truth = |path: &str| all.pointer(path).and_then(Value::as_bool);
    let number = |path: &str| all.pointer(path).and_then(Value::as_f64);
    let call = text("/callsign").to_uppercase();
    if call.is_empty() {
        return None;
    }
    let first = |paths: [&str; 2]| paths.map(&text).into_iter().find(|t| !t.is_empty());
    let street = match all.pointer("/address/street") {
        Some(Value::Array(lines)) => {
            let lines: Vec<_> = lines.iter().filter_map(Value::as_str).collect();
            lines.join("\n")
        }
        _ => text("/address/street"),
    };
    let (manager, qsl_note) = manager(&text("/qsl/via"));
    Some(HamQth::Person(Box::new(Person {
        call,
        // The short one is what people say on the air.
        name: first(["/nick", "/name"]).unwrap_or_default(),
        city: first(["/qth", "/address/city"]).unwrap_or_default(),
        country: text("/country"),
        grid: text("/location/grid"),
        place: number("/location/lat").zip(number("/location/lon")),
        dxcc: text("/dxcc").parse().ok(),
        cq: text("/cq").parse().ok(),
        itu: text("/itu").parse().ok(),
        continent: text("/continent"),
        state: first(["/region/usState", "/region/oblast"]).unwrap_or_default(),
        county: text("/region/usCounty"),
        iota: text("/iota"),
        dok: text("/region/dok"),
        manager,
        qsl_note,
        lotw: truth("/qsl/lotw"),
        eqsl: truth("/qsl/eqsl"),
        bureau: truth("/qsl/bureau"),
        direct: truth("/qsl/direct"),
        mail: Mail {
            name: first(["/address/name", "/name"]).unwrap_or_default(),
            street,
            city: text("/address/city"),
            postcode: text("/address/zip"),
            country: text("/address/country"),
            ..Mail::default()
        },
        email: text("/email"),
        web: link(&text("/links/web")),
        picture: link(&text("/picture")),
        born: text("/birthYear").parse().ok(),
        licensed: text("/licensedSince"),
        about: text("/bio"),
        page: text("/profile"),
        ..Person::default()
    })))
}

/// What a document of QRZ says, with a way to read its person.
fn read_session(text: &str, person: impl Fn(&dyn Fn(&str) -> String) -> Person) -> Option<Qrz> {
    let document = roxmltree::Document::parse(text).ok()?;
    let root = document.root_element();
    let node = |name: &str| root.children().find(|n| n.tag_name().name() == name);
    let session = node("Session");
    let said = |name: &str| {
        let found = session?.children().find(|n| n.tag_name().name() == name)?;
        Some(found.text()?.trim().to_string()).filter(|t| !t.is_empty())
    };
    let person = node("Callsign").map(|found| {
        person(&|name| {
            let found = found.children().find(|n| n.tag_name().name() == name);
            let text = found.and_then(|n| n.text()).unwrap_or_default();
            text.trim().into()
        })
    });
    if session.is_none() && person.is_none() {
        return None;
    }
    Some(Qrz {
        key: said("Key"),
        person,
        error: said("Error"),
        message: said("Message"),
    })
}

fn truth(text: &str) -> Option<bool> {
    match text {
        "1" | "Y" => Some(true),
        "0" | "N" => Some(false),
        _ => None,
    }
}

pub fn read_qrz(answer: &str) -> Option<Qrz> {
    read_session(answer, |text| {
        let first = |names: [&str; 2]| names.map(text).into_iter().find(|t| !t.is_empty());
        let call = text("call").to_uppercase();
        let state = text("state").to_uppercase();
        let county = text("county");
        // Otherwise it is the middle of the country or the state.
        let is_real = !["dxcc", "state", "none"].contains(&text("geoloc").as_str());
        let only_real = |t: String| if is_real { t } else { String::new() };
        let class = text("class");
        let dxcc: Option<u16> = text("dxcc").parse().ok();
        let american = american_class(&class);
        let (manager, qsl_note) = manager(&text("qslmgr"));
        Person {
            name: first(["nickname", "fname"])
                .or(first(["name", "name_fmt"]))
                .unwrap_or_default(),
            city: text("addr2"),
            country: first(["land", "country"]).unwrap_or_default(),
            grid: only_real(text("grid")),
            place: text("lat")
                .parse()
                .ok()
                .zip(text("lon").parse().ok())
                .filter(|_| is_real),
            cq: text("cqzone").parse().ok(),
            itu: text("ituzone").parse().ok(),
            county: match county.is_empty() || state.is_empty() {
                true => county,
                false => format!("{state},{county}"),
            },
            iota: text("iota"),
            manager,
            qsl_note,
            lotw: truth(&text("lotw")),
            eqsl: truth(&text("eqsl")),
            direct: truth(&text("mqsl")),
            mail: Mail {
                name: joined(&[&text("fname"), &text("name")]),
                care_of: text("attn"),
                street: text("addr1"),
                city: text("addr2"),
                state: state.clone(),
                postcode: text("zip"),
                country: text("country"),
                whole: String::new(),
            },
            state,
            email: text("email"),
            web: link(&text("url")),
            picture: link(&text("image")),
            born: text("born").parse().ok(),
            class: match dxcc {
                Some(6 | 110 | 202 | 291) if !american.is_empty() => american.into(),
                _ => class,
            },
            licensed: text("efdate"),
            expires: text("expdate"),
            previous: text("p_call"),
            dxcc,
            page: format!("https://www.qrz.com/db/{call}"),
            call,
            ..Person::default()
        }
    })
}

pub fn read_qrzcq(answer: &str) -> Option<Qrz> {
    read_session(answer, |text| {
        let call = text("call").to_uppercase();
        let dxcc: Option<u16> = text("dxcc").parse().ok();
        let (named, qsl_note) = manager(&text("manager"));
        // Other countries have names of their own there, not those of ADIF.
        let has_states = matches!(dxcc, Some(1 | 6 | 110 | 291));
        let state = text("state").to_uppercase();
        let name = text("name");
        let city = text("city");
        let qth = text("qth");
        Person {
            name: first_name(&name),
            city: if qth.is_empty() { city.clone() } else { qth },
            country: text("country"),
            grid: text("locator"),
            place: text("latitude")
                .parse()
                .ok()
                .zip(text("longitude").parse().ok())
                .filter(|p| *p != (0.0, 0.0)),
            cq: text("cq").parse().ok().filter(|n| *n > 0),
            itu: text("itu").parse().ok().filter(|n| *n > 0),
            continent: text("continent"),
            county: match text("county") {
                c if c.is_empty() || state.is_empty() => String::new(),
                c => format!("{state},{c}"),
            },
            state: if has_states {
                state.clone()
            } else {
                String::new()
            },
            iota: text("iota"),
            dok: text("dok"),
            manager: named,
            qsl_note,
            lotw: truth(&text("lotw")),
            eqsl: truth(&text("eqsl")),
            bureau: truth(&text("bqsl")),
            direct: truth(&text("mqsl")),
            mail: Mail {
                name,
                street: text("address"),
                city,
                state: if has_states { state } else { String::new() },
                postcode: text("zip"),
                country: text("country"),
                ..Mail::default()
            },
            web: link(&text("website")),
            picture: link(&text("qslpic")),
            class: text("license"),
            dxcc,
            page: format!("https://www.qrzcq.com/call/{call}"),
            call,
            ..Person::default()
        }
    })
}

/// Nobody for a callsign that the FCC does not know, and an error while they renew their list.
pub fn read_callook(text: &str) -> Option<Result<Option<Person>, String>> {
    let all: Value = serde_json::from_str(text).ok()?;
    match all.get("status")?.as_str()? {
        "INVALID" => return Some(Ok(None)),
        "UPDATING" => return Some(Err("it renews its list, try again in some minutes".into())),
        "VALID" => {}
        _ => return None,
    }
    let text = |path: &str| {
        let text = all.pointer(path).and_then(Value::as_str);
        text.unwrap_or_default().trim().to_string()
    };
    let call = text("/current/callsign").to_uppercase();
    let name = text("/name");
    // NEWINGTON, CT 06111
    let line = text("/address/line2");
    let (city, rest) = line.rsplit_once(',').unwrap_or((&line, ""));
    let (state, postcode) = rest.trim().split_once(' ').unwrap_or((rest.trim(), ""));
    let class = text("/current/operClass").to_lowercase();
    Some(Ok(Some(Person {
        name: match text("/type").as_str() {
            "PERSON" => first_name(&name),
            _ => name.clone(),
        },
        city: city.into(),
        grid: text("/location/gridsquare"),
        place: text("/location/latitude")
            .parse()
            .ok()
            .zip(text("/location/longitude").parse().ok()),
        state: state.into(),
        mail: Mail {
            name,
            care_of: text("/address/attn"),
            street: text("/address/line1"),
            city: city.into(),
            state: state.into(),
            postcode: postcode.into(),
            country: "United States".into(),
            whole: String::new(),
        },
        class: class
            .split(' ')
            .map(|w| {
                let mut letters = w.chars();
                let first = letters.next().map(|c| c.to_ascii_uppercase());
                first.into_iter().chain(letters).collect::<String>()
            })
            .collect::<Vec<_>>()
            .join(" "),
        licensed: american_day(&text("/otherInfo/grantDate")),
        expires: american_day(&text("/otherInfo/expiryDate")),
        previous: text("/previous/callsign"),
        page: format!("https://callook.info/{call}"),
        call,
        ..Person::default()
    })))
}

/// The values of a line with commas between them. Some have quotes, also after a space.
pub(crate) fn split_line(line: &str, between: char) -> Vec<String> {
    let mut all = vec![String::new()];
    let mut quoted = false;
    let mut letters = line.chars().peekable();
    while let Some(c) = letters.next() {
        let Some(now) = all.last_mut() else { break };
        match c {
            '"' if quoted && letters.peek() == Some(&'"') => {
                now.push('"');
                letters.next();
            }
            '"' if quoted || now.trim().is_empty() => quoted = !quoted,
            c if c == between && !quoted => all.push(String::new()),
            c => now.push(c),
        }
    }
    all.into_iter().map(|t| t.trim().to_string()).collect()
}

/// One line as HamCall answers and exports it. Fields that are missing at its end were added later.
pub fn read_hamcall(line: &str) -> Option<Person> {
    let all = split_line(line.trim(), ',');
    if all.len() < 29 {
        return None;
    }
    let text = |n: usize| all.get(n - 1).cloned().unwrap_or_default();
    let call = text(1).to_uppercase();
    if !is_call(&call) {
        return None;
    }
    let code = text(3);
    let is_american = code.contains(['I', 'C', 'M', 'R', 'F', 'V']) && !code.contains('A');
    let whole = joined(&[&text(4), &text(5), &text(6), &text(7)]);
    let (first, last) = (text(4), text(6));
    let grid = text(22);
    let (named, qsl_note) = manager(&text(28));
    let american = american_class(&text(2));
    let clubs = [("QCWA", text(40)), ("OOTC", text(41)), ("NAQCC", text(43))];
    let clubs = clubs.iter().filter(|c| !c.1.is_empty());
    let clubs: Vec<_> = clubs.map(|(name, n)| format!("{name} {n}")).collect();
    let state = text(12);
    let county = text(18);
    let place: Option<(f64, f64)> = text(20).parse().ok().zip(text(21).parse().ok());
    Some(Person {
        name: match first.is_empty() {
            // Abroad the whole name stands there.
            true if code.contains('C') => last,
            true => first_name(&last),
            false => first,
        },
        city: text(11),
        country: text(46),
        // Abroad it is the middle of the country, unless somebody has told the grid.
        place: place.filter(|_| is_american || !grid.is_empty()),
        grid,
        dxcc: text(45).parse().ok(),
        county: match county.is_empty() || state.is_empty() || !is_american {
            true => String::new(),
            false => format!("{state},{county}"),
        },
        state: if is_american {
            state.clone()
        } else {
            String::new()
        },
        iota: text(38),
        manager: named,
        qsl_note,
        lotw: code.contains('W').then_some(true),
        mail: Mail {
            name: whole,
            street: joined(&[&text(8), &text(10)]),
            city: text(11),
            state,
            postcode: text(13),
            country: match text(29) {
                other if !other.is_empty() => other,
                _ => text(9),
            },
            ..Mail::default()
        },
        email: text(27),
        web: link(&text(30)),
        born: text(14)
            .get(..4)
            .and_then(|y| y.parse().ok())
            .filter(|y| *y > 0),
        silent: code.contains('Q'),
        class: match is_american {
            true => american.into(),
            false => text(2),
        },
        licensed: day(&text(15)),
        expires: day(&text(16)),
        previous: text(24),
        clubs: clubs.join(", "),
        ten_ten: text(36),
        fists: text(39),
        skcc: text(44),
        page: format!("https://hamcall.net/call/{call}"),
        call,
        ..Person::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HAMQTH: &str = r#"{"callsign": "Q1ABC", "nick": "Maria", "name": "Maria Example", "qth": "Teststadt",
        "dxcc": 230, "country": "Germany", "continent": "EU", "cq": 14, "itu": 28, "utcOffset": 1.0,
        "location": {"lat": 50.25, "lon": 8.5, "grid": "JO40GG"},
        "address": {"name": "Maria Example", "street": ["Test Road 1", "House B"], "city": "Other", "zip": "12345",
            "country": "Germany", "dxcc": 230}, "email": "maria@example.org", "birthYear": 1980, "licensedSince": 1999,
        "links": {"web": "example.org/maria", "facebook": null}, "picture": "https://example.org/m.jpg",
        "region": {"district": null, "usState": null, "usCounty": null, "oblast": null, "dok": "F05"},
        "iota": null, "qsl": {"via": null, "bureau": true, "direct": null, "lotw": true, "eqsl": false},
        "bio": "Hello", "profile": "https://www.hamqth.com/q1abc"}"#;

    const QRZ: &str = r#"<?xml version="1.0" ?><QRZDatabase version="1.34" xmlns="http://xmldata.qrz.com"><Callsign>
        <call>q2abc</call><fname>JOHN</fname><name>DOE</name><addr1>1 Main St</addr1><addr2>NEWTOWN</addr2>
        <state>CT</state><zip>06111</zip><class>E</class><efdate>2020-01-20</efdate><p_call>Q9ABC</p_call>
        <qslmgr>LOTW OR VIA Q3ABC</qslmgr><email>john@example.org</email><url>https://example.org/</url><born>1953</born>
        <image>https://files.qrz.com/c/q2abc/a.jpg</image><geoloc>user</geoloc>
        <country>United States</country><dxcc>291</dxcc><lat>41.7</lat><lon>-72.7</lon><grid>FN31pr</grid>
        <county>Hartford</county><cqzone>5</cqzone><ituzone>8</ituzone><lotw>1</lotw><eqsl>0</eqsl></Callsign>
        <Session><Key>abc</Key><Count>1</Count><SubExp>non-subscriber</SubExp>
        <Message>A subscription is required</Message></Session></QRZDatabase>"#;

    fn person(answer: Option<HamQth>) -> Person {
        match answer {
            Some(HamQth::Person(p)) => *p,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn reads_hamqth() {
        let p = person(read_hamqth(HAMQTH));
        assert_eq!(
            (p.call.as_str(), p.name.as_str(), p.city.as_str()),
            ("Q1ABC", "Maria", "Teststadt")
        );
        assert_eq!((p.dxcc, p.cq, p.dok.as_str()), (Some(230), Some(14), "F05"));
        assert_eq!((p.lotw, p.eqsl), (Some(true), Some(false)));
        assert_eq!(
            p.mail.lines().join("|"),
            "Maria Example|Test Road 1|House B|12345 Other|Germany"
        );
        assert_eq!((p.born, p.licensed.as_str()), (Some(1980), "1999"));
        assert_eq!(
            (p.web.as_str(), p.picture.as_str(), p.about.as_str()),
            (
                "https://example.org/maria",
                "https://example.org/m.jpg",
                "Hello"
            )
        );
        assert_eq!(
            read_hamqth(r#"{"token": "t", "expiresIn": 3600}"#),
            Some(HamQth::Token("t".into()))
        );
        for wrong in ["", "[]", "{}", "<html>", r#"{"callsign": null}"#] {
            assert_eq!(read_hamqth(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn reads_qrz() {
        let answer = read_qrz(QRZ).unwrap();
        assert_eq!(answer.key.as_deref(), Some("abc"));
        assert!(answer.message.unwrap().contains("subscription"));
        let p = answer.person.unwrap();
        assert_eq!((p.call.as_str(), p.name.as_str()), ("Q2ABC", "JOHN"));
        assert_eq!((p.state.as_str(), p.county.as_str()), ("CT", "CT,Hartford"));
        assert_eq!(
            (p.lotw, p.eqsl, p.place),
            (Some(true), Some(false), Some((41.7, -72.7)))
        );
        assert_eq!(
            (p.manager.as_str(), p.qsl_note.as_str()),
            ("Q3ABC", "LOTW OR VIA Q3ABC")
        );
        assert_eq!((p.class.as_str(), p.previous.as_str()), ("Extra", "Q9ABC"));
        assert_eq!(p.arrl_section(), "CT");
        assert_eq!(p.mail.lines()[2], "NEWTOWN, CT 06111");
        // The middle of a country is not where somebody lives.
        let p = read_qrz(&QRZ.replace("user</geoloc>", "dxcc</geoloc>")).unwrap();
        let p = p.person.unwrap();
        assert_eq!((p.place, p.grid.as_str()), (None, ""));
        let error = "<QRZDatabase><Session><Error>Session Timeout</Error></Session></QRZDatabase>";
        let answer = read_qrz(error).unwrap();
        assert_eq!(
            (answer.key, answer.error.as_deref()),
            (None, Some("Session Timeout"))
        );
        assert!(read_qrz("<html></html>").is_none() && read_qrz("nothing").is_none());
    }

    #[test]
    fn reads_qrzcq() {
        let answer = r#"<?xml version="1.0" encoding="utf-8" ?><QRZCQDatabase version="1.00" xmlns="http://qrzcq.com">
            <Callsign><call>Q1ABC</call><dxcc>230</dxcc><name>Maria Example</name><qth>Teststadt, near Other</qth>
            <address>Test Road 1</address><city>Teststadt</city><zip>12345</zip><license>E</license><continent>EU</continent>
            <country>Germany</country><state>NDS</state><locator>JO43WH</locator><latitude>53.3</latitude>
            <longitude>9.85</longitude><website>http://example.org/</website><itu>28</itu><cq>14</cq><eqsl>1</eqsl>
            <lotw>0</lotw><bqsl>0</bqsl><mqsl>1</mqsl><dok>F05</dok><qslpic>http://qrzcq.com/q.jpg</qslpic></Callsign>
            <Session><Key>xx</Key></Session></QRZCQDatabase>"#;
        let p = read_qrzcq(answer).unwrap().person.unwrap();
        assert_eq!((p.name.as_str(), p.state.as_str()), ("Maria", ""));
        assert_eq!(
            (p.eqsl, p.bureau, p.direct),
            (Some(true), Some(false), Some(true))
        );
        assert_eq!(p.mail.lines().len(), 4);
    }

    #[test]
    fn reads_callook() {
        let answer = r#"{"status": "VALID", "type": "PERSON", "current": {"callsign": "Q2ABC", "operClass": "TECHNICIAN PLUS"},
            "previous": {"callsign": "", "operClass": ""}, "trustee": {"callsign": "", "name": ""}, "name": "JOHN A DOE",
            "address": {"line1": "1 MAIN ST", "line2": "NEW TOWN, CT 06111", "attn": ""},
            "location": {"latitude": "41.714707", "longitude": "-72.728411", "gridsquare": "FN31pr"},
            "otherInfo": {"grantDate": "12/08/2020", "expiryDate": "02/26/2031", "frn": "1"}}"#;
        let p = read_callook(answer).unwrap().unwrap().unwrap();
        assert_eq!((p.name.as_str(), p.city.as_str()), ("JOHN", "NEW TOWN"));
        assert_eq!(
            (p.class.as_str(), p.licensed.as_str(), p.state.as_str()),
            ("Technician Plus", "2020-12-08", "CT")
        );
        assert_eq!(read_callook(r#"{"status": "INVALID"}"#), Some(Ok(None)));
        assert!(read_callook(r#"{"status": "UPDATING"}"#).unwrap().is_err());
        assert!(read_callook("<html>").is_none());
    }

    #[test]
    fn reads_hamcall() {
        let line = r#"Q1ABC, A, AZ, , , Maria Example, , Test Road 1, GERMANY, , 12345 Teststadt, , , 19660000, 19851015, , 20180525, , , 51.00, 9.00, , , "Q8ABC, Q9ABC", , A, maria@example.org, "Direct or bureau, LoTW", , http://example.org, , , 001, , , , , , , , , , , , , , 14, 28, EU"#;
        let p = read_hamcall(line).unwrap();
        assert_eq!((p.name.as_str(), p.place), ("Maria", None));
        assert_eq!((p.born, p.licensed.as_str()), (Some(1966), "1985-10-15"));
        assert_eq!(
            (p.previous.as_str(), p.qsl_note.as_str(), p.manager.as_str()),
            ("Q8ABC, Q9ABC", "Direct or bureau, LoTW", "")
        );
        let line = r#""Q2ABC","E","IFW","John","A","Doe","Jr","1 Main St","","","Newtown","CT","06111","","20200120","20300120","20200120","Hartford","-5","41.7","-72.7","FN31PR","860","","","","","","","","","","","","","1234","","","567","99","","","","890S","291","UNITED STATES""#;
        let p = read_hamcall(line).unwrap();
        assert_eq!((p.name.as_str(), p.class.as_str()), ("John", "Extra"));
        assert_eq!(p.mail.name, "John A Doe Jr");
        assert_eq!(
            (
                p.ten_ten.as_str(),
                p.fists.as_str(),
                p.skcc.as_str(),
                p.clubs.as_str()
            ),
            ("1234", "567", "890S", "QCWA 99")
        );
        assert_eq!(
            (p.lotw, p.county.as_str(), p.dxcc),
            (Some(true), "CT,Hartford", Some(291))
        );
        for wrong in ["", "NOT FOUND: Q1ABC", "ERROR: Wrong password", "a,b,c"] {
            assert!(read_hamcall(wrong).is_none(), "{wrong}");
        }
    }

    #[test]
    fn tells_a_manager_from_words() {
        for (text, call, note) in [
            ("dl0xyz", "DL0XYZ", ""),
            ("NONE", "", ""),
            ("QSL via DL0XYZ please", "DL0XYZ", "QSL via DL0XYZ please"),
            ("LoTW, Club Log OQRS", "", "LoTW, Club Log OQRS"),
            ("Not via DL0XYZ", "", "Not via DL0XYZ"),
            ("via bureau", "", "via bureau"),
        ] {
            assert_eq!(manager(text), (call.into(), note.into()), "{text}");
        }
    }
}
