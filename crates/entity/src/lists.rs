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
}

/// A thing in a list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Known {
    pub name: String,
    /// What a summit is worth.
    pub points: u32,
}

/// One line of a CSV file, with commas and quotation marks inside of quotation marks.
fn cells(line: &str) -> Vec<String> {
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

impl List {
    pub const ALL: [List; 4] = [List::Iota, List::Pota, List::Sota, List::Wwff];

    pub fn label(self) -> &'static str {
        match self {
            List::Iota => "IOTA",
            List::Pota => "POTA",
            List::Sota => "SOTA",
            List::Wwff => "WWFF",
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
        }
    }

    /// Reads the file of the owner.
    pub fn read(self, text: &str) -> Result<BTreeMap<String, Known>, String> {
        let mut all = BTreeMap::new();
        let mut add = |key: &str, name: &str, points: u32| {
            let key = key.trim().to_uppercase();
            if !key.is_empty() {
                let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
                all.insert(key, Known { name, points });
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
        let line =
            |(key, known): (&String, &Known)| format!("{key}\t{}\t{}\n", known.points, known.name);
        all.iter().map(line).collect()
    }

    pub fn read_kept(text: &str) -> BTreeMap<String, Known> {
        let line = |line: &str| {
            let mut parts = line.splitn(3, '\t');
            let (key, points) = (parts.next()?.to_string(), parts.next()?.parse().ok()?);
            let name = parts.next()?.to_string();
            Some((key, Known { name, points }))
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
                points: 8
            }
        );
        assert_eq!(List::read_kept(&List::write(&all)), all);
        let wwff = "reference,status,name\nXXFF-0001,active,Forest\n";
        assert_eq!(List::Wwff.read(wwff).unwrap()["XXFF-0001"].name, "Forest");
        let iota = r#"[{"refno": "EU-001", "name": "Islands"}]"#;
        assert_eq!(List::Iota.read(iota).unwrap()["EU-001"].name, "Islands");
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
