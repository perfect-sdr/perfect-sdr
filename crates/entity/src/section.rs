// SPDX-License-Identifier: MPL-2.0

//! The section of the ARRL for a county or a province. Callbooks do not say it.
//!
//! The counties are those of <https://www.arrl.org/section-boundaries>, the short names those of
//! <https://contests.arrl.org/contestmultipliers.php?a=wve>.

/// States with several sections: the state, the section and its counties. An empty list is the rest of the state.
const PARTS: &[(&str, &str, &str)] = &[
    (
        "PA",
        "EPA",
        "Adams,Berks,Bradford,Bucks,Carbon,Chester,Columbia,Cumberland,Dauphin,Delaware,Juniata,Lackawanna,Lancaster,Lebanon,Lehigh,Luzerne,Lycoming,Monroe,Montgomery,Montour,Northampton,Northumberland,Perry,Philadelphia,Pike,Schuylkill,Snyder,Sullivan,Susquehanna,Tioga,Union,Wayne,Wyoming,York",
    ),
    ("PA", "WPA", ""),
    (
        "NY",
        "NNY",
        "Clinton,Essex,Franklin,Fulton,Hamilton,Jefferson,Lewis,Montgomery,St Lawrence,Schoharie",
    ),
    (
        "NY",
        "ENY",
        "Albany,Columbia,Dutchess,Greene,Orange,Putnam,Rensselaer,Rockland,Saratoga,Schenectady,Sullivan,Ulster,Warren,Washington,Westchester",
    ),
    (
        "NY",
        "NLI",
        "Bronx,Kings,Nassau,New York,Queens,Richmond,Suffolk",
    ),
    ("NY", "WNY", ""),
    (
        "NJ",
        "SNJ",
        "Atlantic,Burlington,Camden,Cape May,Cumberland,Gloucester,Mercer,Ocean,Salem",
    ),
    ("NJ", "NNJ", ""),
    (
        "MA",
        "WMA",
        "Berkshire,Franklin,Hampden,Hampshire,Worcester",
    ),
    ("MA", "EMA", ""),
    (
        "WA",
        "WWA",
        "Clallam,Clark,Cowlitz,Grays Harbor,Island,Jefferson,King,Kitsap,Lewis,Mason,Pacific,Pierce,San Juan,Skagit,Skamania,Snohomish,Thurston,Wahkiakum,Whatcom",
    ),
    ("WA", "EWA", ""),
    ("CA", "EB", "Alameda,Contra Costa,Napa,Solano"),
    (
        "CA",
        "SV",
        "Alpine,Amador,Butte,Colusa,El Dorado,Glenn,Lassen,Modoc,Nevada,Placer,Plumas,Sacramento,Shasta,Sierra,Siskiyou,Sutter,Tehama,Trinity,Yolo,Yuba",
    ),
    (
        "CA",
        "SF",
        "Del Norte,Humboldt,Lake,Marin,Mendocino,San Francisco,Sonoma",
    ),
    (
        "CA",
        "SJV",
        "Calaveras,Fresno,Kern,Kings,Madera,Mariposa,Merced,Mono,San Joaquin,Stanislaus,Tulare,Tuolumne",
    ),
    (
        "CA",
        "SCV",
        "Monterey,San Benito,San Mateo,Santa Clara,Santa Cruz",
    ),
    ("CA", "LAX", "Los Angeles"),
    ("CA", "ORG", "Inyo,Orange,Riverside,San Bernardino"),
    ("CA", "SDG", "Imperial,San Diego"),
    ("CA", "SB", "San Luis Obispo,Santa Barbara,Ventura"),
    (
        "FL",
        "SFL",
        "Brevard,Broward,Collier,Glades,Hendry,Indian River,Lee,Martin,Miami-Dade,Monroe,Okeechobee,Osceola,Palm Beach,St Lucie",
    ),
    (
        "FL",
        "WCF",
        "Charlotte,DeSoto,Hardee,Highlands,Hillsborough,Manatee,Pasco,Pinellas,Polk,Sarasota",
    ),
    ("FL", "NFL", ""),
    (
        "TX",
        "NTX",
        "Anderson,Archer,Baylor,Bell,Bosque,Bowie,Brown,Camp,Cass,Cherokee,Clay,Collin,Comanche,Cooke,Coryell,Dallas,Delta,Denton,Eastland,Ellis,Erath,Falls,Fannin,Franklin,Freestone,Grayson,Gregg,Hamilton,Harrison,Henderson,Hill,Hood,Hopkins,Hunt,Jack,Johnson,Kaufman,Lamar,Lampasas,Limestone,McLennan,Marion,Mills,Montague,Morris,Nacogdoches,Navarro,Palo Pinto,Panola,Parker,Rains,Red River,Rockwall,Rusk,Shelby,Smith,Somervell,Stephens,Tarrant,Throckmorton,Titus,Upshur,Van Zandt,Wichita,Wilbarger,Wise,Wood,Young",
    ),
    (
        "TX",
        "WTX",
        "Andrews,Armstrong,Bailey,Borden,Brewster,Briscoe,Callahan,Carson,Castro,Childress,Cochran,Coke,Coleman,Collingsworth,Cottle,Crane,Crockett,Crosby,Culberson,Dallam,Dawson,Deaf Smith,Dickens,Donley,Ector,El Paso,Fisher,Floyd,Foard,Gaines,Garza,Glasscock,Gray,Hale,Hall,Hansford,Hardeman,Hartley,Haskell,Hemphill,Hockley,Howard,Hudspeth,Hutchinson,Irion,Jeff Davis,Jones,Kent,King,Knox,Lamb,Lipscomb,Loving,Lubbock,Lynn,Martin,Midland,Mitchell,Moore,Motley,Nolan,Ochiltree,Oldham,Parmer,Pecos,Potter,Presidio,Randall,Reagan,Reeves,Roberts,Runnels,Schleicher,Scurry,Shackelford,Sherman,Sterling,Stonewall,Sutton,Swisher,Taylor,Terrell,Terry,Tom Green,Upton,Ward,Wheeler,Winkler,Yoakum",
    ),
    ("TX", "STX", ""),
];

/// What is a section as a whole.
const WHOLE: &str = "CO IA KS MN MO ND NE SD CT ME NH RI VT DE AL GA KY NC SC TN VA AR LA MS NM OK AK AZ ID MT NV OR UT WY \
    MI OH WV IL IN WI PR VI";
const CANADA: &str = "AB BC MB NB NL NS PE QC SK";

/// Letters only, so that "St. Lawrence" and "Saint Lawrence County" are the same.
fn bare(county: &str) -> String {
    let small = county.to_lowercase();
    let small = small.trim().trim_end_matches(" county");
    let small = match small.strip_prefix("saint ") {
        Some(rest) => format!("st{rest}"),
        None => small.to_string(),
    };
    small.chars().filter(char::is_ascii_alphanumeric).collect()
}

/// The section of a station in this DXCC entity, with the state or province in two letters. Ontario has four sections
/// whose borders follow no list of counties, so it has none here.
pub fn section(dxcc: Option<u16>, state: &str, county: &str) -> Option<&'static str> {
    let state = state.trim().to_uppercase();
    let named = |all: &'static str| all.split_whitespace().find(|s| *s == state);
    match dxcc? {
        1 if ["YT", "NT", "NU"].contains(&state.as_str()) => Some("TER"),
        1 => named(CANADA),
        9 | 20 | 103 | 110 | 123 | 138 | 166 | 174 | 197 | 297 | 515 => Some("PAC"),
        43 | 202 => Some("PR"),
        105 | 182 | 285 => Some("VI"),
        6 => Some("AK"),
        291 if ["MD", "DC"].contains(&state.as_str()) => Some("MDC"),
        291 => {
            let county = bare(county.rsplit(',').next()?);
            let mut parts = PARTS.iter().filter(|p| p.0 == state).peekable();
            if parts.peek().is_none() {
                return named(WHOLE);
            }
            // Without a county nobody knows which one it is.
            let found = parts.find(|p| p.2.is_empty() || p.2.split(',').any(|c| bare(c) == county));
            found.filter(|_| !county.is_empty()).map(|p| p.1)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_sections() {
        for (dxcc, state, county, found) in [
            (291, "CT", "", Some("CT")),
            (291, "NY", "NY,St. Lawrence", Some("NNY")),
            (291, "NY", "Saint Lawrence County", Some("NNY")),
            (291, "NY", "Erie", Some("WNY")),
            (291, "NY", "", None),
            (291, "tx", "DeWitt", Some("STX")),
            (291, "MD", "", Some("MDC")),
            (110, "HI", "", Some("PAC")),
            (1, "QC", "", Some("QC")),
            (1, "NU", "", Some("TER")),
            (1, "ON", "", None),
            (230, "BE", "", None),
        ] {
            assert_eq!(
                section(Some(dxcc), state, county),
                found,
                "{state} {county}"
            );
        }
        assert_eq!(section(None, "CT", ""), None);
    }
}
