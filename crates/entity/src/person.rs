// SPDX-License-Identifier: MPL-2.0

//! What callbooks and the logbook know about somebody, and how it gets into a contact.

use perfect_sdr_logbook::{Contact, fields};

use crate::section::section;
use crate::way::way;

/// Where letters go. It belongs together, so it always comes from one callbook.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mail {
    /// The whole name.
    pub name: String,
    /// Such as "c/o Radio Club".
    pub care_of: String,
    pub street: String,
    pub city: String,
    pub state: String,
    pub postcode: String,
    pub country: String,
    /// The lines of an address of which nobody knows the parts, for example from an ADIF file.
    pub whole: String,
}

impl Mail {
    pub fn is_empty(&self) -> bool {
        self.whole.is_empty() && self.street.is_empty() && self.city.is_empty()
    }

    /// As it stands on an envelope. Empty if there is only a name.
    pub fn lines(&self) -> Vec<String> {
        if !self.whole.is_empty() {
            let lines = self.whole.lines().map(str::trim);
            return lines.filter(|l| !l.is_empty()).map(String::from).collect();
        }
        if self.is_empty() {
            return Vec::new();
        }
        let american = !self.state.is_empty();
        let place = match american {
            // SCOTTSDALE, AZ 85255
            true => format!("{}, {} {}", self.city, self.state, self.postcode),
            false => format!("{} {}", self.postcode, self.city),
        };
        let place = place.trim().trim_start_matches(", ").to_string();
        let lines = [
            &self.name,
            &self.care_of,
            &self.street,
            &place,
            &self.country,
        ];
        let lines = lines.into_iter().flat_map(|l| l.lines()).map(str::trim);
        lines.filter(|l| !l.is_empty()).map(String::from).collect()
    }
}

/// What is known about a callsign. Empty texts are not known.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Person {
    pub call: String,
    /// What they are called on the air.
    pub name: String,
    pub city: String,
    pub country: String,
    pub grid: String,
    /// Only where the station really is, not the middle of its country.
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
    /// What else they say about cards, such as a link to OQRS.
    pub qsl_note: String,
    /// Whether they confirm in these ways, if they say so.
    pub lotw: Option<bool>,
    pub eqsl: Option<bool>,
    pub bureau: Option<bool>,
    pub direct: Option<bool>,
    pub mail: Mail,
    pub email: String,
    pub web: String,
    /// The address of a picture of the station.
    pub picture: String,
    /// The year of birth.
    pub born: Option<u16>,
    pub silent: bool,
    /// Of the license, in words such as "Extra".
    pub class: String,
    /// Dates such as 2026-12-24, or only the year.
    pub licensed: String,
    pub expires: String,
    pub previous: String,
    /// Clubs with the number there, such as "QCWA 12345".
    pub clubs: String,
    pub ten_ten: String,
    pub skcc: String,
    pub fists: String,
    pub section: String,
    /// Their radio, as it was told in an earlier contact.
    pub rig: String,
    /// What they write about themselves.
    pub about: String,
    /// The comment of the last contact.
    pub comment: String,
    /// The page of the person at the callbook.
    pub page: String,
}

/// Whether what is known replaces what is in a contact.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum How {
    #[default]
    Empty,
    All,
}

/// The longest part, which is the callsign without additions such as OE/ or /P.
pub fn base_call(call: &str) -> &str {
    let parts = call.trim().split('/');
    parts.rev().max_by_key(|p| p.len()).unwrap_or_default()
}

/// Whether this callsign says that somebody is not at home.
fn is_on_the_way(call: &str) -> bool {
    let end = call.trim().rsplit_once('/').map(|c| c.1.to_uppercase());
    end.is_some_and(|e| ["P", "M", "MM", "AM", "PM"].contains(&e.as_str()))
}

fn number<T: std::str::FromStr>(text: &str) -> Option<T> {
    text.trim().parse().ok()
}

/// Degrees as ADIF writes them, such as N052 30.000.
pub fn adif_place(degrees: f64, letters: [char; 2]) -> String {
    let letter = letters[usize::from(degrees < 0.0)];
    let thousandths = (degrees.abs() * 60_000.0).round() as u64;
    let (whole, rest) = (thousandths / 60_000, thousandths % 60_000);
    format!("{letter}{whole:03} {:02}.{:03}", rest / 1000, rest % 1000)
}

fn read_adif_place(text: &str) -> Option<f64> {
    let (degrees, minutes) = text.get(1..)?.split_once(' ')?;
    let value = number::<f64>(degrees)? + number::<f64>(minutes)? / 60.0;
    Some(match text.starts_with(['S', 'W', 's', 'w']) {
        true => -value,
        false => value,
    })
}

fn place_of(contact: &Contact, names: [&str; 2]) -> Option<(f64, f64)> {
    let [lat, lon] = names.map(|n| read_adif_place(contact.get(n)));
    lat.zip(lon)
}

/// The middle of a grid square.
pub fn grid_place(grid: &str) -> Option<(f64, f64)> {
    let grid = grid.trim().to_uppercase();
    let letters = grid.as_bytes();
    if letters.len() < 4 || !letters.len().is_multiple_of(2) || !grid.is_ascii() {
        return None;
    }
    let (mut size, mut lon, mut lat) = (360.0, -180.0, -90.0);
    for (i, pair) in letters.chunks(2).take(4).enumerate() {
        let (first, parts) = match i {
            0 => (b'A', 18),
            2 => (b'A', 24),
            _ => (b'0', 10),
        };
        let at = |b: u8| b.checked_sub(first).filter(|n| *n < parts).map(f64::from);
        size /= f64::from(parts);
        lon += at(pair[0])? * size;
        lat += at(pair[1])? * size / 2.0;
    }
    Some((lat + size / 4.0, lon + size / 2.0))
}

impl Person {
    /// Whether this is about the home station of a callsign with an addition, such as DL1ABC for OE/DL1ABC.
    fn is_elsewhere(&self, call: &str) -> bool {
        let call = call.trim().to_uppercase();
        let bare = call.trim_end_matches("/P").trim_end_matches("/QRP");
        bare != self.call
    }

    /// What an earlier contact says about somebody.
    pub fn from_contact(contact: &Contact) -> Self {
        let text = |name: &str| contact.get(name).trim().to_string();
        let away = is_on_the_way(contact.get("CALL"));
        // Next time they can be on another hill.
        let at_home = |name: &str| if away { String::new() } else { text(name) };
        Self {
            call: text("CALL").to_uppercase(),
            name: text("NAME"),
            city: at_home("QTH"),
            country: text("COUNTRY"),
            grid: at_home("GRIDSQUARE"),
            place: place_of(contact, ["LAT", "LON"]).filter(|_| !away),
            dxcc: number(contact.get("DXCC")),
            cq: number(contact.get("CQZ")),
            itu: number(contact.get("ITUZ")),
            continent: text("CONT"),
            state: at_home("STATE"),
            county: at_home("CNTY"),
            iota: at_home("IOTA"),
            dok: text("DARC_DOK"),
            manager: text("QSL_VIA"),
            mail: Mail {
                whole: text("ADDRESS"),
                ..Mail::default()
            },
            email: text("EMAIL"),
            web: text("WEB"),
            // An age is only true on the day of that contact.
            born: number::<u16>(contact.get("AGE"))
                .filter(|a| (1..=120).contains(a))
                .zip(contact.get("QSO_DATE").get(..4).and_then(number::<u16>))
                .and_then(|(age, year)| year.checked_sub(age)),
            silent: contact.get("SILENT_KEY") == "Y",
            ten_ten: text("TEN_TEN"),
            skcc: text("SKCC"),
            fists: text("FISTS"),
            section: at_home("ARRL_SECT"),
            rig: text("RIG"),
            comment: text("COMMENT"),
            ..Self::default()
        }
    }

    /// Takes over what is missing here. A place comes from one of them as a whole, and nothing about the place of the
    /// home station goes to a callsign that is somewhere else.
    pub fn fill_from(&mut self, other: &Person) {
        if self.call.is_empty() {
            self.call = other.call.clone();
        }
        let here = self.call == other.call;
        let texts = [
            (&mut self.name, &other.name, true),
            (&mut self.city, &other.city, here),
            (&mut self.country, &other.country, here),
            (&mut self.continent, &other.continent, here),
            (&mut self.iota, &other.iota, here),
            (&mut self.dok, &other.dok, here),
            (&mut self.manager, &other.manager, true),
            (&mut self.qsl_note, &other.qsl_note, true),
            (&mut self.email, &other.email, true),
            (&mut self.web, &other.web, true),
            (&mut self.picture, &other.picture, true),
            (&mut self.class, &other.class, true),
            (&mut self.licensed, &other.licensed, true),
            (&mut self.expires, &other.expires, true),
            (&mut self.previous, &other.previous, true),
            (&mut self.clubs, &other.clubs, true),
            (&mut self.ten_ten, &other.ten_ten, true),
            (&mut self.skcc, &other.skcc, true),
            (&mut self.fists, &other.fists, true),
            (&mut self.section, &other.section, here),
            (&mut self.rig, &other.rig, true),
            (&mut self.about, &other.about, true),
            (&mut self.comment, &other.comment, true),
            (&mut self.page, &other.page, true),
        ];
        for (mine, theirs, fits) in texts {
            if mine.is_empty() && fits {
                mine.clone_from(theirs);
            }
        }
        if self.state.is_empty() && here {
            self.state.clone_from(&other.state);
        }
        // Not the county of another state.
        if self.county.is_empty() && self.state == other.state && here {
            self.county.clone_from(&other.county);
        }
        if here {
            match (self.grid.is_empty(), self.place) {
                (true, None) => {
                    self.grid.clone_from(&other.grid);
                    self.place = other.place;
                }
                // The point has to be in the square.
                (false, None) if is_inside(&self.grid, other.place) => self.place = other.place,
                (true, Some(_)) if is_inside(&other.grid, self.place) => {
                    self.grid.clone_from(&other.grid)
                }
                _ => {}
            }
            self.dxcc = self.dxcc.or(other.dxcc);
            self.cq = self.cq.or(other.cq);
            self.itu = self.itu.or(other.itu);
        }
        if self.mail.is_empty() {
            self.mail.clone_from(&other.mail);
        }
        self.born = self.born.or(other.born);
        self.lotw = self.lotw.or(other.lotw);
        self.eqsl = self.eqsl.or(other.eqsl);
        self.bureau = self.bureau.or(other.bureau);
        self.direct = self.direct.or(other.direct);
        self.silent |= other.silent;
    }

    /// Whether nothing is missing of what a contact needs most, so that no other callbook has to be asked.
    pub fn is_complete(&self) -> bool {
        let texts = [&self.name, &self.city, &self.grid];
        texts.iter().all(|t| !t.is_empty())
            && self.dxcc.is_some()
            && self.cq.is_some()
            && self.itu.is_some()
            && !self.mail.is_empty()
    }

    /// The ARRL section, as told or from state and county.
    pub fn arrl_section(&self) -> String {
        match self.section.is_empty() {
            true => section(self.dxcc, &self.state, &self.county)
                .unwrap_or_default()
                .into(),
            false => self.section.clone(),
        }
    }

    /// Writes into a contact what is not in it yet. What was heard on the air is right, also if the callbook knows it
    /// otherwise.
    pub fn complete(&self, contact: &mut Contact) {
        self.write(contact, How::Empty);
    }

    /// Writes everything that is known into a contact. Nothing is emptied. Returns how many fields changed.
    pub fn write(&self, contact: &mut Contact, how: How) -> usize {
        let mut changed = 0;
        let mut add = |contact: &mut Contact, name: &str, text: &str| {
            let old = contact.get(name);
            if how == How::Empty && !old.is_empty() {
                return;
            }
            // An address of a web page where a number belongs, and other things that people write into callbooks.
            let Ok(fit) = fields::check(name, text) else {
                return;
            };
            // The small letters at the end of a grid are how people write it.
            let fit = if name == "GRIDSQUARE" { text } else { &fit };
            if !fit.is_empty() && !old.eq_ignore_ascii_case(fit) {
                contact.set(name, fit);
                changed += 1;
            }
        };
        let whole = |text: &str| match text.parse::<u32>() {
            Ok(n) if n > 0 => n.to_string(),
            _ => String::new(),
        };
        add(contact, "NAME", &self.name);
        add(contact, "QSL_VIA", &self.manager);
        add(contact, "ADDRESS", &self.mail.lines().join("\n"));
        add(contact, "EMAIL", &self.email);
        add(contact, "WEB", &self.web);
        add(contact, "TEN_TEN", &whole(&self.ten_ten));
        add(contact, "FISTS", &whole(&self.fists));
        add(contact, "SKCC", &self.skcc);
        add(contact, "RIG", &self.rig);
        if self.silent {
            add(contact, "SILENT_KEY", "Y");
        }
        // Not a comment that somebody wrote about this contact.
        if contact.get("COMMENT").is_empty() {
            add(contact, "COMMENT", &self.comment);
        }
        let year = contact.get("QSO_DATE").get(..4).and_then(number::<u16>);
        let age = year.zip(self.born).and_then(|(y, b)| y.checked_sub(b));
        if let Some(age) = age.filter(|a| (5..=120).contains(a)) {
            add(contact, "AGE", &age.to_string());
        }
        let call = contact.get("CALL").trim().to_uppercase();
        // Somebody abroad or in a car is not at home.
        if self.is_elsewhere(&call) {
            return changed;
        }
        let zone = |n: Option<u8>| n.map_or(String::new(), |n| n.to_string());
        let dxcc = self.dxcc.filter(|n| *n > 0);
        add(contact, "QTH", &self.city);
        add(
            contact,
            "DXCC",
            &dxcc.map_or(String::new(), |n| n.to_string()),
        );
        add(contact, "COUNTRY", &self.country);
        add(contact, "CONT", &self.continent);
        add(contact, "CQZ", &zone(self.cq));
        add(contact, "ITUZ", &zone(self.itu));
        add(contact, "STATE", &self.state);
        add(contact, "CNTY", &self.county);
        add(contact, "ARRL_SECT", &self.arrl_section());
        add(contact, "IOTA", &self.iota);
        add(contact, "DARC_DOK", &self.dok);
        // A portable station is mostly somewhere else in its country.
        if call != self.call {
            return changed;
        }
        add(contact, "GRIDSQUARE", &self.grid);
        // What was heard can be another place than that in the callbook.
        if is_inside(contact.get("GRIDSQUARE"), self.place)
            && let Some((lat, lon)) = self.place
        {
            add(contact, "LAT", &adif_place(lat, ['N', 'S']));
            add(contact, "LON", &adif_place(lon, ['E', 'W']));
        }
        changed
    }
}

/// Whether a point is in a grid square, or close to it. Callbooks round.
fn is_inside(grid: &str, place: Option<(f64, f64)>) -> bool {
    let Some((lat, lon)) = place else {
        return false;
    };
    let Some(middle) = grid_place(grid) else {
        return grid.trim().is_empty();
    };
    let (high, wide) = match grid.trim().len() {
        4 => (0.55, 1.1),
        _ => (0.05, 0.1),
    };
    (lat - middle.0).abs() <= high && (lon - middle.1).abs() <= wide
}

/// Writes distance and direction into a contact whose two places are known, as far as they are empty or `how` wants it.
pub fn write_way(contact: &mut Contact, home: Option<(f64, f64)>, how: How) {
    let there = place_of(contact, ["LAT", "LON"]).or(grid_place(contact.get("GRIDSQUARE")));
    // The contact knows best where it was made.
    let here = place_of(contact, ["MY_LAT", "MY_LON"])
        .or(grid_place(contact.get("MY_GRIDSQUARE")))
        .or(home);
    let Some((here, there)) = here.zip(there) else {
        return;
    };
    let way = way(here, there);
    // Through a satellite the antenna pointed at the sky.
    let sky = contact.get("PROP_MODE") == "SAT";
    for (name, value) in [("DISTANCE", way.km), ("ANT_AZ", way.bearing % 360.0)] {
        if sky && name == "ANT_AZ" {
            continue;
        }
        if how == How::All || contact.get(name).is_empty() {
            contact.set(name, &format!("{value:.0}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contact(fields: &[(&str, &str)]) -> Contact {
        let mut c = Contact::default();
        fields.iter().for_each(|(n, t)| c.set(n, t));
        c
    }

    fn maria() -> Person {
        Person {
            call: "Q1ABC".into(),
            name: "Maria".into(),
            city: "Teststadt".into(),
            country: "Germany".into(),
            continent: "EU".into(),
            grid: "JO40GG".into(),
            place: Some((50.27, 8.54)),
            dxcc: Some(230),
            cq: Some(14),
            itu: Some(28),
            dok: "F05".into(),
            born: Some(1990),
            ten_ten: "none".into(),
            fists: "123".into(),
            ..Person::default()
        }
    }

    #[test]
    fn completes_a_contact_without_changing_it() {
        let p = maria();
        let done = |call: &str| {
            let mut c = contact(&[("CALL", call), ("NAME", "Mia"), ("QSO_DATE", "20260102")]);
            p.complete(&mut c);
            c
        };
        let c = done("Q1ABC");
        for (name, text) in [
            ("NAME", "Mia"),
            ("DARC_DOK", "F05"),
            ("GRIDSQUARE", "JO40GG"),
            ("DXCC", "230"),
            ("CQZ", "14"),
            ("QTH", "Teststadt"),
            ("COUNTRY", "Germany"),
            ("CONT", "EU"),
            ("LAT", "N050 16.200"),
            ("LON", "E008 32.400"),
            ("AGE", "36"),
            // That was no number.
            ("TEN_TEN", ""),
            ("FISTS", "123"),
        ] {
            assert_eq!(c.get(name), text, "{name}");
        }
        let c = done("Q1ABC/P");
        assert_eq!((c.get("DXCC"), c.get("GRIDSQUARE")), ("230", ""));
        let c = done("OE/Q1ABC");
        for name in ["DXCC", "DARC_DOK", "GRIDSQUARE", "COUNTRY", "LAT"] {
            assert_eq!(c.get(name), "", "{name}");
        }
        assert_eq!(c.get("AGE"), "36");
    }

    #[test]
    fn replaces_everything_if_asked() {
        let mut c = contact(&[
            ("CALL", "Q1ABC"),
            ("NAME", "Mia"),
            ("QTH", "Old"),
            ("STATE", "HE"),
            ("COMMENT", "Loud"),
        ]);
        let mut p = maria();
        p.comment = "Weak".into();
        assert!(p.write(&mut c, How::All) > 5);
        assert_eq!((c.get("NAME"), c.get("QTH")), ("Maria", "Teststadt"));
        // Nothing is lost that the callbook does not know.
        assert_eq!((c.get("STATE"), c.get("COMMENT")), ("HE", "Loud"));
        assert_eq!(p.write(&mut c, How::All), 0);
        // A place that was heard is not mixed with that of the callbook.
        let mut c = contact(&[("CALL", "Q1ABC"), ("GRIDSQUARE", "JN58")]);
        p.complete(&mut c);
        assert_eq!((c.get("GRIDSQUARE"), c.get("LAT")), ("JN58", ""));
    }

    #[test]
    fn the_first_one_to_know_wins() {
        let mut p = Person {
            call: "Q1ABC".into(),
            name: "Mia".into(),
            grid: "JN58".into(),
            ..Person::default()
        };
        p.fill_from(&maria());
        assert_eq!((p.name.as_str(), p.city.as_str()), ("Mia", "Teststadt"));
        assert_eq!((p.grid.as_str(), p.place), ("JN58", None));
        // Of the home station a portable one gets what does not depend on the place.
        let mut p = Person {
            call: "Q1ABC/P".into(),
            ..Person::default()
        };
        p.fill_from(&maria());
        assert_eq!((p.name.as_str(), p.grid.as_str()), ("Maria", ""));
        assert_eq!((p.born, p.dxcc), (Some(1990), None));
    }

    #[test]
    fn remembers_earlier_contacts() {
        let c = contact(&[
            ("CALL", "Q1ABC"),
            ("QSO_DATE", "20200102"),
            ("NAME", "Maria"),
            ("GRIDSQUARE", "JO40"),
            ("AGE", "30"),
            ("ADDRESS", "Maria Example\r\n Test Road 1\r\n"),
            ("LAT", "S010 30.000"),
            ("LON", "W100 15.000"),
        ]);
        let p = Person::from_contact(&c);
        assert_eq!((p.born, p.place), (Some(1990), Some((-10.5, -100.25))));
        assert_eq!(p.mail.lines(), ["Maria Example", "Test Road 1"]);
        let c = contact(&[
            ("CALL", "Q1ABC/P"),
            ("GRIDSQUARE", "JO40"),
            ("NAME", "Maria"),
        ]);
        let p = Person::from_contact(&c);
        assert_eq!((p.name.as_str(), p.grid.as_str()), ("Maria", ""));
    }

    #[test]
    fn writes_addresses_as_people_do() {
        let mut mail = Mail {
            name: "John Doe".into(),
            street: "1 Main St".into(),
            city: "Newtown".into(),
            state: "CT".into(),
            postcode: "06111".into(),
            country: "United States".into(),
            ..Mail::default()
        };
        assert_eq!(
            mail.lines(),
            [
                "John Doe",
                "1 Main St",
                "Newtown, CT 06111",
                "United States"
            ]
        );
        (mail.state, mail.postcode) = (String::new(), "12345".into());
        assert_eq!(mail.lines()[2], "12345 Newtown");
        let only_a_name = Mail {
            name: "John Doe".into(),
            ..Mail::default()
        };
        assert!(only_a_name.lines().is_empty());
    }

    #[test]
    fn writes_places_like_adif() {
        assert_eq!(adif_place(52.5, ['N', 'S']), "N052 30.000");
        assert_eq!(adif_place(-0.99999999, ['E', 'W']), "W001 00.000");
        let (lat, lon) = grid_place("JO62qm").unwrap();
        assert!((lat - 52.52).abs() < 0.02 && (lon - 13.375).abs() < 0.02);
        for wrong in ["", "JO", "JO4", "ZZ00", "JOAA"] {
            assert_eq!(grid_place(wrong), None, "{wrong}");
        }
        let mut c = contact(&[("GRIDSQUARE", "FN20"), ("MY_GRIDSQUARE", "JO62")]);
        write_way(&mut c, None, How::Empty);
        assert!((6300..6500).contains(&c.get("DISTANCE").parse::<i32>().unwrap()));
        assert_eq!(c.get("ANT_AZ").len(), 3);
        c.set("DISTANCE", "1");
        write_way(&mut c, None, How::Empty);
        assert_eq!(c.get("DISTANCE"), "1");
        assert_eq!(base_call("OE/DL1ABC/P"), "DL1ABC");
    }
}
