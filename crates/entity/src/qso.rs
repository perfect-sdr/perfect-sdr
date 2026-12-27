// SPDX-License-Identifier: MPL-2.0

//! A contact with everything that can count for an award.

use std::borrow::Cow;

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

    /// Whether they have one in common.
    pub fn meets(self, other: Proofs) -> bool {
        self.0 & other.0 != 0
    }
}

/// What can be collected.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Kind {
    /// DXCC entities, by number.
    #[default]
    Entity,
    /// The countries of the WAE award, by prefix.
    European,
    /// The countries of CQ in the whole world, by prefix: those of DXCC, and some islands and places by themselves.
    CqCountry,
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
    /// Cities, districts and wards of Japan, by their JCC, JCG and Ku numbers, and all three together.
    Jcc,
    Jcg,
    Ku,
    Aja,
    /// The ten call areas of Japan.
    JapanArea,
    /// What stands in a field of ADIF, which the award names.
    Field,
}

impl Kind {
    const NAMES: [(&'static str, Kind); 26] = [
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
        ("cq_country", Kind::CqCountry),
        ("jcc", Kind::Jcc),
        ("jcg", Kind::Jcg),
        ("ku", Kind::Ku),
        ("aja", Kind::Aja),
        ("japan_area", Kind::JapanArea),
        ("field", Kind::Field),
    ];

    pub fn named(name: &str) -> Option<Self> {
        Self::NAMES.iter().find(|n| n.0 == name).map(|n| n.1)
    }

    /// The name in a file.
    pub fn name(self) -> &'static str {
        let own = Self::NAMES.iter().find(|n| n.1 == self);
        own.map_or("", |n| n.0)
    }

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
    cq_country: Option<String>,
    cq: Option<u8>,
    itu: Option<u8>,
    continent: String,
    proved: Proofs,
    credits: Vec<Credit>,
}

/// An entry of the fields for credits, such as "DXCC:card&lotw".
#[derive(Clone, Debug, PartialEq)]
struct Credit {
    name: String,
    /// With what it was confirmed, if that is said.
    proofs: Proofs,
    granted: bool,
}

fn credits(text: &str, granted: bool) -> impl Iterator<Item = Credit> {
    let one = move |t: &str| {
        let (name, proofs) = t.split_once(':').unwrap_or((t, ""));
        let proof = |t: &str| {
            let named = |p: &Proof| p.label().eq_ignore_ascii_case(t.trim());
            Proof::ALL.into_iter().find(named)
        };
        let proofs: Vec<Proof> = proofs.split('&').filter_map(proof).collect();
        Credit {
            name: name.trim().to_uppercase(),
            proofs: Proofs::of(&proofs),
            granted,
        }
    };
    text.split(',').map(one).filter(|c| !c.name.is_empty())
}

/// The digits of a number in a text such as "JCC 0101" or "0101 Sapporo".
fn first_number(text: &str) -> &str {
    let start = text
        .find(|c: char| c.is_ascii_digit())
        .unwrap_or(text.len());
    let rest = &text[start..];
    let end = rest.find(|c: char| !c.is_ascii_digit());
    &rest[..end.unwrap_or(rest.len())]
}

/// The call area of a prefecture, by its number. A station can have kept the callsign from another one.
fn japan_area(prefecture: &str) -> Option<&'static str> {
    Some(match prefecture.trim().parse::<u8>().ok()? {
        1 => "8",
        2..=7 => "7",
        8 | 9 => "0",
        10..=17 => "1",
        18..=21 => "2",
        22..=27 => "3",
        28..=30 => "9",
        31..=35 => "4",
        36..=39 => "5",
        40..=47 => "6",
        _ => return None,
    })
}

/// The references in a field, which can have several with commas between, and the state behind an @.
fn references(text: &str) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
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
        // Where it was on the day of the contact.
        let (call, day) = (contact.get("CALL"), contact.get("QSO_DATE").trim().parse());
        let found = match day {
            Ok(day) => countries.find_on(call, day),
            Err(_) => countries.find(call),
        };
        let found = found.filter(|p| said.is_none_or(|n| n == p.entity.number));
        let entity = said.or(found.map(|p| p.entity.number));
        // Only the country is known, not where in it.
        let whole = entity.and_then(|n| countries.known(n));
        let continent = match contact.get("CONT").trim() {
            "" => found
                .map(|p| p.continent)
                .or(whole.map(|e| e.continent.as_str())),
            said => Some(said),
        };
        let continent = continent.unwrap_or_default().to_uppercase();
        let part = found.and_then(|p| p.part).filter(|p| p.continent == "EU");
        // One that is gone keeps its number, because a country of today may have its prefix.
        let today = entity.and_then(|n| countries.entity(n));
        let european = part.or(today.filter(|e| e.continent == "EU"));
        let cq_country = match found.and_then(|p| p.part).or(today) {
            Some(country) => Some(country.prefix.clone()),
            None => entity.map(|n| n.to_string()),
        };
        let proved = |p: &Proof| matches!(contact.get(p.field()).trim(), "Y" | "V" | "y" | "v");
        let proved: Vec<Proof> = Proof::ALL.into_iter().filter(proved).collect();
        let granted = credits(contact.get("CREDIT_GRANTED"), true);
        let credits = granted.chain(credits(contact.get("CREDIT_SUBMITTED"), false));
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
            cq_country,
            proved: Proofs::of(&proved),
            credits: credits.collect(),
            contact,
        }
    }

    /// Whether the other station confirmed it in this way.
    pub fn has(&self, proof: Proof) -> bool {
        self.proved.has(proof)
    }

    /// Whether it was confirmed in one of these ways.
    pub fn has_any(&self, proofs: Proofs) -> bool {
        self.proved.meets(proofs)
    }

    /// Whether an award whose credits begin like this was already given for it.
    pub fn has_credit(&self, award: &str) -> bool {
        self.granted(award).next().is_some()
    }

    /// Whether the sponsor gave credit for one of these confirmations, and said so.
    pub(crate) fn has_credit_by(&self, award: &str, proofs: Proofs) -> bool {
        self.granted(award).any(|c| c.proofs.meets(proofs))
    }

    fn granted(&self, award: &str) -> impl Iterator<Item = &Credit> {
        self.credits.iter().filter(move |c| {
            let rest = c.name.strip_prefix(award);
            c.granted && rest.is_some_and(|r| r.is_empty() || r.starts_with('_'))
        })
    }

    /// Whether credit was asked for or given at all.
    pub(crate) fn has_credits(&self) -> bool {
        !self.credits.is_empty()
    }

    /// Whether this credit was given, or asked for.
    pub(crate) fn names_credit(&self, credit: &str, granted: bool) -> bool {
        let same = |c: &Credit| c.granted == granted && c.name.eq_ignore_ascii_case(credit);
        self.credits.iter().any(same)
    }

    /// A field as it counts: what follows from the callsign is there too, and the band is as the app writes it.
    pub fn value(&self, field: &str) -> Cow<'_, str> {
        let number = |n: Option<u8>| n.map_or(String::new(), |n| n.to_string());
        match field {
            "BAND" => self.band.unwrap_or_default().into(),
            "MODE" => self.contact.mode().into(),
            "CONT" => self.continent.as_str().into(),
            "DXCC" => self.entity.map_or(String::new(), |n| n.to_string()).into(),
            "CQZ" => number(self.cq).into(),
            "ITUZ" => number(self.itu).into(),
            _ => self.contact.get(field).into(),
        }
    }

    /// Grid squares with 2, 4 or 6 places. Squares that are not known so exactly are left out.
    pub fn grids(&self, own: bool, places: usize) -> Vec<String> {
        let fields = match own {
            true => ["MY_GRIDSQUARE", "MY_VUCC_GRIDS"],
            false => ["GRIDSQUARE", "VUCC_GRIDS"],
        };
        let square = |t: String| {
            let cut = t.get(..places)?;
            let is = cut.bytes().enumerate().all(|(i, c)| match i {
                0 | 1 => (b'A'..=b'R').contains(&c),
                2 | 3 => c.is_ascii_digit(),
                _ => (b'A'..=b'X').contains(&c),
            });
            is.then(|| cut.to_string())
        };
        let mut all: Vec<String> = fields
            .into_iter()
            .flat_map(|name| references(self.contact.get(name)))
            .filter_map(square)
            .collect();
        all.sort();
        all.dedup();
        all
    }

    /// What stands in a field, in capitals. Commas and semicolons separate several.
    pub fn listed(&self, field: &str) -> Vec<String> {
        let text = self.value(field);
        let one = |t: &str| t.trim().to_uppercase();
        let all = text.split([',', ';']).map(one);
        all.filter(|t| !t.is_empty() && t != "0").collect()
    }

    /// As 20261224.
    pub fn day(&self) -> &str {
        self.contact.get("QSO_DATE")
    }

    /// What this contact is worth for a collection. Mostly one thing or none.
    pub fn keys(&self, kind: Kind) -> Vec<String> {
        let field = |name: &str| references(self.contact.get(name));
        // Logs without the newer fields of ADIF have them in the two for everything.
        let sig = |name: &str, [sig, info]: [&str; 2], program: &str| {
            let all = field(name);
            let is_there = |t: &str| t.trim().eq_ignore_ascii_case(program);
            match all.is_empty() && is_there(self.contact.get(sig)) {
                true => field(info),
                false => all,
            }
        };
        let (theirs, own) = (["SIG", "SIG_INFO"], ["MY_SIG", "MY_SIG_INFO"]);
        // Digits of a number of Japan, if it has so many.
        let japan = |fits: fn(&str) -> Option<&str>| {
            let is_there = self.entity == Some(339);
            let number = first_number(self.contact.get("CNTY"));
            let found = is_there.then(|| fits(number)).flatten();
            found.map(String::from).into_iter().collect()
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
            Kind::Grid => self.grids(false, 4),
            Kind::Iota => field("IOTA"),
            Kind::Pota => sig("POTA_REF", theirs, "POTA"),
            Kind::Sota => sig("SOTA_REF", theirs, "SOTA"),
            Kind::Wwff => sig("WWFF_REF", theirs, "WWFF"),
            Kind::Dok => field("DARC_DOK"),
            Kind::Prefix => prefix(self.contact.get("CALL")).into_iter().collect(),
            Kind::Call => field("CALL"),
            Kind::OwnPota => sig("MY_POTA_REF", own, "POTA"),
            Kind::OwnSota => sig("MY_SOTA_REF", own, "SOTA"),
            Kind::OwnWwff => sig("MY_WWFF_REF", own, "WWFF"),
            Kind::OwnGrid => self.grids(true, 4),
            Kind::CqCountry => self.cq_country.iter().cloned().collect(),
            // The wards of Tokyo are cities for this, those of the others belong to their city.
            Kind::Jcc => japan(|n| match n.len() {
                4 => Some(n),
                6 if n.starts_with("10") => Some(n),
                6 => n.get(..4),
                _ => None,
            }),
            Kind::Jcg => japan(|n| (n.len() == 5).then_some(n)),
            Kind::Ku => japan(|n| (n.len() == 6 && !n.starts_with("10")).then_some(n)),
            Kind::Aja => japan(|n| (4..=6).contains(&n.len()).then_some(n)),
            Kind::JapanArea if self.entity != Some(339) => Vec::new(),
            Kind::JapanArea => {
                let place = [
                    self.contact.get("STATE"),
                    self.contact.get("CNTY").get(..2).unwrap_or(""),
                ];
                let area = place.into_iter().find_map(japan_area).map(String::from);
                // 7K1 to 7N4 and 8J1 are written another way: the first four are all in area 1.
                let of_call = || {
                    let prefix = prefix(self.contact.get("CALL"))?;
                    match prefix.as_bytes() {
                        [b'7', b'K'..=b'N', ..] => Some("1".to_string()),
                        [.., digit] if digit.is_ascii_digit() => Some((*digit as char).to_string()),
                        _ => None,
                    }
                };
                area.or_else(of_call).into_iter().collect()
            }
            Kind::Field => Vec::new(),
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
        assert_eq!(q.grids(false, 2), ["FN"]);
        assert_eq!(q.grids(false, 6), ["FN31PR"]);
    }

    #[test]
    fn knows_the_countries_of_cq() {
        let of = |text: &str| qso(text).keys(Kind::CqCountry).join(" ");
        assert_eq!(of("CALL=IT9ABC"), "IT9");
        assert_eq!(qso("CALL=IT9ABC").keys(Kind::Entity), ["248"]);
        assert_eq!(of("CALL=IG9A"), "IG9");
        assert_eq!(of("CALL=I1ABC"), "I");
        assert_eq!(of("CALL=W1AW"), "K");
        assert_eq!(of("CALL=Y21AA DXCC=229"), "229");
    }

    #[test]
    fn knows_the_numbers_of_japan() {
        let of = |kind, text: &str| qso(text).keys(kind).join(" ");
        assert_eq!(of(Kind::Jcc, "CALL=JA8ABC CNTY=0101"), "0101");
        assert_eq!(of(Kind::Jcc, "CALL=JA8ABC CNTY=010102"), "0101");
        assert_eq!(of(Kind::Jcc, "CALL=JA1ABC CNTY=100101"), "100101");
        assert_eq!(of(Kind::Ku, "CALL=JA1ABC CNTY=100101"), "");
        assert_eq!(of(Kind::Ku, "CALL=JA8ABC CNTY=JCC010102"), "010102");
        assert_eq!(of(Kind::Jcg, "CALL=JA8ABC CNTY=01001"), "01001");
        assert_eq!(of(Kind::Jcc, "CALL=JA8ABC CNTY=01001"), "");
        assert_eq!(of(Kind::Aja, "CALL=JA8ABC CNTY=01001"), "01001");
        assert_eq!(of(Kind::Jcc, "CALL=DL1ABC CNTY=0101"), "");
        for (text, area) in [
            ("CALL=JA3ABC", "3"),
            ("CALL=7M4ABC", "1"),
            ("CALL=JA1ABC STATE=01", "8"),
            ("CALL=JA1ABC/3", "3"),
            ("CALL=DL3ABC", ""),
        ] {
            assert_eq!(of(Kind::JapanArea, text), area, "{text}");
        }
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
