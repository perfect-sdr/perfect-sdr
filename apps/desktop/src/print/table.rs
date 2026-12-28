// SPDX-License-Identifier: MPL-2.0

//! Tables on A4 pages, such as the numbers of an award. The letters are those that every PDF reader has.

use perfect_sdr_logbook::cabrillo::plain;

use super::{MM, file};

/// Where the words of a column stand.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Side {
    #[default]
    Left,
    Right,
    Center,
}

/// What is printed.
#[derive(Clone, Debug, Default)]
pub struct Table {
    pub title: String,
    /// Below the title, one line each.
    pub about: Vec<String>,
    pub columns: Vec<(String, Side)>,
    pub rows: Vec<Vec<String>>,
    /// Words that get a color behind them, as red, green and blue from 0 to 1.
    pub colors: Vec<(String, [f32; 3])>,
    /// At the lower edge of each page, beside its number.
    pub foot: String,
}

const EDGE: f32 = 14.0 * MM;
const LARGEST: f32 = 9.0;
const SMALLEST: f32 = 6.0;
/// Between two columns, for letters of size 1.
const GAP: f32 = 0.9;

/// Widths of the letters from the space to ~ in thousandths, as in Adobe's font metrics for Helvetica.
const WIDTHS: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556,
    556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667,
    611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667,
    667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500,
    222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];

/// How wide a text is in letters of size 1.
fn width(text: &str) -> f32 {
    let one = |c: char| {
        // One with a mark is as wide as the one without.
        let bare = match c.is_ascii() {
            true => c,
            false => plain(c.encode_utf8(&mut [0; 4]))
                .chars()
                .next()
                .unwrap_or('?'),
        };
        let place = (bare as usize).wrapping_sub(32);
        WIDTHS.get(place).copied().unwrap_or(556)
    };
    text.chars().map(one).map(f32::from).sum::<f32>() / 1000.0
}

/// Letters between the brackets of a PDF file, in its encoding for western Europe. Others lose their marks.
fn escaped(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '(' | ')' | '\\' => out.extend(['\\', c]),
            ' '..='~' => out.push(c),
            '\u{a1}'..='\u{ff}' => out += &format!("\\{:03o}", c as u32),
            c => out += &plain(c.encode_utf8(&mut [0; 4])),
        }
    }
    out
}

/// So much of a text that it fits.
fn cut(text: &str, room: f32) -> String {
    if width(text) <= room {
        return text.into();
    }
    let mut text = text.to_string();
    while !text.is_empty() && width(&text) + width("..") > room {
        text.pop();
    }
    text.trim_end().to_string() + ".."
}

struct Layout {
    wide: bool,
    size: f32,
    /// Left edge and width of each column in points.
    columns: Vec<(f32, f32)>,
}

impl Table {
    /// Width of the longest text in each column, in letters of size 1.
    fn needs(&self) -> Vec<f32> {
        let mut needs: Vec<f32> = self.columns.iter().map(|c| width(&c.0) * 1.08).collect();
        for row in &self.rows {
            for (need, text) in needs.iter_mut().zip(row) {
                *need = need.max(width(text));
            }
        }
        needs
    }

    /// Upright if everything fits, or else on its side, and smaller if that is not enough.
    fn layout(&self) -> Layout {
        let mut needs = self.needs();
        let gaps = GAP * needs.len().saturating_sub(1) as f32;
        let room = |wide: bool| if wide { 297.0 * MM } else { 210.0 * MM } - 2.0 * EDGE;
        let whole = needs.iter().sum::<f32>() + gaps;
        let wide = whole * LARGEST > room(false);
        let size = (room(wide) / whole.max(1.0)).clamp(SMALLEST, LARGEST);
        // What is still too wide is taken from the longest column.
        let over = whole - room(wide) / size;
        if over > 0.0
            && let Some(longest) = needs.iter_mut().max_by(|a, b| a.total_cmp(b))
        {
            *longest = (*longest - over).max(4.0);
        }
        let mut left = EDGE;
        let place = |need: f32| {
            let place = (left, need * size);
            left += (need + GAP) * size;
            place
        };
        let columns = needs.into_iter().map(place).collect();
        Layout {
            wide,
            size,
            columns,
        }
    }

    /// The whole file.
    pub fn pdf(&self) -> Vec<u8> {
        let layout = self.layout();
        let (across, high) = match layout.wide {
            true => (297.0 * MM, 210.0 * MM),
            false => (210.0 * MM, 297.0 * MM),
        };
        let size = layout.size;
        let step = size * 1.55;
        let mut pages: Vec<String> = Vec::new();
        let mut rows = self.rows.iter().enumerate().peekable();
        let write = |page: &mut String, font: &str, size: f32, x: f32, y: f32, text: &str| {
            *page += &format!(
                "BT /{font} {size:.2} Tf {x:.2} {y:.2} Td ({}) Tj ET\n",
                escaped(text)
            );
        };
        loop {
            let mut page = String::from("0 g\n");
            let mut y = high - EDGE;
            if pages.is_empty() {
                y -= 12.0;
                write(&mut page, "B", 15.0, EDGE, y, &self.title);
                y -= 5.0;
                let room = (across - 2.0 * EDGE) / 9.0;
                for line in &self.about {
                    for line in wrapped(line, room) {
                        y -= 12.0;
                        write(&mut page, "H", 9.0, EDGE, y, &line);
                    }
                }
                y -= 12.0;
            }
            let line = |page: &mut String, y: f32, font: &str, words: &[String]| {
                let columns = self.columns.iter().zip(&layout.columns).zip(words);
                for (((_, side), (left, room)), text) in columns {
                    if text.is_empty() {
                        continue;
                    }
                    let color = self.colors.iter().find(|c| c.0 == *text);
                    if let Some((_, [r, g, b])) = color.filter(|_| font == "H") {
                        *page += &format!(
                            "{r:.2} {g:.2} {b:.2} rg {left:.2} {:.2} {room:.2} {:.2} re f 0 g\n",
                            y - size * 0.35,
                            step - 1.5
                        );
                    }
                    let text = cut(text, room / size * 1.001);
                    let more = room - width(&text) * size;
                    let x = match side {
                        Side::Left => *left,
                        Side::Right => left + more,
                        Side::Center => left + more / 2.0,
                    };
                    write(page, font, size, x, y, &text);
                }
            };
            y -= step;
            let heads: Vec<String> = self.columns.iter().map(|c| c.0.clone()).collect();
            line(&mut page, y, "B", &heads);
            let rule = |page: &mut String, y: f32, gray: f32| {
                *page += &format!(
                    "0.4 w {gray} G {EDGE:.2} {y:.2} m {:.2} {y:.2} l S\n",
                    across - EDGE
                );
            };
            rule(&mut page, y - size * 0.45, 0.3);
            let floor = EDGE + 14.0;
            while y - step > floor {
                let Some((i, row)) = rows.next() else { break };
                y -= step;
                line(&mut page, y, "H", row);
                // Helps the eye along a long line.
                if i % 5 == 4 {
                    rule(&mut page, y - size * 0.45, 0.85);
                }
            }
            pages.push(page);
            if rows.peek().is_none() {
                break;
            }
        }
        let count = pages.len();
        for (i, page) in pages.iter_mut().enumerate() {
            write(page, "H", 8.0, EDGE, EDGE - 4.0, &self.foot);
            let number = format!("{} / {count}", i + 1);
            let x = across - EDGE - width(&number) * 8.0;
            write(page, "H", 8.0, x, EDGE - 4.0, &number);
        }
        let mut objects = vec![("<< /Type /Catalog /Pages 2 0 R >>".to_string(), None)];
        let kids: Vec<String> = (0..count).map(|p| format!("{} 0 R", 5 + 2 * p)).collect();
        objects.push((
            format!(
                "<< /Type /Pages /Kids [{}] /Count {count} >>",
                kids.join(" ")
            ),
            None,
        ));
        for font in ["Helvetica-Bold", "Helvetica"] {
            objects.push((
                format!(
                    "<< /Type /Font /Subtype /Type1 /BaseFont /{font} /Encoding /WinAnsiEncoding >>"
                ),
                None,
            ));
        }
        for (i, page) in pages.iter().enumerate() {
            objects.push((
                format!(
                    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {across:.2} {high:.2}] /Contents {} 0 R \
                     /Resources << /Font << /B 3 0 R /H 4 0 R >> >> >>",
                    6 + 2 * i
                ),
                None,
            ));
            let head = format!("<< /Length {} >>", page.len());
            objects.push((head, Some(page.as_bytes())));
        }
        file(&objects)
    }
}

/// Lines that are not longer than this in letters of size 1.
fn wrapped(text: &str, room: f32) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let line = lines.last_mut().expect("there is always one");
        if !line.is_empty() && width(line) + width(" ") + width(word) > room {
            lines.push(word.into());
            continue;
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(columns: usize, rows: usize) -> Table {
        Table {
            title: "DXCC (Mixed)".into(),
            about: vec!["Of Q1ABC".into()],
            columns: (0..columns)
                .map(|i| (format!("Column {i}"), Side::Right))
                .collect(),
            rows: (0..rows)
                .map(|r| (0..columns).map(|c| format!("{r}/{c}")).collect())
                .collect(),
            colors: vec![("0/0".into(), [0.5, 1.0, 0.5])],
            foot: "Perfect SDR".into(),
        }
    }

    fn text(table: &Table) -> String {
        String::from_utf8_lossy(&table.pdf()).into_owned()
    }

    #[test]
    fn knows_how_wide_letters_are() {
        assert!((width("Mixed") - 2.667).abs() < 0.001);
        assert_eq!(width("Ä"), width("A"));
        assert_eq!(cut("Germany", 100.0), "Germany");
        let short = cut("Federal Republic of Germany", 5.0);
        assert!(short.ends_with("..") && width(&short) <= 5.0, "{short}");
        assert_eq!(wrapped("one two three", 3.6), ["one two", "three"]);
    }

    #[test]
    fn makes_as_many_pages_as_needed() {
        let short = text(&table(4, 3));
        assert!(short.contains("/Count 1 ") && short.contains("[0 0 595.28 841.89]"));
        assert!(short.contains(r"(DXCC \(Mixed\)) Tj"));
        assert!(short.contains("0.50 1.00 0.50 rg"));
        let long = text(&table(4, 200));
        assert!(
            long.contains("/Count 4 ") || long.contains("/Count 5 "),
            "{}",
            long.matches("/Type /Page ").count()
        );
        assert!(long.contains("(199/3) Tj"));
        // The names of the columns are on each page.
        assert_eq!(
            long.matches("(Column 0)").count(),
            long.matches("/Type /Page ").count()
        );
        // Many columns need a page on its side.
        assert!(text(&table(24, 3)).contains("[0 0 841.89 595.28]"));
        // No line is a page too.
        assert!(text(&table(3, 0)).contains("/Count 1 "));
    }

    #[test]
    fn writes_letters_of_other_languages() {
        assert_eq!(escaped("Österreich (ÖVSV)"), r"\326sterreich \(\326VSV\)");
        assert_eq!(escaped("ödül şu"), r"\366d\374l su");
    }
}
