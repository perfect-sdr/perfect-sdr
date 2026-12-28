// SPDX-License-Identifier: MPL-2.0

//! Names of islands, parks and summits. They come from files that a person loads for own use; the app does not bring them
//! along, because their owners do not allow that or do not say so.

use std::collections::BTreeMap;

/// The files, with where they are.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub enum List {
    Iota,
    Pota,
    Sota,
    Wwff,
    /// The cities of Japan, and its districts that are called gun.
    Jcc,
    Jcg,
}

/// A thing in a list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Known {
    pub name: String,
    /// What a summit is worth.
    pub points: u32,
    /// It does not exist any more, such as a city of Japan that became part of another one.
    pub gone: bool,
}

/// One line of a CSV file, with commas and quotation marks inside of quotation marks.
pub(crate) fn cells(line: &str) -> Vec<String> {
    let mut all = vec![String::new()];
    let (mut quoted, mut chars) = (false, line.trim_end_matches('\r').chars().peekable());
    while let Some(c) = chars.next() {
        let Some(cell) = all.last_mut() else { break };
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            '"' => quoted = !quoted,
            ',' if !quoted => all.push(String::new()),
            c => cell.push(c),
        }
    }
    all
}

/// The lists of the JARL are pages to read: `  0101    Sapporo`, with a star in front of what does not exist any more, the
/// day behind it, and lines without a number between them.
fn japan(text: &str, list: List) -> Result<BTreeMap<String, Known>, String> {
    let line = |line: &str| {
        let line = line.trim();
        let (gone, rest) = match line.strip_prefix('*') {
            Some(rest) => (true, rest.trim()),
            None => (false, line),
        };
        let (key, name) = rest.split_once(char::is_whitespace)?;
        let fits = match list {
            List::Jcc => matches!(key.len(), 4 | 6),
            _ => key.len() == 5,
        };
        let name = name
            .split(['"', '\t'])
            .find(|n| !n.trim().is_empty())?
            .trim();
        let known = Known {
            name: name.into(),
            points: 0,
            gone,
        };
        (fits && key.bytes().all(|b| b.is_ascii_digit())).then(|| (key.to_string(), known))
    };
    let all: BTreeMap<_, _> = text.lines().filter_map(line).collect();
    match all.is_empty() {
        true => Err("There is nothing in it".into()),
        false => Ok(all),
    }
}

impl List {
    pub const ALL: [List; 6] = [
        List::Iota,
        List::Pota,
        List::Sota,
        List::Wwff,
        List::Jcc,
        List::Jcg,
    ];

    pub fn label(self) -> &'static str {
        match self {
            List::Iota => "IOTA",
            List::Pota => "POTA",
            List::Sota => "SOTA",
            List::Wwff => "WWFF",
            List::Jcc => "JCC",
            List::Jcg => "JCG",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|l| l.label().eq_ignore_ascii_case(name.trim()))
    }

    pub fn address(self) -> &'static str {
        match self {
            List::Iota => {
                "https://www.iota-world.org/islands-on-the-air/downloads/download-file.html?path=groups.json"
            }
            List::Pota => "https://pota.app/all_parks_ext.csv",
            List::Sota => "https://www.sotadata.org.uk/summitslist.csv",
            List::Wwff => "https://wwff.co/wwff-data/wwff_directory.csv",
            List::Jcc => "https://www.jarl.org/English/4_Library/A-4-5_jcc-jcg/jcc-list.txt",
            List::Jcg => "https://www.jarl.org/English/4_Library/A-4-5_jcc-jcg/jcg-list.txt",
        }
    }

    /// Reads the file of the owner.
    pub fn read(self, text: &str) -> Result<BTreeMap<String, Known>, String> {
        if matches!(self, List::Jcc | List::Jcg) {
            return japan(text, self);
        }
        let mut all = BTreeMap::new();
        let mut add = |key: &str, name: &str, points: u32| {
            let key = key.trim().to_uppercase();
            if !key.is_empty() {
                let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
                all.insert(
                    key,
                    Known {
                        name,
                        points,
                        gone: false,
                    },
                );
            }
        };
        if self == List::Iota {
            let groups: serde_json::Value =
                serde_json::from_str(text).map_err(|e| e.to_string())?;
            for group in groups.as_array().into_iter().flatten() {
                let text =
                    |name: &str| group.get(name).and_then(|t| t.as_str()).unwrap_or_default();
                add(text("refno"), text("name"), 0);
            }
        } else {
            let (key, name, points) = match self {
                List::Pota => ("reference", "name", ""),
                List::Sota => ("SummitCode", "SummitName", "Points"),
                _ => ("reference", "name", ""),
            };
            let mut lines = text.trim_start_matches('\u{feff}').lines().map(cells);
            // That of SOTA has a line with its date before the names of the columns.
            let head = lines.by_ref().take(3).find(|l| l.iter().any(|c| c == key));
            let head = head.ok_or("It has other columns than expected")?;
            let column = |name: &str| head.iter().position(|c| c == name);
            let place = column(key).zip(column(name));
            let (key, name) = place.ok_or("It has other columns than expected")?;
            let points = column(points);
            for line in lines {
                let (Some(key), Some(name)) = (line.get(key), line.get(name)) else {
                    continue;
                };
                let points = points.and_then(|p| line.get(p)?.trim().parse().ok());
                add(key, name, points.unwrap_or(0));
            }
        }
        match all.is_empty() {
            true => Err("There is nothing in it".into()),
            false => Ok(all),
        }
    }

    /// The same in a small form, to keep it.
    pub fn write(all: &BTreeMap<String, Known>) -> String {
        let line = |(key, known): (&String, &Known)| {
            let gone = if known.gone { "-" } else { "" };
            format!("{key}\t{}{gone}\t{}\n", known.points, known.name)
        };
        all.iter().map(line).collect()
    }

    pub fn read_kept(text: &str) -> BTreeMap<String, Known> {
        let line = |line: &str| {
            let mut parts = line.splitn(3, '\t');
            let (key, points) = (parts.next()?.to_string(), parts.next()?);
            let name = parts.next()?.to_string();
            let known = Known {
                name,
                points: points.trim_end_matches('-').parse().ok()?,
                gone: points.ends_with('-'),
            };
            Some((key, known))
        };
        text.lines().filter_map(line).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_file_of_each_owner() {
        let pota = "\"reference\",\"name\",\"active\"\n\"XX-0001\",\"Old \"\"Big\"\" Park, North\",\"1\"\n";
        let all = List::Pota.read(pota).unwrap();
        assert_eq!(all["XX-0001"].name, "Old \"Big\" Park, North");
        let sota = "SOTA Summits List (Date=26/12/2026)\r\nSummitCode,SummitName,Points\r\nXX/AA-001,Hill,8\r\n";
        let all = List::Sota.read(sota).unwrap();
        assert_eq!(
            all["XX/AA-001"],
            Known {
                name: "Hill".into(),
                points: 8,
                gone: false,
            }
        );
        assert_eq!(List::read_kept(&List::write(&all)), all);
        let wwff = "reference,status,name\nXXFF-0001,active,Forest\n";
        assert_eq!(List::Wwff.read(wwff).unwrap()["XXFF-0001"].name, "Forest");
        let iota = r#"[{"refno": "EU-001", "name": "Islands"}]"#;
        assert_eq!(List::Iota.read(iota).unwrap()["EU-001"].name, "Islands");
        let jcc = "JCC Number List\n\nTOKYO 10\n* 1001   Tokyo\t\t \"Mar. 31,2010\"\n  1002 Hachioji\n  100101   Chiyoda\n";
        let all = List::Jcc.read(jcc).unwrap();
        let of = |key: &str| (all[key].name.as_str(), all[key].gone);
        assert_eq!(of("1001"), ("Tokyo", true));
        assert_eq!(
            (of("1002"), of("100101")),
            (("Hachioji", false), ("Chiyoda", false))
        );
        assert_eq!((all.len(), List::read_kept(&List::write(&all))), (3, all));
        let jcg = "  01006   Abuta(Shiribeshi)\n          Kimobetsucho\n";
        assert_eq!(
            List::Jcg.read(jcg).unwrap()["01006"].name,
            "Abuta(Shiribeshi)"
        );
    }

    #[test]
    fn refuses_what_is_no_list() {
        for list in List::ALL {
            for wrong in ["", "<html>sorry</html>", "[]", "a,b\n1,2\n"] {
                assert!(list.read(wrong).is_err(), "{list:?} {wrong}");
            }
            assert_eq!(List::named(&list.label().to_lowercase()), Some(list));
        }
        assert!(List::read_kept("nonsense\n\t\n").is_empty());
    }
}
