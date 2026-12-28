// SPDX-License-Identifier: MPL-2.0

//! PDF files to print: QSL cards, four in their real size on each A4 page, and sheets with labels for cards that come
//! from a print shop. Paper for the tables of the satellites. And how a file gets to a printer without another program.

pub mod table;

use std::path::Path;
use std::process::Command;

use perfect_sdr_logbook::Contact;
use perfect_sdr_logbook::cabrillo::plain;
use perfect_sdr_logbook::label::{Label, Sheet};

/// Points per millimetre.
const MM: f32 = 72.0 / 25.4;
/// A4 across.
const PAGE: (f32, f32) = (297.0 * MM, 210.0 * MM);
const CARD: (f32, f32) = (140.0 * MM, 90.0 * MM);
const PER_PAGE: usize = 4;

/// The compressed picture inside a PNG file, which PDF can use as it is: 8 bits of red, green and blue, not interlaced.
fn inside(png: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut rest = png.strip_prefix(b"\x89PNG\r\n\x1a\n")?;
    let (mut size, mut data) = (None, Vec::new());
    while rest.len() >= 12 {
        let length = u32::from_be_bytes(rest[..4].try_into().ok()?) as usize;
        let body = rest.get(8..8 + length)?;
        match &rest[4..8] {
            b"IHDR" => {
                let number =
                    |at: usize| Some(u32::from_be_bytes(body.get(at..at + 4)?.try_into().ok()?));
                if body.get(8..13)? != [8, 2, 0, 0, 0] {
                    return None;
                }
                size = Some((number(0)?, number(4)?));
            }
            b"IDAT" => data.extend(body),
            _ => {}
        }
        rest = rest.get(12 + length..)?;
    }
    size.map(|(w, h)| (w, h, data))
}

/// Puts numbered objects together, of which the first one is the catalog.
fn file(objects: &[(String, Option<&[u8]>)]) -> Vec<u8> {
    let mut file = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut places = Vec::new();
    for (head, stream) in objects {
        places.push(file.len());
        file.extend(format!("{} 0 obj\n{head}\n", places.len()).bytes());
        if let Some(stream) = stream {
            file.extend(b"stream\n");
            file.extend(*stream);
            file.extend(b"\nendstream\n");
        }
        file.extend(b"endobj\n");
    }
    let table = file.len();
    let count = places.len() + 1;
    file.extend(format!("xref\n0 {count}\n0000000000 65535 f \n").bytes());
    for place in places {
        file.extend(format!("{place:010} 00000 n \n").bytes());
    }
    file.extend(
        format!("trailer\n<< /Size {count} /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n").bytes(),
    );
    file
}

/// `cards` are PNG files.
pub fn pdf(cards: &[Vec<u8>]) -> Result<Vec<u8>, String> {
    let pictures: Option<Vec<_>> = cards.iter().map(|c| inside(c)).collect();
    let pictures = pictures.ok_or("A card is damaged")?;
    let pages = pictures.chunks(PER_PAGE).count();
    // Objects: the catalog, the list of pages, then page and contents of each page, then the pictures.
    let page_object = |page: usize| 3 + 2 * page;
    let picture_object = |picture: usize| 3 + 2 * pages + picture;
    let mut objects = vec![("<< /Type /Catalog /Pages 2 0 R >>".to_string(), None)];
    let kids: Vec<String> = (0..pages)
        .map(|p| format!("{} 0 R", page_object(p)))
        .collect();
    let kids = kids.join(" ");
    let head = format!("<< /Type /Pages /Kids [{kids}] /Count {pages} >>");
    objects.push((head, None));
    let mut drawn: Vec<(usize, String)> = Vec::new();
    let left = (PAGE.0 - 2.0 * CARD.0) / 2.0;
    let bottom = (PAGE.1 - 2.0 * CARD.1) / 2.0;
    for (page, shown) in pictures.chunks(PER_PAGE).enumerate() {
        let first = page * PER_PAGE;
        let names: String = (0..shown.len())
            .map(|i| format!("/C{i} {} 0 R ", picture_object(first + i)))
            .collect();
        let (width, height) = PAGE;
        objects.push((
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width:.2} {height:.2}] /Contents {} 0 R \
                 /Resources << /XObject << {names}>> >> >>",
                page_object(page) + 1
            ),
            None,
        ));
        let mut contents = String::new();
        for i in 0..shown.len() {
            let x = left + (i % 2) as f32 * CARD.0;
            let y = bottom + (1 - i / 2) as f32 * CARD.1;
            contents += &format!(
                "q {:.2} 0 0 {:.2} {x:.2} {y:.2} cm /C{i} Do Q\n",
                CARD.0, CARD.1
            );
        }
        // Where to cut, outside the cards.
        contents += "0.3 w 0.5 G\n";
        for column in 0..3 {
            let x = left + column as f32 * CARD.0;
            let top = PAGE.1 - bottom;
            contents += &format!(
                "{x:.2} {:.2} m {x:.2} {:.2} l S\n",
                bottom - 4.0,
                bottom - 16.0
            );
            contents += &format!("{x:.2} {:.2} m {x:.2} {:.2} l S\n", top + 4.0, top + 16.0);
        }
        for line in 0..3 {
            let y = bottom + line as f32 * CARD.1;
            let right = PAGE.0 - left;
            contents += &format!("{:.2} {y:.2} m {:.2} {y:.2} l S\n", left - 4.0, left - 16.0);
            contents += &format!(
                "{:.2} {y:.2} m {:.2} {y:.2} l S\n",
                right + 4.0,
                right + 16.0
            );
        }
        let head = format!("<< /Length {} >>", contents.len());
        drawn.push((objects.len(), contents));
        objects.push((head, None));
    }
    for (width, height, data) in &pictures {
        let head = format!(
            "<< /Type /XObject /Subtype /Image /Width {width} /Height {height} /ColorSpace /DeviceRGB /BitsPerComponent 8 \
             /Filter /FlateDecode /DecodeParms << /Predictor 15 /Colors 3 /BitsPerComponent 8 /Columns {width} >> \
             /Length {} >>",
            data.len()
        );
        objects.push((head, Some(data.as_slice())));
    }
    for (place, contents) in &drawn {
        objects[*place].1 = Some(contents.as_bytes());
    }
    Ok(file(&objects))
}

/// Letters as a PDF file wants them between brackets.
fn escaped(text: &str) -> String {
    plain(text)
        .replace('\\', "\\\\")
        .replace('(', "\\(")
        .replace(')', "\\)")
}

/// Sheets with labels. The first `used` places stay empty. `own` stands on labels whose contacts do not say it.
pub fn labels(
    sheet: &Sheet,
    used: usize,
    labels: &[Label],
    contacts: &[Contact],
    own: &str,
) -> Vec<u8> {
    let (width, height) = (sheet.page.0 * MM, sheet.page.1 * MM);
    let mut pages = vec![String::new(); (used + labels.len()).div_ceil(sheet.count()).max(1)];
    for (i, label) in labels.iter().enumerate() {
        let place = used + i;
        let (page, place) = (place / sheet.count(), place % sheet.count());
        let (column, line) = (place % sheet.columns, place / sheet.columns);
        let left = (sheet.margin.0 + column as f32 * sheet.step.0 + 3.0) * MM;
        let top = height - (sheet.margin.1 + line as f32 * sheet.step.1) * MM;
        let mut write = |font: &str, size: f32, x: f32, down: f32, text: &str| {
            pages[page] += &format!(
                "BT /{font} {size} Tf {:.2} {:.2} Td ({}) Tj ET\n",
                left + x * MM,
                top - down * MM,
                escaped(text)
            );
        };
        let first = label.contacts.first().map(|i| &contacts[*i]);
        let from = first.map_or("", |c| c.get("STATION_CALLSIGN"));
        let from = if from.is_empty() { own } else { from };
        write("B", 13.0, 0.0, 6.5, &label.call);
        if !label.via.is_empty() {
            // About the width of a capital letter in this size.
            let after = label.call.chars().count() as f32 * 3.4 + 3.0;
            write("B", 9.0, after, 6.5, &format!("via {}", label.via));
        }
        let what = match label.contacts.len() {
            1 => "our contact",
            _ => "our contacts",
        };
        write("H", 7.0, 0.0, 10.0, &format!("{from} confirms {what}, UTC"));
        for (n, place) in label.contacts.iter().enumerate() {
            let c = &contacts[*place];
            let band = match c.get("SAT_NAME") {
                "" => c.band(),
                satellite => satellite.to_uppercase(),
            };
            let text = format!(
                "{} {} {band:<6.6} {:<5.5} {}",
                c.date(),
                c.time(),
                c.mode(),
                c.get("RST_SENT")
            );
            write("C", 7.5, 0.0, 14.0 + 3.6 * n as f32, text.trim_end());
        }
    }
    let mut objects = vec![("<< /Type /Catalog /Pages 2 0 R >>".to_string(), None)];
    let kids: Vec<String> = (0..pages.len())
        .map(|p| format!("{} 0 R", 6 + 2 * p))
        .collect();
    objects.push((
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.join(" "),
            pages.len()
        ),
        None,
    ));
    for font in ["Helvetica-Bold", "Helvetica", "Courier"] {
        objects.push((
            format!("<< /Type /Font /Subtype /Type1 /BaseFont /{font} >>"),
            None,
        ));
    }
    for (i, page) in pages.iter().enumerate() {
        objects.push((
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width:.2} {height:.2}] /Contents {} 0 R \
                 /Resources << /Font << /B 3 0 R /H 4 0 R /C 5 0 R >> >> >>",
                7 + 2 * i
            ),
            None,
        ));
        let head = format!("<< /Length {} >>", page.len());
        objects.push((head, Some(page.as_bytes())));
    }
    file(&objects)
}

/// A page of A4 to draw and write on. Places are in millimetres from its upper left corner.
pub struct Paper {
    size: (f32, f32),
    contents: String,
}

impl Paper {
    /// `wide` if it lies on its side.
    pub fn new(wide: bool) -> Self {
        Self {
            size: if wide { (297.0, 210.0) } else { (210.0, 297.0) },
            contents: String::new(),
        }
    }

    /// Width and height.
    pub fn size(&self) -> (f32, f32) {
        self.size
    }

    fn way(&mut self, points: &[(f32, f32)]) {
        for (i, (x, y)) in points.iter().enumerate() {
            let letter = if i == 0 { 'm' } else { 'l' };
            let (x, y) = (x * MM, (self.size.1 - y) * MM);
            self.contents += &format!("{x:.2} {y:.2} {letter} ");
        }
    }

    /// A line this many points wide, from black at 0 to white at 1.
    pub fn line(&mut self, points: &[(f32, f32)], width: f32, gray: f32) {
        if points.len() > 1 {
            self.contents += &format!("{width:.2} w {gray:.2} G ");
            self.way(points);
            self.contents += "S\n";
        }
    }

    pub fn area(&mut self, points: &[(f32, f32)], gray: f32) {
        if points.len() > 2 {
            self.contents += &format!("{gray:.2} g ");
            self.way(points);
            self.contents += "f\n";
        }
    }

    pub fn rect(&mut self, x: f32, y: f32, width: f32, height: f32, gray: f32) {
        let (right, down) = (x + width, y + height);
        self.area(&[(x, y), (right, y), (right, down), (x, down)], gray);
    }

    /// Whatever `draw` does outside of this part of the page is cut off.
    pub fn inside(
        &mut self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        draw: impl FnOnce(&mut Self),
    ) {
        let corners = [x, self.size.1 - y - height, width, height].map(|n| n * MM);
        let [x, y, width, height] = corners;
        self.contents += &format!("q {x:.2} {y:.2} {width:.2} {height:.2} re W n\n");
        draw(self);
        self.contents += "Q\n";
    }

    /// Letters of this size in points that stand at this place. All of them are equally wide, 0.6 of their size.
    pub fn write(&mut self, bold: bool, size: f32, (x, y): (f32, f32), text: &str) {
        let font = if bold { "B" } else { "C" };
        let (x, y) = (x * MM, (self.size.1 - y) * MM);
        let text = western(text);
        self.contents += &format!("0 g BT /{font} {size} Tf {x:.2} {y:.2} Td ({text}) Tj ET\n");
    }
}

/// How wide so many letters of this size are, in millimetres.
pub fn letters_wide(count: usize, size: f32) -> f32 {
    count as f32 * size * 0.6 / MM
}

/// Letters for a font of western Europe, the others without their marks.
fn western(text: &str) -> String {
    let letter = |c: char| match c {
        '\u{2212}' | '\u{2013}' => "-".to_string(),
        '\u{a0}'..='\u{ff}' => format!("\\{:03o}", c as u32),
        c => escaped(c.encode_utf8(&mut [0; 4])),
    };
    text.chars().map(letter).collect()
}

/// A PDF file of these pages.
pub fn papers(pages: &[Paper]) -> Vec<u8> {
    let mut objects = vec![("<< /Type /Catalog /Pages 2 0 R >>".to_string(), None)];
    let kids: Vec<String> = (0..pages.len())
        .map(|p| format!("{} 0 R", 5 + 2 * p))
        .collect();
    let (kids, count) = (kids.join(" "), pages.len());
    let head = format!("<< /Type /Pages /Kids [{kids}] /Count {count} >>");
    objects.push((head, None));
    for font in ["Courier-Bold", "Courier"] {
        let font = format!(
            "<< /Type /Font /Subtype /Type1 /BaseFont /{font} /Encoding /WinAnsiEncoding >>"
        );
        objects.push((font, None));
    }
    for (i, page) in pages.iter().enumerate() {
        let (width, height) = (page.size.0 * MM, page.size.1 * MM);
        objects.push((
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width:.2} {height:.2}] /Contents {} 0 R \
                 /Resources << /Font << /B 3 0 R /C 4 0 R >> >> >>",
                6 + 2 * i
            ),
            None,
        ));
        let head = format!("<< /Length {} >>", page.contents.len());
        objects.push((head, Some(page.contents.as_bytes())));
    }
    file(&objects)
}

/// Whether the app can hand a file to a printer by itself.
pub const PRINTS: bool = cfg!(any(target_os = "linux", target_os = "macos", windows));

/// What the system calls its printers.
pub fn printers() -> Vec<String> {
    let mut command = if cfg!(windows) {
        powershell("Get-Printer | Select-Object -ExpandProperty Name")
    } else {
        let mut command = Command::new("lpstat");
        command.arg("-e");
        command
    };
    match command.output() {
        Ok(output) => names(&String::from_utf8_lossy(&output.stdout)),
        // Without CUPS there is no printer.
        Err(_) => Vec::new(),
    }
}

fn names(output: &str) -> Vec<String> {
    let lines = output.lines().map(str::trim);
    lines.filter(|l| !l.is_empty()).map(String::from).collect()
}

fn powershell(script: &str) -> Command {
    let mut command = Command::new("powershell");
    command.args(["-NoProfile", "-NonInteractive", "-Command", script]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No black window for a moment.
        command.creation_flags(0x0800_0000);
    }
    command
}

/// The program that prints this file.
fn printing(path: &Path, printer: &str) -> Command {
    if cfg!(windows) {
        // The names go beside the script, so that nothing in them can be a part of it.
        let mut command = powershell(
            "Start-Process -FilePath $env:PERFECT_SDR_FILE -Verb PrintTo -ArgumentList ('\"' + $env:PERFECT_SDR_PRINTER + '\"') \
             -WindowStyle Hidden",
        );
        command
            .env("PERFECT_SDR_FILE", path)
            .env("PERFECT_SDR_PRINTER", printer);
        return command;
    }
    let mut command = Command::new("lp");
    // In its real size: cards and labels must not be made to fit.
    command
        .args(["-d", printer, "-o", "print-scaling=none", "--"])
        .arg(path);
    command
}

/// Hands a file to this printer.
pub fn send(path: &Path, printer: &str) -> Result<(), String> {
    if cfg!(test) {
        return Ok(());
    }
    let output = printing(path, printer).output();
    let output = output.map_err(|e| format!("Cannot print: {e}"))?;
    match output.status.success() {
        true => Ok(()),
        false => {
            let why = String::from_utf8_lossy(&output.stderr);
            Err(format!("{printer} does not print: {}", why.trim()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(gray: u8) -> Vec<u8> {
        let mut file = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(28, 18, image::Rgb([gray; 3]))
            .write_to(&mut file, image::ImageFormat::Png)
            .unwrap();
        file.into_inner()
    }

    #[test]
    fn puts_four_cards_on_a_page() {
        let cards: Vec<_> = (0..5).map(|i| card(i * 40)).collect();
        let file = pdf(&cards).unwrap();
        let text = String::from_utf8_lossy(&file);
        assert!(text.contains("/Count 2 "));
        assert_eq!(text.matches("/Subtype /Image").count(), 5);
        assert!(text.contains("/C3 10 0 R"), "{text}");
        // Every entry of the table points at its object.
        let table = file.windows(5).rposition(|w| w == b"xref\n").unwrap();
        let start = file[..table].windows(5).rposition(|w| w == b"xref\n");
        let start = start.unwrap_or(table);
        let table = String::from_utf8_lossy(&file[start..]).into_owned();
        for (i, line) in table.lines().skip(3).take(11).enumerate() {
            let place: usize = line[..10].parse().unwrap();
            let wanted = format!("{} 0 obj", i + 1);
            assert!(file[place..].starts_with(wanted.as_bytes()), "{wanted}");
        }
        assert!(pdf(&[b"no picture".to_vec()]).is_err());
    }

    #[test]
    fn prints_labels_where_they_are_on_the_sheet() {
        use perfect_sdr_logbook::label::{SHEETS, sort};
        let mut contacts = Vec::new();
        for i in 0..25 {
            let mut c = Contact::default();
            c.set("CALL", &format!("Q{}ABC", i % 10));
            c.set("QSO_DATE", "20261224");
            c.set("TIME_ON", &format!("{i:02}00"));
            c.set_frequency(14.2e6);
            c.set_mode("USB");
            c.set("QSL_VIA", if i == 3 { "Q9XYZ" } else { "" });
            contacts.push(c);
        }
        let sheet = &SHEETS[0];
        let some = sort(&contacts, 1);
        let file = labels(sheet, 20, &some, &contacts, "N0CALL (test)");
        let text = String::from_utf8_lossy(&file);
        // The last place of the first sheet, all of the second one and three of the third.
        assert!(text.contains("/Count 3 "));
        assert_eq!(text.matches("/C 7.5 Tf").count(), 25);
        assert!(text.contains("(via Q9XYZ)"));
        assert!(text.contains(r"N0CALL \(test\) confirms our contact, UTC"));
        assert!(text.contains("(2026-12-24 00:00 20 m   USB)"));
        assert!(text.contains("[0 0 595.28 841.89]"));
        assert!(!labels(sheet, 0, &[], &contacts, "").is_empty());
    }

    #[test]
    fn writes_and_draws_on_paper() {
        let mut page = Paper::new(true);
        page.write(
            true,
            10.0,
            (10.0, 20.0),
            "\u{dc}berflug (45\u{b0}) \u{2212}3 \u{15f}",
        );
        page.inside(10.0, 30.0, 50.0, 20.0, |p| {
            p.rect(0.0, 0.0, 20.0, 40.0, 0.8);
            p.line(&[(10.0, 30.0), (60.0, 50.0)], 1.0, 0.0);
        });
        let file = papers(&[page, Paper::new(false)]);
        let text = String::from_utf8_lossy(&file);
        assert!(text.contains(r"(\334berflug \(45\260\) -3 s) Tj"), "{text}");
        assert!(text.contains("[0 0 841.89 595.28]") && text.contains("[0 0 595.28 841.89]"));
        assert!(text.contains("/Count 2 ") && text.contains(" re W n"));
        assert_eq!(text.matches(" 0 obj").count(), 8);
        assert_eq!(letters_wide(10, 10.0).round(), 21.0);
    }

    #[test]
    fn reads_the_printers_and_asks_them() {
        assert_eq!(names("Office\n\n HP_Laser \r\n"), ["Office", "HP_Laser"]);
        let command = printing(Path::new("-a file.pdf"), "Office");
        let words: Vec<_> = command.get_args().map(|a| a.to_string_lossy()).collect();
        if !cfg!(windows) {
            assert_eq!(
                words,
                [
                    "-d",
                    "Office",
                    "-o",
                    "print-scaling=none",
                    "--",
                    "-a file.pdf"
                ]
            );
        }
    }
}
