// SPDX-License-Identifier: MPL-2.0

//! The Scan screen: what to go through on the left, the whole band and what was found beside it.

use gpui::{Context, Div, div, px, rgb};

use super::*;
use crate::scan::{CARE, FROM, GROUP, HEARD, MODE, PRESETS, STEP, TO, WAIT, WHERE};
use crate::screen::mhz;
use crate::words::prelude::*;

/// What is chosen for the time after a signal was found, each with its name.
const AFTER: [(&str, &str); 3] = [
    ("When something is heard", HEARD),
    ("Wait for an answer", WAIT),
    ("Speed", CARE),
];

fn ago(seconds: f64) -> String {
    match seconds {
        s if s < 1.5 => "Now".into(),
        s if s < 90.0 => format!("{s:.0} s ago"),
        s if s < 5400.0 => format!("{:.0} min ago", s / 60.0),
        s => format!("{:.0} h ago", s / 3600.0),
    }
}

impl Station {
    pub(super) fn scan_wide(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let words = self.is_scanning().then(|| self.scan_words());
        let color = self.current().map_or(hue().text, Radio::color);
        let head = self
            .page_head("\u{2039} Listen", Screen::Receive, "Scan", cx)
            .child(self.radio_button(cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(color))
                    .children(words),
            )
            // Nothing to clear while nothing was found.
            .when(!self.scan.found.is_empty(), |d| {
                d.child(
                    pictured("clear", "trash", "Clear list", false)
                        .on_click(Self::act(cx, |s| s.scan.found.clear())),
                )
            });
        let upright = self.is_upright();
        let above = match self.scans_memories() {
            // There is no band to show, but the radio on each of the frequencies.
            true => self.panes(cx),
            false => self
                .panorama(cx)
                .relative()
                .overflow_hidden()
                .child(rounded_off(tight(14.0), None)),
        };
        let signal = column()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .gap(px(tight(10.0)))
            .child(
                div()
                    .flex()
                    .flex_grow(1.15)
                    .flex_basis(px(0.0))
                    .min_h_0()
                    .child(above),
            )
            .child(self.found_card(cx));
        let controls = self.scan_card(cx);
        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .px(px(tight(12.0)))
            .pb(px(tight(12.0)))
            .gap(px(tight(10.0)))
            .map(|d| match upright {
                true => d
                    .flex_col()
                    .child(signal)
                    .child(controls.w_full().h(gpui::relative(0.45))),
                false => d.child(controls.w(px(wide(322.0)))).child(signal),
            });
        vec![head.into_any_element(), body.into_any_element()]
    }

    fn scan_card(&self, cx: &mut Context<Self>) -> Div {
        let memories = self.scans_memories();
        let presets = PRESETS.iter().map(|p| {
            let on = self.is_preset(p);
            let (back, text, faint) = match on {
                true => (hue().selected, hue().selected_text, hue().selected_text),
                false => (hue().header, hue().text_strong, hue().text_dim),
            };
            column()
                .id(p.name)
                .items_center()
                .justify_center()
                .min_h(px(tight(48.0)))
                .rounded(px(tight(12.0)))
                .cursor_pointer()
                .whitespace_nowrap()
                .bg(rgb(back))
                .child(
                    bold(p.name)
                        .text_size(px(letters(15.0)))
                        .line_height(px(wide(19.0)))
                        .text_color(rgb(text)),
                )
                .child(
                    div()
                        .text_size(px(letters(11.5)))
                        .line_height(px(wide(15.0)))
                        .text_color(rgb(faint))
                        .child(format!("{:.0}\u{2013}{:.0}", p.from.floor(), p.to.ceil())),
                )
                .on_click(Self::act(cx, move |s| s.scan_preset(p)))
        });
        let choice =
            |name: &'static str, value: String, key: &'static str, cx: &mut Context<Self>| {
                let line = line()
                    .id(name)
                    .relative()
                    .cursor_pointer()
                    .whitespace_nowrap()
                    .child(self.label(name, key, cx).flex_1())
                    .child(dim(format!("{value} {MORE}")));
                self.sheet_button(name, Sheet::ScanMode, line, cx)
            };
        // What is gone through, and right below it the button that begins.
        let mut what: Vec<AnyElement> = Vec::new();
        if memories {
            what.push(above("Group").into_any_element());
            what.push(self.option_chips(GROUP, cx).into_any_element());
        } else {
            what.push(columns(3, presets.collect::<Vec<_>>()).into_any_element());
            let edges = [
                self.named_field("From, MHz", FROM, "", cx),
                self.named_field("To, MHz", TO, "", cx),
            ];
            what.push(columns(2, edges).into_any_element());
            let step = format!("{}, {}", self.option(STEP), self.option(MODE));
            what.push(choice("Step and mode", step, STEP, cx).into_any_element());
        }
        // How it goes on after a signal. Each choice is open, so that nothing hides behind another window.
        let name = |name: &'static str, key: &'static str, cx: &mut Context<Self>| {
            self.label(name, key, cx)
                .pt(px(tight(4.0)))
                .text_size(px(small()))
                .text_color(rgb(hue().text_dim))
        };
        let mut how: Vec<AnyElement> = Vec::new();
        for (label, key) in AFTER {
            how.push(name(label, key, cx).into_any_element());
            how.push(self.option_chips(key, cx).into_any_element());
        }
        how.push(
            self.slide_row(
                "Threshold",
                Slider::Threshold,
                format!("{:.0} dB", self.threshold()),
                cx,
            )
            .into_any_element(),
        );
        let scanning = self.is_scanning();
        let deeds = [
            chip("skip", "Skip", false)
                .h(px(tight(44.0)))
                .on_click(Self::act(cx, Self::skip_this)),
            chip("go on", "Go on", false)
                .h(px(tight(44.0)))
                .on_click(Self::act(cx, Self::scan_on)),
        ];
        let start = chip("scan", if scanning { "Stop" } else { "Start" }, scanning)
            .flex_none()
            .h(px(tight(56.0)))
            .rounded(px(tight(12.0)))
            .text_size(px(letters(18.0)))
            .font_weight(BOLD)
            .on_click(Self::act(cx, Self::toggle_scan));
        // A computer has them only while there is something to skip.
        let deeds = (scanning || !desk()).then(|| columns(2, deeds));
        let list = |parts: Vec<AnyElement>| {
            column()
                .id("scan controls")
                .pr(px(tight(10.0)))
                .flex_1()
                .min_h_0()
                .gap(px(tight(9.0)))
                .overflow_y_scroll()
                .children(parts)
        };
        let card = card()
            .flex_none()
            .min_h_0()
            .gap(px(tight(9.0)))
            .child(self.option_segments(WHERE, cx));
        // An upright tablet has little height for the card: there everything scrolls above the buttons.
        if self.is_upright() {
            what.extend(how);
            return card
                .child(self.scrolls("scan controls", list(what), cx))
                .children(deeds)
                .child(start);
        }
        card.child(column().flex_none().gap(px(tight(9.0))).children(what))
            .child(start)
            .children(deeds)
            .child(self.scrolls("scan controls", list(how), cx))
    }

    fn found_card(&self, cx: &mut Context<Self>) -> Div {
        let time = now();
        let color = self.current().map_or(hue().text, Radio::color);
        // Frequency, name, level, highest, last heard, times, buttons.
        let line = |cells: [Div; 6], last: Div| {
            let [hz, name, level, highest, heard, times] = cells;
            row()
                .w_full()
                .flex_none()
                .px(px(tight(10.0)))
                .gap(px(tight(12.0)))
                .whitespace_nowrap()
                .child(hz.flex_none().w(px(wide(92.0))))
                .child(name.flex_1().min_w_0().truncate())
                .child(level.flex_1().min_w_0())
                .child(highest.flex_none().w(px(wide(58.0))))
                .child(heard.flex_none().w(px(wide(84.0))))
                .child(times.flex_none().w(px(wide(44.0))))
                .child(last.flex_none().w(px(wide(150.0))))
        };
        let text = |t: String| div().child(t);
        let head = line(
            [
                self.label("Frequency", "Found signals", cx),
                text("Name".into()),
                text("Level".into()),
                text("Highest".into()),
                text("Last heard".into()),
                text("Times".into()),
            ],
            div(),
        );
        let rows: Vec<_> = self
            .scan
            .found
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let (hz, mode) = (f.frequency, f.mode);
                let skipped = self.is_skipped(hz);
                let present = time - f.last < 1.5;
                let near =
                    |m: &&crate::records::Memory| (m.frequency - hz).abs() < mode.width() * 400.0;
                let memory = self.memories.iter().find(near);
                let part = |db: f32| ((db + 8.0) / 78.0).clamp(0.01, 1.0);
                let level = if present { part(f.above) } else { 0.0 };
                let buttons = row()
                    .justify_end()
                    .gap(px(tight(6.0)))
                    .when(memory.is_none(), |d| {
                        d.child(
                            chip("save", "Save", false)
                                .when(present, |d| d.bg(rgb(hue().header)))
                                .on_click(cx.listener(move |s, _: &gpui::ClickEvent, _, cx| {
                                    cx.stop_propagation();
                                    let saved = s.add_memory(None, hz, mode, "Other");
                                    s.say(match saved {
                                        Ok(m) => format!("Saved as {}", m.name),
                                        Err(e) => e,
                                    });
                                    cx.notify();
                                })),
                        )
                    })
                    .child(
                        chip("skip", if skipped { "Skipped" } else { "Skip" }, skipped)
                            .when(present && !skipped, |d| d.bg(rgb(hue().header)))
                            .on_click(cx.listener(move |s, _: &gpui::ClickEvent, _, cx| {
                                cx.stop_propagation();
                                s.skip(hz, !skipped);
                                cx.notify();
                            })),
                    );
                let name = match memory {
                    Some(m) => text(m.name.clone()),
                    None => dim(format!("{}, not saved", mode.label())),
                };
                line(
                    [
                        bold(mhz(hz)).text_color(rgb(hue().text_strong)),
                        name,
                        self.meter(level, part(f.highest), color, 9.0),
                        text(format!("{:.0} dB", f.highest)),
                        text(ago(time - f.last)),
                        text(f.times.to_string()),
                    ],
                    buttons,
                )
                .id(("found", i))
                .min_h(px(tight(50.0)))
                .border_b_1()
                .border_color(rgb(hue().line))
                .cursor_pointer()
                .when(present, |d| {
                    d.bg(rgb(hue().button)).rounded(px(tight(10.0)))
                })
                .when(skipped, |d| d.opacity(0.55))
                .on_click(Self::act(cx, move |s| s.hear(hz)))
            })
            .collect();
        let empty = rows.is_empty();
        // Until the first signal the band has the room, and one line says what will be here.
        if empty {
            let text = "Signals are listed here as soon as they are found.";
            return card()
                .flex_none()
                .flex_row()
                .items_center()
                .gap(px(tight(10.0)))
                .child(icon("log", wide(18.0), hue().text_dim))
                .child(dim(text));
        }
        let list = column()
            .id("found rows")
            .pr(px(tight(8.0)))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(rows);
        card()
            .flex_1()
            .min_h_0()
            .px(px(tight(8.0)))
            .py(px(tight(4.0)))
            .gap(px(0.0))
            .child(
                head.h(px(tight(38.0)))
                    .text_size(px(small()))
                    .text_color(rgb(hue().text_dim)),
            )
            .child(self.scrolls("found rows", list, cx))
    }

    /// In which steps the band is gone through, and how the signals are heard.
    pub(super) fn scan_sheet(&self, cx: &mut Context<Self>) -> Div {
        let name = |name: &'static str, key: &'static str, cx: &mut Context<Self>| {
            self.label(name, key, cx)
                .pt(px(tight(4.0)))
                .text_size(px(small()))
                .text_color(rgb(hue().text_dim))
        };
        let mut sheet = column().child(self.sheet_head("Step and mode", cx));
        for (label, key) in [("Step", STEP), ("Mode", MODE)] {
            sheet = sheet
                .child(name(label, key, cx))
                .child(self.option_chips(key, cx));
        }
        sheet
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_when_it_was_heard() {
        assert_eq!(ago(0.4), "Now");
        assert_eq!(ago(20.0), "20 s ago");
        assert_eq!(ago(600.0), "10 min ago");
        assert_eq!(ago(7200.0), "2 h ago");
    }
}
