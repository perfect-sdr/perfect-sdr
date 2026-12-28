// SPDX-License-Identifier: MPL-2.0

//! Callbooks in a file, for the time without internet. They are read once and kept as lines in the order of the
//! callsigns, so that one of them can be found without reading all.
//!
//! - Canada: the call sign list of ISED, <https://ised-isde.canada.ca/site/amateur-radio-operator-certificate-services/en/downloads>
//! - USA: the amateur licenses in the database of the FCC, <https://www.fcc.gov/wireless/data/public-access-files-database-downloads>
//! - tables of anybody: with a line of names, for N1MM, as HamCall exports them, or as ADIF

use std::collections::HashMap;
use std::io::BufRead;

use perfect_sdr_logbook::{Contact, adif, is_call};

use crate::answers::{american_class, american_day, first_name, manager, read_hamcall, split_line};
use crate::person::{Mail, Person};

/// Tabs and line ends are what holds a kept line together.
fn clean(text: &str) -> String {
    text.replace(['\t', '\n', '\r'], " ").trim().to_string()
}

impl Person {
    /// As a line of a kept callbook, which begins with the callsign.
    pub fn to_line(&self) -> String {
        let number = |n: Option<u16>| n.map_or(String::new(), |n| n.to_string());
        let small = |n: Option<u8>| number(n.map(u16::from));
        let manager = match self.qsl_note.is_empty() {
            true => &self.manager,
            false => &self.qsl_note,
        };
        let whole = self.mail.whole.replace(['\r', '\n'], "|");
        let all = [
            self.call.clone(),
            clean(&self.name),
            clean(&self.city),
            clean(&self.state),
            clean(&self.mail.name),
            clean(&self.mail.care_of),
            clean(&self.mail.street),
            clean(&self.mail.city),
            clean(&self.mail.postcode),
            clean(&self.mail.country),
            clean(&self.class),
            clean(&self.licensed),
            clean(&self.expires),
            clean(&self.previous),
            clean(&self.grid),
            clean(manager),
            clean(&self.email),
            clean(&self.web),
            number(self.born),
            number(self.dxcc),
            small(self.cq),
            small(self.itu),
            clean(&self.iota),
            clean(&self.dok),
            clean(&self.county),
            clean(&self.section),
            clean(&self.comment),
            clean(&whole),
            clean(&self.mail.state),
        ];
        all.join("\t").trim_end().to_string()
    }

    pub fn from_line(line: &str) -> Option<Self> {
        let mut all = line.trim_end_matches(['\r', '\n']).split('\t');
        let call = all.next().filter(|c| !c.is_empty())?.to_string();
        let mut next = || all.next().unwrap_or_default().to_string();
        let mut person = Self {
            call,
            name: next(),
            city: next(),
            state: next(),
            ..Self::default()
        };
        person.mail = Mail {
            name: next(),
            care_of: next(),
            street: next(),
            city: next(),
            postcode: next(),
            country: next(),
            ..Mail::default()
        };
        person.class = next();
        person.licensed = next();
        person.expires = next();
        person.previous = next();
        person.grid = next();
        (person.manager, person.qsl_note) = manager(&next());
        person.email = next();
        person.web = next();
        person.born = next().parse().ok();
        person.dxcc = next().parse().ok();
        person.cq = next().parse().ok();
        person.itu = next().parse().ok();
        person.iota = next();
        person.dok = next();
        person.county = next();
        person.section = next();
        person.comment = next();
        person.mail.whole = next().replace('|', "\n").trim().into();
        person.mail.state = next();
        Some(person)
    }
}

/// In the order in which they are looked for. The last one of several with the same callsign is the newest.
fn in_order(people: impl IntoIterator<Item = Person>) -> Vec<String> {
    let mut lines: Vec<String> = people.into_iter().map(|p| p.to_line()).collect();
    let call = |line: &str| line.split('\t').next().unwrap_or_default().to_string();
    lines.sort_by_cached_key(|l| call(l));
    lines.reverse();
    lines.dedup_by_key(|l| call(l));
    lines.reverse();
    lines
}

/// Goes through the lines of a file, whatever its letters are.
fn each_line(mut file: impl BufRead, mut line: impl FnMut(&str)) -> Result<(), String> {
    let mut bytes = Vec::new();
    loop {
        bytes.clear();
        let read = file.read_until(b'\n', &mut bytes);
        match read.map_err(|e| e.to_string())? {
            0 => return Ok(()),
            _ => match std::str::from_utf8(&bytes) {
                Ok(text) => line(text),
                Err(_) => line(&bytes.iter().map(|b| char::from(*b)).collect::<String>()),
            },
        }
    }
}

/// The list of Canada, with semicolons.
pub fn read_canada(file: impl BufRead) -> Result<Vec<String>, String> {
    let mut people = Vec::new();
    each_line(file, |line| {
        let all: Vec<&str> = line.trim_end().split(';').map(str::trim).collect();
        if all.len() < 18 || !is_call(all[0]) {
            return;
        }
        let club = !all[12].is_empty();
        let whole = match club {
            true => format!("{} {}", all[12], all[13]),
            false => format!("{} {}", all[1], all[2]),
        };
        let (street, city, state, code) = match club && !all[14].is_empty() {
            true => (all[14], all[15], all[16], all[17]),
            false => (all[3], all[4], all[5], all[6]),
        };
        // K1A0B1 is written K1A 0B1.
        let code = match code.len() == 6 && code.is_ascii() {
            true => format!("{} {}", &code[..3], &code[3..]),
            false => code.into(),
        };
        let names = [
            (7, "Basic"),
            (11, "Basic with honours"),
            (10, "Advanced"),
            (8, "Morse 5 wpm"),
            (9, "Morse 12 wpm"),
        ];
        let class = names.iter().filter(|n| !all[n.0].is_empty()).map(|n| n.1);
        people.push(Person {
            call: all[0].to_uppercase(),
            name: match club {
                true => whole.trim().into(),
                false => first_name(all[1]),
            },
            city: city.into(),
            state: state.to_uppercase(),
            class: class.collect::<Vec<_>>().join(", "),
            mail: Mail {
                name: whole.trim().into(),
                street: street.into(),
                city: city.into(),
                state: state.to_uppercase(),
                postcode: code,
                country: "Canada".into(),
                ..Mail::default()
            },
            ..Person::default()
        });
    })?;
    match people.len() {
        0 => Err("there is no callsign in it".into()),
        _ => Ok(in_order(people)),
    }
}

/// The licenses of the USA out of the three files HD, AM and EN, which belong together by the number in the second place.
/// Only those that are valid.
pub fn read_usa(
    headers: impl BufRead,
    classes: impl BufRead,
    names: impl BufRead,
) -> Result<Vec<String>, String> {
    // There are 1.5 million, so only what is needed is remembered.
    let mut valid: HashMap<u32, [String; 2]> = HashMap::new();
    each_line(headers, |line| {
        let all: Vec<&str> = line.split('|').collect();
        if all.len() > 8
            && all[5] == "A"
            && let Ok(id) = all[1].parse()
        {
            valid.insert(id, [all[7], all[8]].map(american_day));
        }
    })?;
    let mut class: HashMap<u32, (&'static str, String)> = HashMap::new();
    each_line(classes, |line| {
        let all: Vec<&str> = line.trim_end().split('|').collect();
        if all.len() > 15
            && let Ok(id) = all[1].parse()
            && valid.contains_key(&id)
        {
            class.insert(id, (american_class(all[5]), all[15].into()));
        }
    })?;
    let mut people = Vec::new();
    each_line(names, |line| {
        let all: Vec<&str> = line.trim_end().split('|').map(str::trim).collect();
        // L is the licensee; there is sometimes a contact too.
        if all.len() < 23 || all[5] != "L" || !is_call(all[4]) {
            return;
        }
        let Some((id, [licensed, expires])) = all[1]
            .parse::<u32>()
            .ok()
            .and_then(|id| Some((id, valid.get(&id)?.clone())))
        else {
            return;
        };
        let (class, previous) = class.get(&id).cloned().unwrap_or_default();
        let person = [all[8], all[9], all[10], all[11]]
            .into_iter()
            .filter(|p| !p.is_empty());
        let whole = match all[8].is_empty() {
            // Of a club.
            true => all[7].to_string(),
            false => person.collect::<Vec<_>>().join(" "),
        };
        let street = match (all[15], all[19]) {
            ("", "") => String::new(),
            ("", post) => format!("PO Box {post}"),
            (street, _) => street.into(),
        };
        people.push(Person {
            call: all[4].to_uppercase(),
            name: match all[8] {
                "" => whole.clone(),
                first => first_name(first),
            },
            city: all[16].into(),
            state: all[17].into(),
            class: class.into(),
            licensed,
            expires,
            previous,
            mail: Mail {
                name: whole,
                care_of: all[20].into(),
                street,
                city: all[16].into(),
                state: all[17].into(),
                postcode: match all[18].len() == 9 && all[18].is_ascii() {
                    true => format!("{}-{}", &all[18][..5], &all[18][5..]),
                    false => all[18].into(),
                },
                country: "United States".into(),
                whole: String::new(),
            },
            ..Person::default()
        });
    })?;
    match people.len() {
        0 => Err("there is no callsign in it".into()),
        _ => Ok(in_order(people)),
    }
}

/// What the columns of tables are called.
fn column(name: &str) -> Option<&'static str> {
    let small = name.to_lowercase();
    let small: String = small.chars().filter(char::is_ascii_alphanumeric).collect();
    let known: &[(&str, &[&str])] = &[
        ("call", &["call", "callsign", "rufzeichen", "calls"]),
        (
            "first",
            &[
                "firstname",
                "fname",
                "givennames",
                "vorname",
                "nickname",
                "nick",
            ],
        ),
        ("last", &["lastname", "surname", "lname", "nachname"]),
        ("name", &["name", "fullname", "opname", "operator"]),
        (
            "street",
            &[
                "address",
                "street",
                "addr1",
                "address1",
                "addressline",
                "strasse",
            ],
        ),
        ("city", &["city", "qth", "addr2", "town", "ort"]),
        ("state", &["state", "province", "provcd", "stprov"]),
        ("zip", &["zip", "zipcode", "postalcode", "postcode", "plz"]),
        ("country", &["country", "land"]),
        (
            "grid",
            &["grid", "gridsquare", "locator", "loc", "loc1", "maidenhead"],
        ),
        ("email", &["email", "mail"]),
        ("web", &["web", "url", "website", "homepage"]),
        (
            "manager",
            &["qslmgr", "manager", "qslvia", "qslmanager", "via"],
        ),
        ("born", &["born", "birthdate", "birthyear"]),
        ("dxcc", &["dxcc"]),
        ("cq", &["cq", "cqz", "cqzone"]),
        ("itu", &["itu", "ituz", "ituzone"]),
        ("iota", &["iota"]),
        ("dok", &["dok", "darcdok"]),
        ("county", &["county", "cnty"]),
        ("section", &["section", "sect", "arrlsect"]),
        ("class", &["class", "license", "licenseclass"]),
        (
            "comment",
            &["comment", "notes", "note", "usertext", "remarks"],
        ),
    ];
    known.iter().find(|k| k.1.contains(&&*small)).map(|k| k.0)
}

/// A table that somebody has: with a line of names above it, with the order of N1MM, as HamCall exports it, or ADIF.
pub fn read_table(bytes: &[u8]) -> Result<Vec<String>, String> {
    let text = match std::str::from_utf8(bytes) {
        Ok(text) => text.trim_start_matches('\u{feff}').to_string(),
        Err(_) => bytes.iter().map(|b| char::from(*b)).collect(),
    };
    if text.to_uppercase().contains("<EOR>") {
        let contacts = adif::read(bytes)?;
        let people = contacts.into_iter().filter_map(|fields| {
            let mut contact = Contact::default();
            fields.iter().for_each(|(n, t)| contact.set(n, t));
            let person = Person::from_contact(&contact);
            is_call(&person.call).then_some(person)
        });
        let lines = in_order(people);
        return match lines.is_empty() {
            true => Err("there is no callsign in it".into()),
            false => Ok(lines),
        };
    }
    let mut lines = text
        .lines()
        .map(str::trim_end)
        .filter(|l| !l.is_empty() && !l.starts_with('#'));
    let head = lines.next().ok_or("the file is empty")?;
    if read_hamcall(head).is_some() {
        let all = std::iter::once(head).chain(lines);
        return Ok(in_order(all.filter_map(read_hamcall)));
    }
    let between = ['\t', ';', ','];
    let between = between.into_iter().find(|c| head.contains(*c));
    let between = between.ok_or("a table needs a first line with names such as Call,Name,Grid")?;
    let mut names = split_line(head, between);
    if names[0] == "!!Order!!" {
        names.remove(0);
    }
    let names: Vec<_> = names.iter().map(|n| column(n)).collect();
    if !names.contains(&Some("call")) || names.iter().flatten().count() < 2 {
        return Err("a table needs a first line with names such as Call,Name,Grid".into());
    }
    let people = lines.filter_map(|line| {
        let all = split_line(line, between);
        let text = |name: &str| {
            let at = names.iter().position(|n| *n == Some(name))?;
            all.get(at).cloned()
        };
        let text = |name: &str| text(name).unwrap_or_default();
        let call = text("call").to_uppercase();
        if !is_call(&call) {
            return None;
        }
        let whole = match text("name") {
            name if name.is_empty() => format!("{} {}", text("first"), text("last")),
            name => name,
        };
        let grid = text("grid");
        let (manager, qsl_note) = manager(&text("manager"));
        Some(Person {
            call,
            name: match text("first") {
                first if first.is_empty() => first_name(&whole),
                first => first_name(&first),
            },
            city: text("city"),
            state: text("state"),
            grid: match crate::person::grid_place(&grid) {
                Some(_) => grid,
                None => String::new(),
            },
            manager,
            qsl_note,
            email: text("email"),
            web: text("web"),
            born: born(&text("born")),
            dxcc: text("dxcc").parse().ok(),
            cq: text("cq").parse().ok(),
            itu: text("itu").parse().ok(),
            iota: text("iota"),
            dok: text("dok"),
            county: text("county"),
            section: text("section"),
            class: text("class"),
            comment: text("comment"),
            mail: Mail {
                name: whole.trim().into(),
                street: text("street"),
                city: text("city"),
                state: text("state"),
                postcode: text("zip"),
                country: text("country"),
                ..Mail::default()
            },
            ..Person::default()
        })
    });
    let lines = in_order(people);
    match lines.is_empty() {
        true => Err("there is no callsign in it".into()),
        false => Ok(lines),
    }
}

/// The year in a date, wherever it stands in it.
fn born(text: &str) -> Option<u16> {
    let parts = text.split(|c: char| !c.is_ascii_digit());
    let years = parts.filter_map(|p| p.get(..4)?.parse().ok());
    years.into_iter().find(|y| (1900..2100).contains(y))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn people(lines: Result<Vec<String>, String>) -> Vec<Person> {
        let lines = lines.unwrap();
        lines.iter().filter_map(|l| Person::from_line(l)).collect()
    }

    #[test]
    fn reads_the_list_of_canada() {
        let list = "callsign;first_name;surname;address_line;city;prov_cd;postal_code;qual_a;qual_b;qual_c;qual_d;qual_e;club_name;club_name_2;club_address;club_city;club_prov_cd;club_postal_code\r\n\
            VE9ZZZ;John B.;Doe;1 Main St;TESTVILLE;NS;B4E2X8;A;;C;D;;;;;;;\r\n\
            VA9ZZZ;;;;;;;A;;;;;Test Club;of Testville;2 Side St;TESTVILLE;QC;H0H0H0\r\n";
        let all = people(read_canada(list.as_bytes()));
        assert_eq!(all[0].call, "VA9ZZZ");
        assert_eq!(all[0].name, "Test Club of Testville");
        assert_eq!(
            (all[1].name.as_str(), all[1].state.as_str()),
            ("John", "NS")
        );
        assert_eq!(all[1].class, "Basic, Advanced, Morse 12 wpm");
        assert_eq!(
            all[1].mail.lines(),
            [
                "John B. Doe",
                "1 Main St",
                "TESTVILLE, NS B4E 2X8",
                "Canada"
            ]
        );
        assert!(read_canada("<html>".as_bytes()).is_err());
    }

    #[test]
    fn reads_the_licenses_of_the_usa() {
        let headers = "HD|1|1||KZ9ZZZ|A|HA|12/23/2024|12/23/2034|||\nHD|2|2||KZ9ZZY|E|HA|12/23/2014|12/23/2024|||\n\
            HD|3|3||WZ9ZZZ|A|HV|01/02/2020|01/02/2030|||\n";
        let classes = "AM|1|||KZ9ZZZ|G|D|2||||||||KZ8ZZZ|T|\nAM|3|||WZ9ZZZ|||2|||||||||\n";
        let names = "EN|1|||KZ9ZZZ|L|L1|Doe, John A|John|A|Doe||||||NEWTOWN|CT|061111234|12||000|1|I||||||\n\
            EN|2|||KZ9ZZY|L|L1|Doe, Jane|Jane||Doe|||||1 Main St|NEWTOWN|CT|06111|||000|1|I||||||\n\
            EN|3|||WZ9ZZZ|L|L1|TEST CLUB||||||||1 Main St|NEWTOWN|CT|06111||John Doe|000|1|B||||||\n";
        let all = people(read_usa(
            headers.as_bytes(),
            classes.as_bytes(),
            names.as_bytes(),
        ));
        // Without the one that has ended.
        assert_eq!(all.len(), 2);
        let john = &all[0];
        assert_eq!(
            (john.name.as_str(), john.class.as_str()),
            ("John", "General")
        );
        assert_eq!(
            (john.previous.as_str(), john.expires.as_str()),
            ("KZ8ZZZ", "2034-12-23")
        );
        assert_eq!(john.mail.lines()[1], "PO Box 12");
        assert_eq!(john.mail.lines()[2], "NEWTOWN, CT 06111-1234");
        assert_eq!(all[1].name, "TEST CLUB");
    }

    #[test]
    fn reads_tables_of_anybody() {
        let all = people(read_table(
            b"Call;Name;QTH;Locator;Born\nQ1ABC;Maria Example;\"Test; stadt\";JO40;1980-05-04\nnonsense;x;y;z;\nQ1ABC;Mia;;;\n",
        ));
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].name, "Mia");
        let all = people(read_table(
            b"!!Order!!,Call,Name,Loc1,Sect,UserText\n# made up\nQ2ABC,John,FN31,CT,Runs QRP\n",
        ));
        assert_eq!(
            (
                all[0].grid.as_str(),
                all[0].section.as_str(),
                all[0].comment.as_str()
            ),
            ("FN31", "CT", "Runs QRP")
        );
        let all = people(read_table(
            b"<EOH><CALL:5>Q3ABC<NAME:4>Anna<ADDRESS:9>One\r\nTwo\n<EOR>",
        ));
        assert_eq!(all[0].name, "Anna");
        assert_eq!(all[0].mail.lines(), ["One", "Two"]);
        for wrong in ["", "nothing", "a,b\n1,2", "Call,Name\n,"] {
            assert!(read_table(wrong.as_bytes()).is_err(), "{wrong}");
        }
        assert_eq!(born("04.05.1980"), Some(1980));
    }

    #[test]
    fn a_line_keeps_everything() {
        let person = Person {
            call: "Q1ABC".into(),
            name: "Maria".into(),
            qsl_note: "via DL0XYZ or bureau".into(),
            manager: "DL0XYZ".into(),
            born: Some(1980),
            cq: Some(14),
            mail: Mail {
                name: "Maria\tExample".into(),
                street: "Test Road".into(),
                state: "HE".into(),
                ..Mail::default()
            },
            ..Person::default()
        };
        let back = Person::from_line(&person.to_line()).unwrap();
        assert_eq!(back.mail.name, "Maria Example");
        assert_eq!(back.mail.state, "HE");
        assert_eq!(
            (back.manager, back.qsl_note),
            (person.manager, person.qsl_note)
        );
        assert_eq!((back.born, back.cq), (Some(1980), Some(14)));
        assert_eq!(Person::from_line(""), None);
    }
}
