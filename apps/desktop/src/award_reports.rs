// SPDX-License-Identifier: MPL-2.0

//! Files and prints of an award: its totals, the list of things, the contacts and the matrix.

use std::path::PathBuf;

use perfect_sdr_entity::{Award, Class, Proof, Stage};
use perfect_sdr_logbook::{adif, cabrillo, write_safely};

use crate::award_lists::*;
use crate::awards::{ALL, score_words};
use crate::files::{self, Folder};
use crate::print::table::{Side, Table};
use crate::records::{plural, today};
use crate::station::*;
use crate::words::t;

/// What a file can be.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Form {
    Csv,
    Text,
    Excel,
    Pdf,
    Adif,
    Adx,
    Cabrillo,
}

impl Form {
    pub const ALL: [Form; 7] = [
        Form::Csv,
        Form::Text,
        Form::Excel,
        Form::Pdf,
        Form::Adif,
        Form::Adx,
        Form::Cabrillo,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Form::Csv => "CSV",
            Form::Text => "Text",
            Form::Excel => "Excel",
            Form::Pdf => "PDF",
            Form::Adif => "ADIF",
            Form::Adx => "ADIF as XML",
            Form::Cabrillo => "Cabrillo",
        }
    }

    /// For whom it is.
    pub fn about(self) -> &'static str {
        match self {
            Form::Csv => "A table for every spreadsheet",
            Form::Text => "Columns of plain text",
            Form::Excel => "A table with numbers for Excel",
            Form::Pdf => "Pages as they are printed",
            Form::Adif => "Contacts for other logbooks",
            Form::Adx => "The same in the newer form",
            Form::Cabrillo => "Contacts as contests want them",
        }
    }

    fn ending(self) -> &'static str {
        match self {
            Form::Csv => "csv",
            Form::Text => "txt",
            Form::Excel => "xml",
            Form::Pdf => "pdf",
            Form::Adif => "adi",
            Form::Adx => "adx",
            Form::Cabrillo => "log",
        }
    }

    /// Whether it holds whole contacts, whatever is on the screen.
    pub fn has_contacts(self) -> bool {
        matches!(self, Form::Adif | Form::Adx | Form::Cabrillo)
    }
}

/// Behind the letters in the matrix, light enough to read them in print.
fn colors() -> Vec<(String, [f32; 3])> {
    let color = |stage: Stage, color| (letter(stage).to_string(), color);
    vec![
        color(Stage::Granted, [0.62, 0.86, 0.64]),
        color(Stage::Submitted, [0.72, 0.84, 0.97]),
        color(Stage::NotSubmitted, [0.86, 0.94, 0.86]),
        color(Stage::Worked, [0.98, 0.92, 0.70]),
    ]
}

/// Commas between, and quotes where they are needed.
fn csv(table: &Table) -> String {
    let cell = |text: &str| match text.contains([',', '"', '\n', ';']) {
        true => format!("\"{}\"", text.replace('"', "\"\"")),
        false => text.to_string(),
    };
    let line = |cells: Vec<&str>| {
        let cells: Vec<String> = cells.into_iter().map(cell).collect();
        cells.join(",") + "\r\n"
    };
    let heads = table.columns.iter().map(|c| c.0.as_str()).collect();
    // Excel only knows by this mark that there are letters of other languages in it.
    let mut text = format!("\u{feff}{}", line(heads));
    for row in &table.rows {
        text += &line(row.iter().map(String::as_str).collect());
    }
    text
}

/// Columns that stand below each other in letters of one width.
fn columns(table: &Table) -> String {
    let long = |text: &str| text.chars().count();
    let mut wide: Vec<usize> = table.columns.iter().map(|c| long(&c.0)).collect();
    for row in &table.rows {
        for (wide, text) in wide.iter_mut().zip(row) {
            *wide = (*wide).max(long(text));
        }
    }
    let line = |cells: Vec<&str>| {
        let mut text = String::new();
        for ((cell, wide), (_, side)) in cells.iter().zip(&wide).zip(&table.columns) {
            let space = wide - long(cell);
            let before = match side {
                Side::Left => 0,
                Side::Right => space,
                Side::Center => space / 2,
            };
            text += &" ".repeat(before);
            text += cell;
            text += &" ".repeat(space - before + 2);
        }
        text.trim_end().to_string() + "\n"
    };
    let mut text = format!("{}\n", table.title);
    for about in &table.about {
        text += &format!("{about}\n");
    }
    text += "\n";
    text += &line(table.columns.iter().map(|c| c.0.as_str()).collect());
    let rule: usize = wide.iter().map(|w| w + 2).sum();
    text += &format!("{}\n", "-".repeat(rule.saturating_sub(2)));
    for row in &table.rows {
        text += &line(row.iter().map(String::as_str).collect());
    }
    text
}

/// A table in the XML that Excel has read since 2003
/// (<https://learn.microsoft.com/en-us/previous-versions/office/developer/office-xp/aa140066(v=office.10)>).
fn excel(table: &Table) -> String {
    let safe = |text: &str| {
        let text: String = text.chars().filter(|c| !c.is_control()).collect();
        text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    };
    let cell = |text: &str, style: &str| {
        // Zeros in front, as in 0730, are no part of a number.
        let bare = text == "0" || !text.starts_with('0');
        let kind = match bare && text.len() < 12 && text.parse::<u64>().is_ok() {
            true => "Number",
            false => "String",
        };
        format!(
            "<Cell{style}><Data ss:Type=\"{kind}\">{}</Data></Cell>",
            safe(text)
        )
    };
    // Some letters are not allowed in the name of a sheet, and only 31.
    let sheet: String = table
        .title
        .chars()
        .filter(|c| !r"[]:*?/\".contains(*c))
        .collect();
    let sheet: String = sheet.chars().take(31).collect();
    let mut text = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<?mso-application progid=\"Excel.Sheet\"?>\n\
         <Workbook xmlns=\"urn:schemas-microsoft-com:office:spreadsheet\" xmlns:ss=\"urn:schemas-microsoft-com:office:spreadsheet\">\n\
         <Styles><Style ss:ID=\"head\"><Font ss:Bold=\"1\"/></Style></Styles>\n<Worksheet ss:Name=\"{}\">\n<Table>\n<Row>",
        safe(sheet.trim())
    );
    for (head, _) in &table.columns {
        text += &cell(head, " ss:StyleID=\"head\"");
    }
    text += "</Row>\n";
    for row in &table.rows {
        text += "<Row>";
        for value in row {
            text += &cell(value, "");
        }
        text += "</Row>\n";
    }
    text + "</Table>\n</Worksheet>\n</Workbook>\n"
}

impl Station {
    /// What of the logbook a list is about, in words. Empty if it is everything.
    pub fn award_view_words(&self, award: &Award, view: &View, part: &str) -> Vec<String> {
        let base = &view.base;
        let mut all: Vec<String> = Vec::new();
        if part != TOTALS && part != MATRIX && !view.row.is_empty() && view.row != MIXED {
            all.push(view.row.clone());
        }
        all.extend(base.band.map(String::from));
        all.extend(base.class.map(Class::label).or(base.mode).map(String::from));
        if part != TOTALS && view.shown != ALL {
            all.push(view.shown.into());
        }
        if let Some(thing) = view.thing.as_ref().filter(|_| part == CONTACTS) {
            let names = award.list.and_then(|l| self.names_of(l));
            let name = award.name_of(thing, &self.countries(), names.as_deref());
            all.push(if name.is_empty() { thing.clone() } else { name });
        }
        if part == CONTACTS && view.each != EACH_CHOICES[0] {
            all.push(view.each.into());
        }
        let days = [base.from, base.to].map(day_words);
        match (days[0].as_str(), days[1].as_str()) {
            ("", "") => {}
            (from, "") => all.push(format!("Since {from}")),
            ("", to) => all.push(format!("Until {to}")),
            (from, to) => all.push(format!("{from} to {to}")),
        }
        if let Some(proofs) = base.proofs {
            let proofs: Vec<&str> = proofs.iter().map(Proof::label).collect();
            all.push(format!("Confirmed by: {}", proofs.join(", ")));
        }
        if base.current_only {
            all.push("Without deleted countries".into());
        }
        all
    }

    /// What a file or a print of this part has in it.
    pub fn award_table(&self, award: &Award, view: &View, part: &str) -> Table {
        let words = |text: &str| t(text.to_string()).to_string();
        let head = |c: &(&str, Side, f32)| (words(c.0), c.1);
        let mut table = Table {
            title: format!("{}: {}", words(&award.name), words(part)),
            foot: format!("Perfect SDR, {} {} UTC", date(), &clock()[..5]),
            ..Table::default()
        };
        match part {
            LIST | MAP => {
                let of_bands = award.counts_cells();
                // An empty column says nothing.
                let has_prefix = award.counts == perfect_sdr_entity::Kind::Entity;
                let shown = |name: &str| match name {
                    "Band" => of_bands,
                    "Bands" => !of_bands,
                    "Prefix" => has_prefix,
                    _ => true,
                };
                let columns = THING_COLUMNS.iter().filter(|c| shown(c.0));
                table.columns = columns.map(head).collect();
                let list = self.award_things(award, view);
                table.rows = list
                    .iter()
                    .map(|thing| {
                        let cell = |c: &(&str, Side, f32)| match c.0 {
                            "Number" => thing.key.clone(),
                            "Prefix" => thing.prefix.clone(),
                            "Name" => thing.name.clone(),
                            "Band" => thing.band.into(),
                            "State" => words(thing.state()),
                            "Contacts" => thing.contacts.len().to_string(),
                            "First" => day_words(thing.first),
                            "Last" => day_words(thing.last),
                            _ => thing.bands.join(", "),
                        };
                        let columns = THING_COLUMNS.iter().filter(|c| shown(c.0));
                        columns.map(cell).collect()
                    })
                    .collect();
            }
            CONTACTS => {
                table.columns = CONTACT_COLUMNS.iter().map(head).collect();
                let list = self.award_contacts(award, view);
                table.rows = list
                    .iter()
                    .map(|m| {
                        vec![
                            m.date(),
                            m.time(),
                            m.call.clone(),
                            m.band.into(),
                            m.mode.clone(),
                            m.key.clone(),
                            m.name.clone(),
                            m.proof_words(),
                            words(m.state()),
                        ]
                    })
                    .collect();
            }
            MATRIX => {
                let matrix = self.award_matrix(award, view);
                table.columns = vec![(words("Number"), Side::Left), (words("Name"), Side::Left)];
                let columns = matrix.columns.iter();
                table
                    .columns
                    .extend(columns.map(|c| (words(c), Side::Center)));
                table.colors = colors();
                table.rows = matrix
                    .lines
                    .iter()
                    .map(|line| {
                        let cells = line.cells.iter();
                        let cells = cells.map(|c| c.map_or(String::new(), |s| letter(s).into()));
                        [line.key.clone(), line.name.clone()]
                            .into_iter()
                            .chain(cells)
                            .collect()
                    })
                    .collect();
            }
            _ => {
                table.columns = vec![(words("Counted"), Side::Left)];
                table
                    .columns
                    .extend(COLUMNS.map(|c| (words(c), Side::Right)));
                table.columns.push((words("Next class"), Side::Right));
                let rows = self.award_rows(award, view.base);
                table.rows = rows
                    .iter()
                    .map(|row| {
                        let counts = self.award_counts(row).into_iter().skip(1);
                        let known = |c: &str| c != MISSING_COLUMN || row.totals.missing.is_some();
                        let numbers = counts.map(|(column, n)| match known(column) {
                            true => n.to_string(),
                            false => String::new(),
                        });
                        let need = row.need.map_or(String::new(), |n| n.to_string());
                        std::iter::once(words(&row.label))
                            .chain(numbers)
                            .chain([need])
                            .collect()
                    })
                    .collect();
            }
        }
        let own = self.only_logged_as().map(String::from);
        let own = own.unwrap_or_else(|| self.text("Callsign").trim().to_uppercase());
        let tally = self.tally(award, view.base);
        let score = tally.scores.first().map_or(String::new(), score_words);
        let mut first = vec![own, score];
        first.retain(|w| !w.is_empty());
        table.about.push(first.join("  "));
        let about = self.award_view_words(award, view, part);
        if !about.is_empty() {
            let about: Vec<String> = about.iter().map(|w| words(w)).collect();
            table.about.push(about.join(", "));
        }
        if part == MATRIX {
            let mut legend: Vec<String> = Stage::ALL
                .iter()
                .rev()
                .map(|s| match s {
                    Stage::NotSubmitted => format!("C {}", words("Confirmed")),
                    s => format!("{} {}", letter(*s), words(s.label())),
                })
                .collect();
            legend.push(words(&plural(table.rows.len(), "line")));
            table.about.push(legend.join(", "));
        } else if part != TOTALS {
            table.about.push(words(&plural(table.rows.len(), "line")));
        }
        table
    }

    /// The contacts a file is about: those that are ticked, or all of the view.
    fn report_contacts(&self, award: &Award, view: &View, only: &[String]) -> Vec<String> {
        let mut ids: Vec<String> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let list = self.award_contacts(award, view);
        // Oldest first, as other programs write them.
        let mut list: Vec<_> = list.iter().collect();
        list.sort_by_key(|m| m.at);
        for made in list {
            let fits = only.is_empty() || only.contains(&made.id);
            if fits && seen.insert(&made.id) {
                ids.push(made.id.clone());
            }
        }
        ids
    }

    /// Writes what a view shows into a new file in the documents folder. `only` are the contacts that are chosen, or none.
    pub fn write_award(
        &mut self,
        award: &Award,
        view: &View,
        part: &'static str,
        form: Form,
        only: &[String],
    ) -> Result<(String, PathBuf), String> {
        let content = match form {
            Form::Adif | Form::Adx | Form::Cabrillo => {
                let ids = self.report_contacts(award, view, only);
                let entries: Vec<_> = ids.iter().filter_map(|id| self.entry(id)).collect();
                if entries.is_empty() {
                    return Err("There is no contact in the list".into());
                }
                let version = env!("CARGO_PKG_VERSION");
                let created = format!("{} {}", today(), clock().replace(':', ""));
                match form {
                    Form::Adif => adif::export(&entries, version, &created),
                    Form::Adx => adif::export_xml(&entries, version, &created),
                    _ => {
                        // It is about no contest, but the form wants a name.
                        let contest = match self.contest_id() {
                            id if id.is_empty() => award.short.to_uppercase().replace(' ', "-"),
                            id => id,
                        };
                        let own = self.text("Callsign").trim().to_uppercase();
                        let created = format!("Perfect SDR {version}");
                        let head = [
                            ("CALLSIGN", own),
                            ("CONTEST", contest),
                            ("CREATED-BY", created),
                        ];
                        cabrillo::write(&entries, &head)?
                    }
                }
                .into_bytes()
            }
            form => {
                let mut table = self.award_table(award, view, part);
                if part == CONTACTS && !only.is_empty() {
                    let list = self.award_contacts(award, view);
                    let mut keep = list.iter().map(|m| only.contains(&m.id));
                    table.rows.retain(|_| keep.next().unwrap_or(true));
                }
                match form {
                    Form::Csv => csv(&table).into_bytes(),
                    Form::Text => columns(&table).into_bytes(),
                    Form::Excel => excel(&table).into_bytes(),
                    _ => table.pdf(),
                }
            }
        };
        let folder = files::folder(Folder::Documents)?;
        let what = if form.has_contacts() { CONTACTS } else { part };
        let what = t(what).to_lowercase();
        let name = files::clean(&format!("{} {what} {}", award.short, date()));
        let path = files::free(&folder, &name, form.ending());
        write_safely(&path, &content)
            .map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
        Ok((format!("Saved in {}", path.display()), path))
    }

    /// Writes what the screen shows.
    pub fn save_award(&mut self, form: Form) {
        let Some(award) = self.open_award() else {
            return;
        };
        let (view, part, only) = (
            self.award_view(),
            self.option(PART),
            self.chosen_award_contacts(),
        );
        let result = self.write_award(&award, &view, part, form, &only);
        self.tell(result.map(|r| r.0));
    }

    /// Prints what the screen shows, or opens it as a PDF file where there is no printer.
    pub fn print_award(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(award) = self.open_award() else {
            return;
        };
        let (view, part, only) = (
            self.award_view(),
            self.option(PART),
            self.chosen_award_contacts(),
        );
        let result = self.write_award(&award, &view, part, Form::Pdf, &only);
        let result = result.and_then(|(words, path)| {
            let printed = self.print_file(&path, cx)?;
            Ok(format!("{words}{printed}"))
        });
        self.tell(result);
    }
}

const MISSING_COLUMN: &str = crate::awards::MISSING;

/// The texts of the info buttons.
pub const HELP: &[(&str, &str)] = &[(
    "Award files",
    "Saves what is shown now as a file in the documents folder, or prints it. ADIF, ADIF as XML and Cabrillo have the whole contacts behind it. If contacts are ticked, only those are saved.",
)];

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> Table {
        Table {
            title: "DXCC: Totals".into(),
            about: vec!["Q1ABC".into()],
            columns: vec![("Name".into(), Side::Left), ("Worked".into(), Side::Right)],
            rows: vec![
                vec!["Bonaire, \"BES\"".into(), "7".into()],
                vec!["Åland & more".into(), "012".into()],
            ],
            ..Table::default()
        }
    }

    #[test]
    fn writes_tables_for_a_spreadsheet() {
        let text = csv(&table());
        let lines: Vec<&str> = text.trim_start_matches('\u{feff}').split("\r\n").collect();
        assert_eq!(
            lines,
            [
                "Name,Worked",
                "\"Bonaire, \"\"BES\"\"\",7",
                "Åland & more,012",
                ""
            ]
        );
        let text = excel(&table());
        assert!(text.contains("<Worksheet ss:Name=\"DXCC Totals\">"));
        assert!(text.contains("<Data ss:Type=\"Number\">7</Data>"));
        assert!(text.contains("<Data ss:Type=\"String\">012</Data>"));
        assert!(text.contains("Åland &amp; more"));
    }

    #[test]
    fn puts_columns_below_each_other() {
        let text = columns(&table());
        let lines: Vec<&str> = text.lines().skip(3).collect();
        assert_eq!(
            lines,
            [
                "Name            Worked",
                "----------------------",
                "Bonaire, \"BES\"       7",
                "Åland & more       012",
            ]
        );
    }
}
