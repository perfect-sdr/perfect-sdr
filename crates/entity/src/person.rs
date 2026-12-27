// SPDX-License-Identifier: MPL-2.0

//! The answers of callbooks. How to ask is described at <https://www.hamqth.com/developers.php> and
//! <https://www.qrz.com/docs/xml/current_spec.html>.

use perfect_sdr_logbook::Contact;
use serde_json::Value;

/// What a callbook knows about a callsign. Empty texts are not known.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Person {
    pub call: String,
    pub name: String,
    pub city: String,
    pub country: String,
    pub grid: String,
    pub place: Option<(f64, f64)>,
    pub dxcc: Option<u16>,
    pub cq: Option<u8>,
    pub itu: Option<u8>,
    pub continent: String,
    pub state: String,
    pub county: String,
    pub iota: String,
    pub dok: String,
    pub manager: String,
    /// Whether they confirm in these ways, if they say so.
    pub lotw: Option<bool>,
    pub eqsl: Option<bool>,
    pub bureau: Option<bool>,
    /// The page of the person at the callbook.
    pub page: String,
}

/// An answer of HamQTH.
#[derive(Clone, Debug, PartialEq)]
pub enum HamQth {
    Token(String),
    Person(Box<Person>),
}

/// An answer of QRZ.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Qrz {
    /// Without one the person has to sign in again.
    pub key: Option<String>,
    pub person: Option<Person>,
    pub error: Option<String>,
    /// Such as that a subscription is needed.
    pub message: Option<String>,
}

/// Reads JSON of version 2.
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
        manager: text("/qsl/via"),
        lotw: truth("/qsl/lotw"),
        eqsl: truth("/qsl/eqsl"),
        bureau: truth("/qsl/bureau"),
        page: text("/profile"),
    })))
}

/// Reads XML of version 1.34.
pub fn read_qrz(text: &str) -> Option<Qrz> {
    let document = roxmltree::Document::parse(text).ok()?;
    let root = document.root_element();
    let node = |name: &str| root.children().find(|n| n.tag_name().name() == name);
    let session = node("Session");
    let said = |name: &str| {
        let found = session?.children().find(|n| n.tag_name().name() == name)?;
        Some(found.text()?.trim().to_string()).filter(|t| !t.is_empty())
    };
    let person = node("Callsign").map(|person| {
        let text = |name: &str| {
            let found = person.children().find(|n| n.tag_name().name() == name);
            found
                .and_then(|n| n.text())
                .unwrap_or_default()
                .trim()
                .to_string()
        };
        let truth = |name: &str| match text(name).as_str() {
            "1" | "Y" => Some(true),
            "0" | "N" => Some(false),
            _ => None,
        };
        let first = |names: [&str; 2]| names.map(&text).into_iter().find(|t| !t.is_empty());
        let call = text("call").to_uppercase();
        let state = text("state").to_uppercase();
        let county = text("county");
        Person {
            name: first(["nickname", "fname"])
                .or(first(["name", "name_fmt"]))
                .unwrap_or_default(),
            city: text("addr2"),
            country: first(["land", "country"]).unwrap_or_default(),
            grid: text("grid"),
            place: text("lat").parse().ok().zip(text("lon").parse().ok()),
            dxcc: text("dxcc").parse().ok(),
            cq: text("cqzone").parse().ok(),
            itu: text("ituzone").parse().ok(),
            county: match county.is_empty() || state.is_empty() {
                true => county,
                false => format!("{state},{county}"),
            },
            state,
            iota: text("iota"),
            manager: text("qslmgr"),
            lotw: truth("lotw"),
            eqsl: truth("eqsl"),
            page: format!("https://www.qrz.com/db/{call}"),
            call,
            ..Person::default()
        }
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

impl Person {
    /// Whether this is about the home station of a callsign with an addition, such as DL1ABC for OE/DL1ABC.
    fn is_elsewhere(&self, call: &str) -> bool {
        let call = call.trim().to_uppercase();
        let bare = call.trim_end_matches("/P").trim_end_matches("/QRP");
        bare != self.call
    }

    /// Writes into a contact what is not in it yet. What was heard on the air is right, also if the callbook knows it
    /// otherwise.
    pub fn complete(&self, contact: &mut Contact) {
        let mut add = |name: &str, text: &str| {
            if contact.get(name).is_empty() {
                contact.set(name, text);
            }
        };
        add("NAME", &self.name);
        add("QSL_VIA", &self.manager);
        // Somebody abroad or in a car is not at home.
        if self.is_elsewhere(contact.get("CALL")) {
            return;
        }
        let mut add = |name: &str, text: &str| {
            if contact.get(name).is_empty() {
                contact.set(name, text);
            }
        };
        let number = |n: Option<u8>| n.map_or(String::new(), |n| n.to_string());
        add("QTH", &self.city);
        add(
            "DXCC",
            &self
                .dxcc
                .filter(|n| *n > 0)
                .map_or(String::new(), |n| n.to_string()),
        );
        add("CQZ", &number(self.cq));
        add("ITUZ", &number(self.itu));
        add("STATE", &self.state);
        add("CNTY", &self.county);
        add("IOTA", &self.iota);
        add("DARC_DOK", &self.dok);
        // A portable station is mostly somewhere else in its country.
        if contact.get("CALL").eq_ignore_ascii_case(&self.call)
            && contact.get("GRIDSQUARE").is_empty()
        {
            contact.set("GRIDSQUARE", &self.grid);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HAMQTH: &str = r#"{"callsign": "Q1ABC", "nick": "Maria", "name": "Maria Example", "qth": "Teststadt",
        "dxcc": 230, "country": "Germany", "continent": "EU", "cq": 14, "itu": 28, "utcOffset": 1.0,
        "location": {"lat": 50.25, "lon": 8.5, "grid": "JO40GG"}, "address": {"city": "Other"},
        "region": {"district": null, "usState": null, "usCounty": null, "oblast": null, "dok": "F05"},
        "iota": null, "qsl": {"via": null, "bureau": true, "direct": null, "lotw": true, "eqsl": false},
        "profile": "https://www.hamqth.com/q1abc"}"#;

    const QRZ: &str = r#"<?xml version="1.0" ?><QRZDatabase version="1.34" xmlns="http://xmldata.qrz.com"><Callsign>
        <call>q2abc</call><fname>JOHN</fname><name>DOE</name><addr2>NEWTOWN</addr2><state>CT</state>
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
        let error = "<QRZDatabase><Session><Error>Session Timeout</Error></Session></QRZDatabase>";
        let answer = read_qrz(error).unwrap();
        assert_eq!(
            (answer.key, answer.error.as_deref()),
            (None, Some("Session Timeout"))
        );
        assert!(read_qrz("<html></html>").is_none() && read_qrz("nothing").is_none());
    }

    #[test]
    fn completes_a_contact_without_changing_it() {
        let p = person(read_hamqth(HAMQTH));
        let contact = |call: &str| {
            let mut c = Contact::default();
            c.set("CALL", call);
            c.set("NAME", "Mia");
            p.complete(&mut c);
            c
        };
        let c = contact("Q1ABC");
        assert_eq!(
            (c.get("NAME"), c.get("DARC_DOK"), c.get("GRIDSQUARE")),
            ("Mia", "F05", "JO40GG")
        );
        assert_eq!(
            (c.get("DXCC"), c.get("CQZ"), c.get("QTH")),
            ("230", "14", "Teststadt")
        );
        let c = contact("Q1ABC/P");
        assert_eq!((c.get("DXCC"), c.get("GRIDSQUARE")), ("230", ""));
        let c = contact("OE/Q1ABC");
        assert_eq!(
            (c.get("DXCC"), c.get("DARC_DOK"), c.get("GRIDSQUARE")),
            ("", "", "")
        );
    }
}
