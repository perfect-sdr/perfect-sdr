// SPDX-License-Identifier: MPL-2.0

//! Reads the tables of an SQLite file, in which Ham Radio Deluxe and other logbooks keep their contacts.
//!
//! It only reads, and only what is in tables: <https://sqlite.org/fileformat2.html>. A file can come from anywhere, so
//! everything in it may be wrong, and nothing is looked at more often than there are pages.

/// What every such file begins with.
pub const MAGIC: &[u8] = b"SQLite format 3\0";

/// A table with the names of its columns.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    pub name: String,
    pub columns: Vec<String>,
    /// Every value as text, empty for none.
    pub rows: Vec<Vec<String>>,
}

struct File<'a> {
    data: &'a [u8],
    page: usize,
    /// What a page can hold, without the part that is kept for others.
    usable: usize,
    utf16: Option<bool>,
}

fn number(bytes: &[u8]) -> usize {
    bytes.iter().fold(0, |n, b| n << 8 | usize::from(*b))
}

/// A number of up to nine bytes, and how many they were.
fn varint(data: &[u8]) -> Option<(u64, usize)> {
    let mut value = 0u64;
    for i in 0..9 {
        let byte = *data.get(i)?;
        if i == 8 {
            return Some((value << 8 | u64::from(byte), 9));
        }
        value = value << 7 | u64::from(byte & 0x7f);
        if byte < 0x80 {
            return Some((value, i + 1));
        }
    }
    None
}

impl<'a> File<'a> {
    fn open(data: &'a [u8]) -> Option<Self> {
        if !data.starts_with(MAGIC) || data.len() < 512 {
            return None;
        }
        let page = match number(&data[16..18]) {
            1 => 65_536,
            n if n >= 512 && n.is_power_of_two() => n,
            _ => return None,
        };
        let usable = page.checked_sub(usize::from(data[20]))?;
        Some(Self {
            data,
            page,
            usable: Some(usable).filter(|u| *u >= 480)?,
            utf16: match number(&data[56..60]) {
                2 => Some(false),
                3 => Some(true),
                _ => None,
            },
        })
    }

    fn page(&self, n: usize) -> Option<&'a [u8]> {
        let start = n.checked_sub(1)?.checked_mul(self.page)?;
        self.data.get(start..start.checked_add(self.page)?)
    }

    fn pages(&self) -> usize {
        self.data.len() / self.page
    }

    /// All rows of the tree that begins at this page.
    fn rows(&self, root: usize) -> Vec<(u64, Vec<String>)> {
        let mut rows = Vec::new();
        let mut open = vec![root];
        let mut seen = vec![false; self.pages() + 1];
        while let Some(n) = open.pop() {
            if seen.get(n).is_none_or(|s| *s) {
                continue;
            }
            seen[n] = true;
            let Some(page) = self.page(n) else { continue };
            // The first page begins with the head of the file.
            let head = if n == 1 { 100 } else { 0 };
            let cells = number(&page[head + 3..head + 5]);
            let is_leaf = match page[head] {
                0x0d => true,
                0x05 => false,
                _ => continue,
            };
            let first = head + if is_leaf { 8 } else { 12 };
            let places = (0..cells).map_while(|i| page.get(first + 2 * i..first + 2 * i + 2));
            let places: Vec<usize> = places.map(number).collect();
            if is_leaf {
                rows.extend(places.iter().filter_map(|at| self.row(page, *at)));
            } else {
                let below = places.iter().filter_map(|at| page.get(*at..*at + 4));
                let mut below: Vec<usize> = below.map(number).collect();
                below.push(number(&page[head + 8..head + 12]));
                // The last one put there is looked at first.
                open.extend(below.into_iter().rev());
            }
        }
        rows
    }

    /// The number of a row and its values.
    fn row(&self, page: &[u8], at: usize) -> Option<(u64, Vec<String>)> {
        let (length, a) = varint(page.get(at..)?)?;
        let (id, b) = varint(page.get(at + a..)?)?;
        let length = usize::try_from(length)
            .ok()
            .filter(|l| *l <= self.data.len())?;
        let start = at + a + b;
        // How much of a long row is on the page itself is laid down by the format.
        let most = self.usable - 35;
        let here = if length <= most {
            length
        } else {
            let least = (self.usable - 12) * 32 / 255 - 23;
            let rest = least + (length - least) % (self.usable - 4);
            if rest <= most { rest } else { least }
        };
        let mut row = page.get(start..start + here)?.to_vec();
        if here < length {
            let mut next = number(page.get(start + here..start + here + 4)?);
            while row.len() < length && next != 0 {
                let more = self.page(next)?;
                let part = (length - row.len()).min(self.usable - 4);
                row.extend(more.get(4..4 + part)?);
                next = number(&more[..4]);
            }
        }
        Some((id, self.values(&row)?))
    }

    fn values(&self, row: &[u8]) -> Option<Vec<String>> {
        let (head, mut at) = varint(row)?;
        let head = usize::try_from(head).ok()?;
        let (mut kinds, mut values, mut place) = (Vec::new(), Vec::new(), head);
        while at < head {
            let (kind, length) = varint(row.get(at..)?)?;
            kinds.push(kind);
            at += length;
        }
        for kind in kinds {
            let length = match kind {
                0 | 8..=11 => 0,
                1..=4 => kind as usize,
                5 => 6,
                6 | 7 => 8,
                n => usize::try_from((n - 12) / 2).ok()?,
            };
            let bytes = row.get(place..place.checked_add(length)?)?;
            place += length;
            values.push(match kind {
                0 | 10 | 11 => String::new(),
                1..=6 => {
                    let low = bytes[0] >= 0x80;
                    let start = if low { -1i64 } else { 0 };
                    let value = bytes.iter().fold(start, |n, b| n << 8 | i64::from(*b));
                    value.to_string()
                }
                7 => f64::from_be_bytes(bytes.try_into().ok()?).to_string(),
                8 => "0".into(),
                9 => "1".into(),
                _ => self.text(bytes),
            });
        }
        Some(values)
    }

    fn text(&self, bytes: &[u8]) -> String {
        match self.utf16 {
            None => crate::adif::letters(bytes),
            Some(big) => {
                let pair = |b: &[u8; 2]| match big {
                    true => u16::from_be_bytes(*b),
                    false => u16::from_le_bytes(*b),
                };
                let pairs: Vec<u16> = bytes.as_chunks().0.iter().map(pair).collect();
                String::from_utf16_lossy(&pairs)
            }
        }
    }
}

/// The names of the columns in the line that made the table, and which of them is the number of the row.
fn columns(made: &str) -> (Vec<String>, Option<usize>) {
    let Some(start) = made.find('(') else {
        return Default::default();
    };
    let (mut parts, mut part, mut depth, mut quote) = (Vec::new(), String::new(), 0, None);
    for c in made[start + 1..].chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '`' | '\'') => quote = Some(c),
            (None, '[') => quote = Some(']'),
            (None, '(') => depth += 1,
            (None, ')') if depth == 0 => break,
            (None, ')') => depth -= 1,
            (None, ',') if depth == 0 => {
                parts.push(std::mem::take(&mut part));
                continue;
            }
            _ => {}
        }
        part.push(c);
    }
    parts.push(part);
    let (mut names, mut number) = (Vec::new(), None);
    for part in &parts {
        let part = part.trim();
        let (name, rest) = match part.chars().next() {
            Some(q @ ('"' | '`' | '\'' | '[')) => {
                let end = if q == '[' { ']' } else { q };
                part[1..].split_once(end).unwrap_or((&part[1..], ""))
            }
            _ => part.split_once(char::is_whitespace).unwrap_or((part, "")),
        };
        let word = name.to_uppercase();
        let about_all = ["CONSTRAINT", "PRIMARY", "UNIQUE", "CHECK", "FOREIGN"];
        if !part.starts_with(['"', '`', '\'', '[']) && about_all.contains(&word.as_str()) {
            continue;
        }
        let rest = rest.trim().to_uppercase();
        if rest.starts_with("INTEGER ") && rest.contains("PRIMARY KEY") {
            number = Some(names.len());
        }
        names.push(name.to_string());
    }
    (names, number)
}

/// All tables of the file. Damaged parts are left out.
pub fn read(data: &[u8]) -> Result<Vec<Table>, String> {
    let file = File::open(data).ok_or("The database is damaged")?;
    let mut tables = Vec::new();
    for (_, row) in file.rows(1) {
        let [kind, name, _, root, made] = &row[..] else {
            continue;
        };
        let Some(root) = root.parse().ok().filter(|r| kind == "table" && *r > 0) else {
            continue;
        };
        let (columns, number) = columns(made);
        let rows = file.rows(root).into_iter().map(|(id, mut values)| {
            // Columns that were added later are missing in old rows.
            values.resize(columns.len(), String::new());
            if let Some(number) = number {
                values[number] = id.to_string();
            }
            values
        });
        tables.push(Table {
            name: name.clone(),
            rows: rows.collect(),
            columns,
        });
    }
    Ok(tables)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_columns_of_a_table() {
        let made = "CREATE TABLE \"my, log\" (`COL_ID` INTEGER PRIMARY KEY, [COL CALL] varchar(32) DEFAULT (1,2), \
                    COL_FREQ, \"primary\" text, UNIQUE (COL_FREQ, a), PRIMARY KEY (x))";
        let (names, number) = columns(made);
        // The bracket in the name of a table is rare enough.
        assert_eq!(names, ["COL_ID", "COL CALL", "COL_FREQ", "primary"]);
        assert_eq!(number, Some(0));
    }

    #[test]
    fn counts_in_steps_of_seven_bits() {
        assert_eq!(varint(&[0x05]), Some((5, 1)));
        assert_eq!(varint(&[0x81, 0x00]), Some((128, 2)));
        assert_eq!(varint(&[0xff; 9]), Some((u64::MAX, 9)));
        assert_eq!(varint(&[0x81]), None);
    }

    #[test]
    fn a_damaged_file_does_no_harm() {
        assert!(read(b"SQLite format 3\0").is_err());
        let file = include_bytes!("../data/test/hrd.sqlite");
        for length in (512..file.len()).step_by(5003) {
            let _ = read(&file[..length]);
        }
        // Each byte wrong in turn, but not all of them, or it takes long.
        let mut wrong = file.to_vec();
        for i in (16..wrong.len()).step_by(397) {
            let was = std::mem::replace(&mut wrong[i], 0xff);
            let _ = read(&wrong);
            wrong[i] = was;
        }
    }
}
