// SPDX-License-Identifier: MPL-2.0

//! Tables, charts and maps of the satellites on paper.

use super::axes::{Line, times};
use super::tables::Sheet;
use crate::orbit::{self, Pass, SATELLITES};
use crate::print::{Paper, letters_wide, papers};
use crate::station::Station;
use crate::words::t;

/// Millimetres that stay empty around everything.
const EDGE: f32 = 12.0;
/// Size of the letters in the tables, in points, and from one line to the next in millimetres.
const LETTERS: f32 = 8.0;
const LINE: f32 = 4.1;
/// The part of the map that is shown, without most of the Antarctic: how far north it begins, and its height in degrees.
const NORTH: f32 = 4.0;
const DEGREES: f32 = 154.0;

pub struct Pages {
    sheet: Sheet,
    lines: Vec<String>,
    wide: bool,
    pages: Vec<Paper>,
    /// Where the next thing goes, from the top.
    y: f32,
}

impl Pages {
    pub fn new(sheet: Sheet) -> Self {
        let lines = sheet.lines();
        let longest = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);
        let wide = letters_wide(longest, LETTERS) > 210.0 - 2.0 * EDGE;
        let mut this = Self {
            sheet,
            lines,
            wide,
            pages: Vec::new(),
            y: 0.0,
        };
        this.turn();
        let title = t(this.sheet.title.clone());
        this.page().write(true, 13.0, (EDGE, EDGE + 4.0), &title);
        this.y = EDGE + 10.0;
        for note in this.sheet.notes.clone() {
            let (y, note) = (this.y, t(note));
            // The width of a line of these letters on the page.
            let most = (this.width() / letters_wide(1, 8.0)) as usize;
            let mut line = String::new();
            let mut y = y;
            for word in note.split(' ') {
                if !line.is_empty() && line.chars().count() + word.chars().count() >= most {
                    this.page().write(false, 8.0, (EDGE, y), &line);
                    (y, line) = (y + LINE, String::new());
                }
                line += word;
                line.push(' ');
            }
            this.page().write(false, 8.0, (EDGE, y), &line);
            this.y = y + LINE;
        }
        this.y += 1.0;
        this
    }

    fn turn(&mut self) {
        self.pages.push(Paper::new(self.wide));
        self.y = EDGE + 3.0;
    }

    fn page(&mut self) -> &mut Paper {
        if self.pages.is_empty() {
            self.turn();
        }
        self.pages.last_mut().expect("there is a page")
    }

    fn size(&self) -> (f32, f32) {
        self.pages.last().map_or((210.0, 297.0), Paper::size)
    }

    fn width(&self) -> f32 {
        self.size().0 - 2.0 * EDGE
    }

    /// The world with the satellites, or with one of them, its way and the area that hears it.
    pub fn map(&mut self, station: &Station, one: Option<usize>) {
        let time = match one {
            Some(_) => station.moment().1,
            None => station.sky_time(),
        };
        let width = self.width().min(90.0 * 360.0 / DEGREES);
        let scale = width / 360.0;
        let height = DEGREES * scale;
        let (left, top) = ((self.size().0 - width) / 2.0, self.y);
        let to = |(x, y): (f32, f32)| (left + x * scale, top + (y - NORTH) * scale);
        let all = |part: &Vec<(f32, f32)>| part.iter().map(|p| to(*p)).collect::<Vec<_>>();
        let spot = |i: usize| {
            let at = station.sky.at(i, time)?;
            Some((
                SATELLITES[i].name,
                to(orbit::spot(at.latitude, at.longitude)),
            ))
        };
        let shown = match one {
            Some(i) => vec![i],
            None => station.satellites_wanted(),
        };
        let ways = one.map(|i| {
            let foot = station.sky.at(i, time);
            let foot = foot.map_or(Vec::new(), |at| orbit::footprint(&at));
            (station.sat_ways(i, time), foot)
        });
        let home = station.sky.home();
        let home = home.map(|h| to(orbit::spot(h.latitude, h.longitude)));
        let page = self.page();
        page.inside(left, top, width, height, |page| {
            for part in crate::draw::outline() {
                page.area(&all(part), 0.86);
            }
            for i in 1..12 {
                let x = i as f32 * 30.0;
                page.line(&[to((x, 0.0)), to((x, 180.0))], 0.2, 0.7);
                page.line(&[to((0.0, x)), to((360.0, x))], 0.2, 0.7);
            }
            if let Some((tracks, foot)) = &ways {
                let [past, next] = &**tracks;
                for (parts, width, gray) in [(past, 0.5, 0.55), (next, 1.0, 0.0), (foot, 0.7, 0.3)]
                {
                    for part in parts {
                        page.line(&all(part), width, gray);
                    }
                }
            }
            if let Some((x, y)) = home {
                page.line(&[(x - 1.8, y), (x + 1.8, y)], 1.0, 0.0);
                page.line(&[(x, y - 1.8), (x, y + 1.8)], 1.0, 0.0);
            }
            for (name, (x, y)) in shown.into_iter().filter_map(spot) {
                page.rect(x - 0.9, y - 0.9, 1.8, 1.8, 0.0);
                let long = letters_wide(name.chars().count(), 7.0);
                let x = match x + long + 3.0 > left + width {
                    true => x - long - 1.6,
                    false => x + 1.6,
                };
                page.write(true, 7.0, (x, y - 0.8), name);
            }
        });
        frame(page, left, top, width, height);
        self.y = top + height + 7.0;
    }

    /// The pass over its time, with the scales of the screen.
    pub fn chart(&mut self, station: &Station, pass: &Pass) {
        let spots = station.curve(pass);
        if spots.len() < 2 {
            return;
        }
        let chart = station.chart_of(&spots);
        let title = format!(
            "{}, {} {} to {}, up to {:.0}°",
            pass.satellite().name,
            station.sat_date(pass.rise),
            station.sat_minute(pass.rise),
            station.sat_minute(pass.set),
            pass.highest
        );
        let (left, top) = (EDGE + 11.0, self.y + 9.0);
        let (width, height) = (self.width() - 24.0, 42.0);
        let title_at = (EDGE, self.y + 1.0);
        let to = |(x, y): (f32, f32)| (left + x * width, top + (1.0 - y) * height);
        let ahead = station.sat_wall(chart.from) - chart.from;
        let labels = times(chart.from, chart.to, 11.0, ahead);
        let page = self.page();
        page.write(true, 9.0, title_at, &t(title));
        for part in &chart.main.parts {
            let (Some(first), Some(last)) = (part.first(), part.last()) else {
                continue;
            };
            let mut hill: Vec<_> = part.iter().map(|p| to(*p)).collect();
            hill.extend([to((last.0, 0.0)), to((first.0, 0.0))]);
            page.area(&hill, 0.88);
        }
        for value in chart.main.axis.steps() {
            let y = chart.main.axis.place(value);
            page.line(&[to((0.0, y)), to((1.0, y))], 0.2, 0.6);
            let label = chart.main.label(value);
            let wide = letters_wide(label.chars().count(), 7.0);
            page.write(
                false,
                7.0,
                (left - wide - 1.0, to((0.0, y)).1 + 0.9),
                &label,
            );
        }
        for time in labels {
            let x = ((time - chart.from) / (chart.to - chart.from)) as f32;
            page.line(&[to((x, 0.0)), to((x, 1.0))], 0.2, 0.6);
            let label = station.sat_minute(time);
            let at = (
                to((x, 0.0)).0 - letters_wide(5, 7.0) / 2.0,
                top + height + 3.4,
            );
            page.write(false, 7.0, at, &label);
        }
        let draw = |page: &mut Paper, line: &Line, width: f32, gray: f32| {
            for part in &line.parts {
                let points: Vec<_> = part.iter().map(|p| to(*p)).collect();
                page.line(&points, width, gray);
            }
        };
        draw(page, &chart.main, 1.2, 0.0);
        page.write(false, 7.0, (left, top - 1.4), &t(chart.main.name()));
        if let Some(second) = &chart.second {
            draw(page, second, 0.7, 0.45);
            for value in second.axis.steps() {
                let y = to((0.0, second.axis.place(value))).1 + 0.9;
                page.write(false, 7.0, (left + width + 1.0, y), &second.label(value));
            }
            let name = t(second.name());
            let wide = letters_wide(name.chars().count(), 7.0);
            page.write(false, 7.0, (left + width - wide, top - 1.4), &name);
        }
        frame(page, left, top, width, height);
        self.y = top + height + 10.0;
    }

    /// A line for each satellite with a bar for each pass.
    pub fn schedule(&mut self, station: &Station) {
        let all = station.satellites_wanted();
        let passes = station.schedule_passes();
        let start = station.sky_time();
        let whole = station.schedule_hours() * 3600.0;
        let line = (110.0 / all.len().max(1) as f32).min(6.0);
        let (left, top) = (EDGE + 30.0, self.y + 6.0);
        let width = self.width() - 30.0;
        let height = line * all.len() as f32;
        let place = |time: f64| left + ((time - start) / whole).clamp(0.0, 1.0) as f32 * width;
        let ahead = station.sat_wall(start) - start;
        let labels = times(start, start + whole, width / 14.0, ahead);
        let page = self.page();
        for time in labels {
            let x = place(time);
            let new_day = (time + ahead).rem_euclid(86_400.0) < 1.0;
            let (wide, gray) = if new_day { (0.8, 0.3) } else { (0.2, 0.7) };
            page.line(&[(x, top), (x, top + height)], wide, gray);
            let label = match new_day {
                true => station.sat_date(time)[5..].to_string(),
                false => station.sat_minute(time),
            };
            let x = x - letters_wide(5, 7.0) / 2.0;
            page.write(new_day, 7.0, (x, top - 1.4), &label);
        }
        for (i, satellite) in all.iter().enumerate() {
            let y = top + i as f32 * line;
            page.line(&[(left, y + line), (left + width, y + line)], 0.2, 0.7);
            let name = SATELLITES[*satellite].name;
            let size = (line * 1.6).min(8.0);
            page.write(false, size, (EDGE, y + line * 0.75), name);
            for pass in passes.iter().filter(|p| p.satellite == *satellite) {
                let (from, to) = (place(pass.rise), place(pass.set));
                let high = line * (0.25 + 0.65 * pass.highest as f32 / 90.0);
                page.rect(from, y + line - high, (to - from).max(0.4), high, 0.2);
            }
        }
        frame(page, left, top, width, height);
        self.y = top + height + 7.0;
    }

    /// The lines of the table, with its head again on every page.
    pub fn table(&mut self) {
        let longest = self.lines.iter().map(|l| l.chars().count());
        let longest = longest.max().unwrap_or(1).max(1);
        let size = LETTERS.min(LETTERS * self.width() / letters_wide(longest, LETTERS));
        let lines = std::mem::take(&mut self.lines);
        let Some((head, rows)) = lines.split_first() else {
            return;
        };
        let end = |this: &Self| this.size().1 - EDGE - 6.0;
        let top = |this: &mut Self| {
            let (y, width) = (this.y + 2.0, this.width());
            let page = this.page();
            page.write(true, size, (EDGE, y), head);
            page.line(&[(EDGE, y + 1.4), (EDGE + width, y + 1.4)], 0.5, 0.3);
            this.y = y + LINE + 0.8;
        };
        if self.y + 4.0 * LINE > end(self) {
            self.turn();
        }
        top(self);
        for row in rows {
            if self.y > end(self) {
                self.turn();
                top(self);
            }
            let y = self.y;
            self.page().write(false, size, (EDGE, y), row);
            self.y += LINE;
        }
    }

    pub fn file(mut self) -> Vec<u8> {
        let count = self.pages.len();
        for (i, page) in self.pages.iter_mut().enumerate() {
            let y = page.size().1 - EDGE + 2.0;
            let text = t(format!("Perfect SDR, page {} of {count}", i + 1));
            page.write(false, 7.0, (EDGE, y), &text);
        }
        papers(&self.pages)
    }
}

fn frame(page: &mut Paper, x: f32, y: f32, width: f32, height: f32) {
    let (right, down) = (x + width, y + height);
    page.line(
        &[(x, y), (right, y), (right, down), (x, down), (x, y)],
        0.6,
        0.2,
    );
}

#[cfg(test)]
mod tests {
    use super::super::tables::Column;
    use super::*;

    #[test]
    fn a_long_table_has_its_head_on_every_page() {
        let sheet = Sheet {
            title: "Next passes of ISS".into(),
            notes: vec!["Seen from JO40ab".into()],
            columns: vec![Column {
                name: "Date",
                long: "Date",
                unit: "",
                width: 1.0,
                right: false,
                rank: 0,
            }],
            rows: (0..150).map(|i| vec![format!("line {i}")]).collect(),
        };
        let mut pages = Pages::new(sheet);
        pages.table();
        let file = String::from_utf8_lossy(&pages.file()).into_owned();
        assert!(file.contains("/Count 3 "));
        assert_eq!(file.matches("(Date) Tj").count(), 3);
        assert_eq!(file.matches("(line ").count(), 150);
        assert!(file.contains("(Perfect SDR, page 3 of 3) Tj"));
    }
}
