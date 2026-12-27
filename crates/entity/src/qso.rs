// SPDX-License-Identifier: MPL-2.0

//! A contact with everything that can count for an award.

use perfect_sdr_logbook::Contact;

use crate::country::{Countries, prefix};

/// The bands that awards know, as the app writes them, from long to short waves.
pub const BANDS: [&str; 24] = [
    "2190 m", "630 m", "160 m", "80 m", "60 m", "40 m", "30 m", "20 m", "17 m", "15 m", "12 m",
    "10 m", "6 m", "4 m", "2 m", "1.25 m", "70 cm", "33 cm", "23 cm", "13 cm", "9 cm", "6 cm",
    "3 cm", "1.25 cm",
];

/// Stands for the band of all contacts through satellites.
pub const SATELLITE: &str = "Satellite";

/// "20m", "20 M" and "20 m" are the same.
pub fn band_name(text: &str) -> Option<&'static str> {
    let bare = |t: &str| t.replace(' ', "").to_lowercase();
    let wanted = bare(text);
    let all = BANDS.into_iter().chain([SATELLITE]);
    all.into_iter().find(|b| bare(b) == wanted)
}

/// The three kinds of modes that awards tell apart.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub enum Class {
    Phone,
    Cw,
    Digital,
}

impl Class {
    pub const ALL: [Class; 3] = [Class::Phone, Class::Cw, Class::Digital];

    pub fn label(self) -> &'static str {
        match self {
            Class::Phone => "Phone",
            Class::Cw => "CW",
            Class::Digital => "Digital",
        }
    }

    pub fn named(text: &str) -> Option<Self> {
        let named = |c: &Class| c.label().eq_ignore_ascii_case(text.trim());
        Self::ALL.into_iter().find(named)
    }

    /// Of a mode, as ADIF or a receiver calls it.
    pub fn of(mode: &str) -> Option<Self> {
        match mode.trim().to_uppercase().as_str() {
            "" => None,
            "CW" | "CWR" | "PCW" => Some(Class::Cw),
            "SSB" | "USB" | "LSB" | "AM" | "FM" | "NFM" | "WFM" | "DIGITALVOICE" | "DV" | "DMR"
            | "C4FM" | "DSTAR" | "FREEDV" | "PHONE" => Some(Class::Phone),
            _ => Some(Class::Digital),
        }
    }
}

/// The single modes that awards tell apart. The names are those of ADIF.
pub const MODES: [&str; 28] = [
    "SSB",
    "AM",
    "FM",
    "DV",
    "CW",
    "RTTY",
    "SSTV",
    "ATV",
    "FAX",
    "PSK",
    "FT8",
    "FT4",
    "FT2",
    "JT65",
    "JT9",
    "JT4",
    "JTDX",
    "Q65",
    "MSK144",
    "FSK441",
    "FST4",
    "JS8",
    "MFSK",
    "OLIVIA",
    "CONTESTIA",
    "HELL",
    "PACKET",
    "VARA",
];

/// The single mode of a mode, as ADIF or a receiver calls it: "USB" is "SSB", and "PSK31" is "PSK".
pub fn mode_name(text: &str) -> Option<&'static str> {
    let text = text.trim().to_uppercase();
    let name = match text.as_str() {
        "USB" | "LSB" => "SSB",
        "NFM" | "WFM" => "FM",
        "DIGITALVOICE" | "DMR" | "C4FM" | "DSTAR" | "D-STAR" | "FREEDV" | "M17" => "DV",
        "CWR" | "PCW" => "CW",
        "PKT" | "AX.25" => "PACKET",
        "HFSK" | "ASCI" => "RTTY",
        text if text.starts_with("PSK") || text.starts_with("QPSK") || text.starts_with("BPSK") => {
            "PSK"
        }
        text => MODES.into_iter().find(|m| {
            // Kinds of a mode have a number behind the name, as JT65B or OLIVIA 8/500.
            let rest = text.strip_prefix(m);
            rest.is_some_and(|r| r.is_empty() || m.len() > 3 && !r.starts_with('-'))
        })?,
    };
    MODES.into_iter().find(|m| *m == name)
}

/// A way in which the other station confirmed a contact.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Proof {
    Card,
    Lotw,
    Eqsl,
    /// The logbook of DARC.
    Dcl,
}

impl Proof {
    pub const ALL: [Proof; 4] = [Proof::Card, Proof::Lotw, Proof::Eqsl, Proof::Dcl];

    pub fn label(self) -> &'static str {
        match self {
            Proof::Card => "card",
            Proof::Lotw => "LoTW",
            Proof::Eqsl => "eQSL",
            Proof::Dcl => "DCL",
        }
    }

    fn field(self) -> &'static str {
        match self {
            Proof::Card => "QSL_RCVD",
            Proof::Lotw => "LOTW_QSL_RCVD",
            Proof::Eqsl => "EQSL_QSL_RCVD",
            Proof::Dcl => "DCL_QSL_RCVD",
        }
    }
}

/// A choice of ways to confirm a contact.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct Proofs(u8);

impl Proofs {
    pub fn of(proofs: &[Proof]) -> Self {
        Self(proofs.iter().fold(0, |all, p| all | 1 << *p as u8))
    }

    pub fn has(self, proof: Proof) -> bool {
        self.0 & (1 << proof as u8) != 0
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// With this one switched on or off.
    pub fn with(self, proof: Proof, on: bool) -> Self {
        let bit = 1 << proof as u8;
        Self(if on { self.0 | bit } else { self.0 & !bit })
    }

    pub fn iter(self) -> impl Iterator<Item = Proof> {
        Proof::ALL.into_iter().filter(move |p| self.has(*p))
    }
}

/// What can be collected.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    /// DXCC entities, by number.
    Entity,
    /// The countries of the WAE award, by prefix.
    European,
    CqZone,
    ItuZone,
    Continent,
    State,
    County,
    Grid,
    Iota,
    Pota,
    Sota,
    Wwff,
    Dok,
    Prefix,
    Call,
    OwnPota,
    OwnSota,
    OwnWwff,
    OwnGrid,
}

impl Kind {
    const NAMES: [(&'static str, Kind); 19] = [
        ("entity", Kind::Entity),
        ("european", Kind::European),
        ("cq_zone", Kind::CqZone),
        ("itu_zone", Kind::ItuZone),
        ("continent", Kind::Continent),
        ("state", Kind::State),
        ("county", Kind::County),
        ("grid", Kind::Grid),
        ("iota", Kind::Iota),
        ("pota", Kind::Pota),
        ("sota", Kind::Sota),
        ("wwff", Kind::Wwff),
        ("dok", Kind::Dok),
        ("prefix", Kind::Prefix),
        ("call", Kind::Call),
        ("own_pota", Kind::OwnPota),
        ("own_sota", Kind::OwnSota),
        ("own_wwff", Kind::OwnWwff),
        ("own_grid", Kind::OwnGrid),
    ];

    pub fn named(name: &str) -> Option<Self> {
        Self::NAMES.iter().find(|n| n.0 == name).map(|n| n.1)
    }

    /// The names in the files, to choose from.
    pub fn all_names() -> Vec<&'static str> {
        Self::NAMES.map(|n| n.0).to_vec()
    }

    /// All names, for messages.
    pub fn names() -> String {
        Self::NAMES.map(|n| n.0).join(", ")
    }
}

/// A contact, and what follows from its callsign.
#[derive(Clone, Debug)]
pub struct Qso {
    pub id: String,
    pub contact: Contact,
    /// One of [`BANDS`], or [`SATELLITE`].
    pub band: Option<&'static str>,
    pub class: Option<Class>,
    /// One of [`MODES`].
    pub mode: Option<&'static str>,
    /// The day as 20261224, or 0.
    pub date: u32,
    /// Date and time as 20261224214700, to sort by.
    pub at: u64,
    /// Through a repeater on the ground or the internet, which no award takes.
    pub relayed: bool,
    pub entity: Option<u16>,
    european: Option<String>,
    cq: Option<u8>,
    itu: Option<u8>,
    continent: String,
}

/// The references in a field, which can have several with commas between, and the state behind an @.
fn references(text: &str) -> Vec<String> {
    let one = |t: &str| {
        t.split('@')
            .next()
            .unwrap_or_default()
            .trim()
            .to_uppercase()
    };
    text.split([',', ';'])
        .map(one)
        .filter(|t| !t.is_empty())
        .collect()
}

impl Qso {
    pub fn new(id: &str, contact: Contact, countries: &Countries) -> Self {
        let number = |name: &str, most: u8| {
            let number = contact.get(name).trim().parse::<u8>().ok();
            number.filter(|n| (1..=most).contains(n))
        };
        // What the logbook says is right; somebody may have corrected it.
        let said = contact
            .get("DXCC")
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|n| *n > 0);
        let found = countries.find(contact.get("CALL"));
        let found = found.filter(|p| said.is_none_or(|n| n == p.entity.number));
        let entity = said.or(found.map(|p| p.entity.number));
        // Only the country is known, not where in it.
        let whole = entity.and_then(|n| countries.entity(n));
        let continent = match contact.get("CONT").trim() {
            "" => found
                .map(|p| p.continent)
                .or(whole.map(|e| e.continent.as_str())),
            said => Some(said),
        };
        let continent = continent.unwrap_or_default().to_uppercase();
        let part = found.and_then(|p| p.part).filter(|p| p.continent == "EU");
        let european = part.or(whole.filter(|e| e.continent == "EU"));
        let way = contact.get("PROP_MODE").trim().to_uppercase();
        let digits = |name: &str, places: usize| {
            let text = contact.get(name).trim();
            let number = text.parse::<u64>().ok().filter(|_| text.len() <= places);
            number.map_or(0, |n| n * 10_u64.pow((places - text.len()) as u32))
        };
        let date = digits("QSO_DATE", 8);
        let satellite = way == "SAT" || !contact.get("SAT_NAME").is_empty();
        Self {
            id: id.into(),
            band: match satellite {
                true => Some(SATELLITE),
                false => band_name(&contact.band()),
            },
            class: Class::of(contact.get("MODE")).or(Class::of(contact.mode())),
            mode: mode_name(contact.mode()).or(mode_name(contact.get("MODE"))),
            date: date as u32,
            at: date * 1_000_000 + digits("TIME_ON", 6),
            relayed: matches!(way.as_str(), "RPT" | "ECH" | "INTERNET"),
            entity,
            european: european.map(|e| e.prefix.clone()),
            cq: number("CQZ", 40)
                .or(found.map(|p| p.cq))
                .or(whole.map(|e| e.cq)),
            itu: number("ITUZ", 90)
                .or(found.map(|p| p.itu))
                .or(whole.map(|e| e.itu)),
            continent,
            contact,
        }
    }

    /// Whether the other station confirmed it in this way.
    pub fn has(&self, proof: Proof) -> bool {
        matches!(
            self.contact.get(proof.field()).trim(),
            "Y" | "V" | "y" | "v"
        )
    }

    /// Whether it was confirmed in one of these ways.
    pub fn has_any(&self, proofs: Proofs) -> bool {
        proofs.iter().any(|p| self.has(p))
    }

    /// Whether an award whose credits begin like this was already given for it.
    pub fn has_credit(&self, award: &str) -> bool {
        let granted = self.contact.get("CREDIT_GRANTED").to_uppercase();
        granted.split(',').any(|c| {
            let name = c.split(':').next().unwrap_or_default().trim();
            name.strip_prefix(award)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('_'))
        })
    }

    /// Whether credit for such an award was asked for or given. `field` is that of ADIF.
    pub(crate) fn names_credit(&self, field: &str, credit: &str) -> bool {
        let all = self.contact.get(field);
        !all.is_empty()
            && all.split(',').any(|c| {
                let name = c.split(':').next().unwrap_or_default().trim();
                name.eq_ignore_ascii_case(credit)
            })
    }

    /// As 20261224.
    pub fn day(&self) -> &str {
        self.contact.get("QSO_DATE")
    }

    /// What this contact is worth for a collection. Mostly one thing or none.
    pub fn keys(&self, kind: Kind) -> Vec<String> {
        let field = |name: &str| references(self.contact.get(name));
        // Logs without the newer fields of ADIF have them in the two for everything.
        let sig = |name: &str, own: &str, program: &str| {
            let mut all = field(name);
            let of = |part: &str| {
                self.contact
                    .get(&format!("{own}{part}"))
                    .trim()
                    .to_uppercase()
            };
            if all.is_empty() && of("SIG") == program {
                all = references(&of("SIG_INFO"));
            }
            all
        };
        let squares = |texts: Vec<String>| -> Vec<String> {
            let square = |t: &String| {
                let four = t.get(..4)?.to_string();
                let b = four.as_bytes();
                let is = b[..2].iter().all(|c| (b'A'..=b'R').contains(c))
                    && b[2..].iter().all(u8::is_ascii_digit);
                is.then_some(four)
            };
            let mut all: Vec<String> = texts.iter().filter_map(square).collect();
            all.sort();
            all.dedup();
            all
        };
        let number = |n: Option<u8>| n.iter().map(u8::to_string).collect();
        match kind {
            Kind::Entity => self.entity.iter().map(u16::to_string).collect(),
            Kind::European => self.european.iter().cloned().collect(),
            Kind::CqZone => number(self.cq),
            Kind::ItuZone => number(self.itu),
            Kind::Continent => Some(self.continent.clone())
                .filter(|c| !c.is_empty())
                .into_iter()
                .collect(),
            Kind::State => field("STATE"),
            // Such as "MA,Middlesex", one county with a comma.
            Kind::County => {
                let county = self.contact.get("CNTY").trim().to_uppercase();
                Some(county).filter(|c| !c.is_empty()).into_iter().collect()
            }
            Kind::Grid => squares([field("GRIDSQUARE"), field("VUCC_GRIDS")].concat()),
            Kind::Iota => field("IOTA"),
            Kind::Pota => sig("POTA_REF", "", "POTA"),
            Kind::Sota => sig("SOTA_REF", "", "SOTA"),
            Kind::Wwff => sig("WWFF_REF", "", "WWFF"),
            Kind::Dok => field("DARC_DOK"),
            Kind::Prefix => prefix(self.contact.get("CALL")).into_iter().collect(),
            Kind::Call => field("CALL"),
            Kind::OwnPota => sig("MY_POTA_REF", "MY_", "POTA"),
            Kind::OwnSota => sig("MY_SOTA_REF", "MY_", "SOTA"),
            Kind::OwnWwff => sig("MY_WWFF_REF", "MY_", "WWFF"),
            Kind::OwnGrid => squares([field("MY_GRIDSQUARE"), field("MY_VUCC_GRIDS")].concat()),
        }
    }
}

#[cfg(test)]
pub(crate) mod test {
    use super::*;

    /// A contact with these fields, such as `CALL=DL1ABC BAND=20m`.
    pub fn qso(text: &str) -> Qso {
        let mut contact = Contact::default();
        for (name, value) in text.split_whitespace().filter_map(|w| w.split_once('=')) {
            contact.set(name, value);
        }
        thread_local! {
            static COUNTRIES: Countries = Countries::default();
        }
        COUNTRIES.with(|c| Qso::new(text, contact, c))
    }

    #[test]
    fn reads_what_counts() {
        let q = qso(
            "CALL=TA1ABC BAND=20m MODE=FT8 QSL_RCVD=N LOTW_QSL_RCVD=V CREDIT_GRANTED=DXCC:card&lotw,WAS_BAND",
        );
        assert_eq!(
            (q.entity, q.band, q.class),
            (Some(390), Some("20 m"), Some(Class::Digital))
        );
        assert_eq!(q.keys(Kind::European), ["TA1"]);
        assert_eq!(q.keys(Kind::Continent), ["EU"]);
        assert_eq!(q.keys(Kind::CqZone), ["20"]);
        assert!(q.has(Proof::Lotw) && !q.has(Proof::Card));
        assert!(q.has_credit("DXCC") && q.has_credit("WAS") && !q.has_credit("DX"));
    }

    #[test]
    fn believes_the_logbook_more_than_the_callsign() {
        let q = qso("CALL=W1AW DXCC=6 CQZ=99 STATE=ak");
        assert_eq!(q.entity, Some(6));
        assert_eq!(q.keys(Kind::CqZone), ["1"]);
        assert_eq!(q.keys(Kind::State), ["AK"]);
        // One that does not exist any more.
        assert_eq!(qso("CALL=Y21AA DXCC=229").keys(Kind::Entity), ["229"]);
        assert_eq!(qso("CALL=DL1ABC/MM").entity, None);
    }

    #[test]
    fn finds_references_in_old_and_new_fields() {
        let q = qso("CALL=W1AW POTA_REF=us-0001@US-ME,US-0002 MY_SIG=pota MY_SIG_INFO=DE-0001");
        assert_eq!(q.keys(Kind::Pota), ["US-0001", "US-0002"]);
        assert_eq!(q.keys(Kind::OwnPota), ["DE-0001"]);
        assert_eq!(q.keys(Kind::Sota), Vec::<String>::new());
        let q = qso("CALL=W1AW GRIDSQUARE=fn31pr VUCC_GRIDS=FN31,FN32,XX99,F VUCC=1");
        assert_eq!(q.keys(Kind::Grid), ["FN31", "FN32"]);
    }

    #[test]
    fn a_satellite_is_a_band_and_a_repeater_is_none() {
        assert_eq!(
            qso("CALL=W1AW BAND=70cm SAT_NAME=SO-50").band,
            Some(SATELLITE)
        );
        assert!(qso("CALL=W1AW BAND=2m PROP_MODE=RPT").relayed);
        assert_eq!(qso("CALL=W1AW FREQ=98.8").band, None);
        assert_eq!(band_name("20M"), Some("20 m"));
        assert_eq!(Class::of("nfm"), Some(Class::Phone));
        assert_eq!(Class::of("RTTY"), Some(Class::Digital));
        for (mode, name) in [
            ("usb", Some("SSB")),
            ("PSK31", Some("PSK")),
            ("OLIVIA 8/500", Some("OLIVIA")),
            ("JT65B", Some("JT65")),
            ("FT4", Some("FT4")),
            ("AMTORFEC", None),
            ("", None),
        ] {
            assert_eq!(mode_name(mode), name, "{mode}");
        }
        let q = qso("CALL=W1AW QSO_DATE=20261224 TIME_ON=2147 MODE=MFSK SUBMODE=FT4");
        assert_eq!((q.at, q.mode), (20261224214700, Some("FT4")));
    }
}
