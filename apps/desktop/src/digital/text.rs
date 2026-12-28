// SPDX-License-Identifier: MPL-2.0

//! The text that is read, with its times and with what was sent. Every word can be pressed.

use std::ops::Range;

use gpui::{
    AnyElement, AnyView, App, Context, Div, HighlightStyle, InteractiveText, Pixels, Point, Render,
    SharedString, Stateful, StyledText, UnderlineStyle, Window, div, px, rgb,
};

use super::kit::*;
use super::log::{Line, Who};
use super::tabs::NAMES;
use super::water::color_of;
use super::*;
use crate::cluster::Worked;
use crate::windows::Module;

pub const SIZE: &str = "Digital text size";
pub const SIZES: [&str; 4] = ["Small", "Normal", "Large", "Very large"];
pub const COLORS: &str = "Digital text colors";
pub const COLOR_CHOICES: [&str; 5] = [
    "From the theme",
    "White on black",
    "Green on black",
    "Amber on black",
    "Black on white",
];
pub const TIMES: &str = "Times beside the text";
pub const WORD_MENU: &str = "Word menu";
/// Lines that are drawn at first, and how many more each time.
const LINES: usize = 200;

/// Where a link stands in a text.
fn links(text: &str) -> Vec<Range<usize>> {
    let mut all = Vec::new();
    let mut from = 0;
    for word in text.split_inclusive(char::is_whitespace) {
        let start = from;
        from += word.len();
        let word = word
            .trim_end()
            .trim_end_matches(['.', ',', ';', ')', '!', '?']);
        let low = word.to_ascii_lowercase();
        let has_place = |p: &str| low.strip_prefix(p).is_some_and(|rest| rest.contains('.'));
        if ["http://", "https://", "www."].iter().any(|p| has_place(p)) {
            all.push(start..start + word.len());
        }
    }
    all
}

/// The address for the browser.
pub fn address(link: &str) -> String {
    match link.to_ascii_lowercase().starts_with("www.") {
        true => format!("https://{link}"),
        false => link.into(),
    }
}

/// Paper, letters of others, own letters, and what is said beside.
fn colors(name: &str) -> (u32, u32, u32, u32) {
    match name {
        "White on black" => (0x000000, 0xf2f2f2, 0xff8a70, 0x8c8c8c),
        "Green on black" => (0x000000, 0x58e070, 0xffc24a, 0x3f8f4e),
        "Amber on black" => (0x000000, 0xffb840, 0x7cc8ff, 0x9a7434),
        "Black on white" => (0xffffff, 0x111111, 0xb3261e, 0x6b6b6b),
        _ => {
            let paper = if crate::themes::is_bright() {
                hue().input
            } else {
                hue().well
            };
            (paper, hue().text_strong, hue().accent, hue().text_dim)
        }
    }
}

/// What the app knows about a callsign.
#[derive(Clone, Debug, PartialEq)]
pub struct Known {
    pub country: String,
    pub worked: Worked,
}

impl Known {
    pub fn label(&self) -> &'static str {
        self.worked.label()
    }

    /// What is new stands out.
    pub fn color(&self) -> u32 {
        match self.worked {
            Worked::Country | Worked::Band | Worked::Mode => hue().accent,
            Worked::New => hue().text_strong,
            _ => hue().text_dim,
        }
    }
}

/// The words beside the mouse.
struct Tip(SharedString);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl gpui::IntoElement {
        div()
            .px(px(8.0))
            .py(px(4.0))
            .rounded(px(6.0))
            .bg(rgb(hue().popup))
            .border_1()
            .border_color(rgb(hue().edge))
            .text_color(rgb(hue().text))
            .text_size(px(small()))
            .child(self.0.clone())
    }
}

impl Station {
    /// What a contact with this station would bring. The answer is kept for a while, because the text is drawn often.
    pub fn known_call(&self, call: &str) -> Known {
        let call = call.to_uppercase();
        let mut kept = self.digital.known.borrow_mut();
        if let Some((until, known)) = kept.get(&call)
            && *until > self.ticks
        {
            return known.clone();
        }
        let marks = self.worked_word(&call);
        let known = Known {
            country: marks.country,
            worked: marks.worked,
        };
        if kept.len() > 500 {
            kept.clear();
        }
        kept.insert(call, (self.ticks + 200, known.clone()));
        known
    }

    pub fn known_words(&self, call: &str) -> String {
        let known = self.known_call(call);
        let country = match known.country.as_str() {
            "" => String::new(),
            country => format!("{country}, "),
        };
        format!("{}: {country}{}", call.to_uppercase(), known.label())
    }

    fn letters_of_text(&self) -> f32 {
        let more = match self.option(SIZE) {
            "Small" => -1.5,
            "Large" => 3.0,
            "Very large" => 8.0,
            _ => 0.5,
        };
        normal() + more
    }

    /// A press on a word: a link opens, anything else shows what can be done with it.
    fn press_word(&mut self, line: &str, index: usize, position: Point<Pixels>, cx: &mut App) {
        if let Some(link) = links(line).into_iter().find(|l| l.contains(&index)) {
            return cx.open_url(&address(&line[link]));
        }
        if let Some(word) = words::word_at(line, index) {
            self.digital.word = line[word].to_string();
            self.popup = Some(Popup {
                name: WORD_MENU,
                position,
            });
        }
    }

    fn text_line(
        &self,
        id: String,
        line: &Line,
        (heard, sent, soft): (u32, u32, u32),
        has_clock: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let is_sent = line.who == Who::Sent;
        let text = line.text.clone();
        let mut marks: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
        let mut tips: Vec<(Range<usize>, String)> = Vec::new();
        for link in links(&text) {
            let style = HighlightStyle {
                underline: Some(UnderlineStyle {
                    thickness: px(1.0),
                    ..Default::default()
                }),
                ..Default::default()
            };
            marks.push((link, style));
        }
        if !is_sent {
            for call in words::calls(&text) {
                if marks
                    .iter()
                    .any(|m| m.0.start < call.end && call.start < m.0.end)
                {
                    continue;
                }
                tips.push((call.clone(), self.known_words(&text[call.clone()])));
                let style = HighlightStyle {
                    font_weight: Some(BOLD),
                    ..Default::default()
                };
                marks.push((call, style));
            }
        }
        marks.sort_by_key(|m| m.0.start);
        let is_loud = !is_sent && self.alarm_in(&text);
        let letters = StyledText::new(SharedString::from(text.clone())).with_highlights(marks);
        let parts = pressed(&text);
        let station = cx.entity();
        let spoken = raw(&text);
        let said = text.clone();
        let words = InteractiveText::new(SharedString::from(id.clone()), letters)
            .on_click(parts.clone(), move |index, window, cx| {
                let position = window.mouse_position();
                station.update(cx, |s, cx| {
                    s.press_word(&said, parts[index].start, position, cx);
                    cx.notify();
                });
            })
            .tooltip(move |index, _, cx: &mut App| -> Option<AnyView> {
                use gpui::AppContext;
                let tip = tips.iter().find(|t| t.0.contains(&index))?;
                let words = crate::words::t(tip.1.clone());
                Some(cx.new(|_| Tip(words)).into())
            });
        let clock = has_clock.then(|| {
            div()
                .flex_none()
                .w(px(wide(70.0)))
                .text_color(rgb(soft))
                .child(clock_at(line.time))
        });
        div()
            .id(SharedString::from(format!("{id} line")))
            .flex()
            .flex_none()
            .w_full()
            .gap(px(tight(8.0)))
            .text_color(rgb(if is_sent { sent } else { heard }))
            .when(is_sent, |d| d.italic())
            .when(is_loud, |d| {
                d.bg(rgb(hue().selected))
                    .text_color(rgb(hue().selected_text))
            })
            .named(spoken)
            .children(clock)
            .child(div().flex_1().min_w_0().child(words))
    }

    /// The text of the chosen place.
    pub fn digital_text_box(&self, cx: &mut Context<Self>) -> Div {
        let (paper, heard, sent, soft) = colors(self.option(COLORS));
        let letters = self.letters_of_text();
        let box_of = || {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(90.0))
                .overflow_hidden()
                .rounded(px(tight(10.0)))
                .bg(rgb(paper))
                .text_color(rgb(heard))
                .text_size(px(letters))
                .line_height(px((letters * 1.42).round()))
        };
        if let Some(body) = self.other_reading(cx) {
            return box_of().p(px(tight(10.0))).child(body);
        }
        let log = &self.digital.tabs.chosen().log;
        if log.is_empty() {
            let words = match self.digital_receiver().is_some() {
                true => "Text appears here. Click a signal in the waterfall.",
                false => "Connect a radio first. Then click a signal in the waterfall.",
            };
            return box_of()
                .p(px(tight(10.0)))
                .child(div().text_color(rgb(soft)).child(words));
        }
        let shown = LINES * (1 + self.digital.more_lines);
        let skipped = log.lines.len().saturating_sub(shown);
        let more = (skipped > 0).then(|| {
            small_chip("earlier lines", "Show earlier text", false)
                .on_click(Self::act(cx, |s| s.digital.more_lines += 1))
        });
        let has_clock = self.is_on(TIMES);
        let id = self.digital.tabs.chosen().id;
        let lines: Vec<_> = log
            .lines
            .iter()
            .enumerate()
            .skip(skipped)
            .map(|(i, l)| {
                self.text_line(
                    format!("text {id} {i}"),
                    l,
                    (heard, sent, soft),
                    has_clock,
                    cx,
                )
            })
            .collect();
        let list = column()
            .id("received text")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(tight(10.0)))
            .py(px(tight(6.0)))
            .children(more)
            .children(lines);
        self.stick_to_end(log.lines.back().map_or(0, |l| l.text.len()) + log.lines.len() * 1_000);
        box_of()
            .child(self.scrolls("received text", list, cx))
            .children(self.picture_below_text(id, cx))
    }

    /// Keeps the newest line in sight, unless somebody has gone back to read something.
    fn stick_to_end(&self, length: usize) {
        let handle = self.scrolled.of("received text");
        let key = (self.digital.tabs.chosen().id, length);
        let before = self.digital.stuck.replace(key);
        let hidden = handle.max_offset().y;
        let is_low = hidden + handle.offset().y < px(60.0);
        if before.0 != key.0 || before.1 != key.1 && is_low {
            handle.scroll_to_bottom();
        }
    }

    /// Pictures and packets are no text.
    fn other_reading(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let reading = self.reading_of(self.digital.tabs.chosen().id)?;
        match self.digital_work() {
            DigitalWork::Text(mode) if mode.is_picture() => {
                let image = self.painted_digital(reading);
                let picture = img(image)
                    .w_full()
                    .h(px(wide(90.0)))
                    .object_fit(ObjectFit::Fill);
                Some(picture.into_any_element())
            }
            DigitalWork::Packets(_) if !reading.packets.is_empty() => {
                Some(self.packet_list(reading, cx))
            }
            _ => None,
        }
    }

    fn packet_list(&self, reading: &DigitalReading, cx: &mut Context<Self>) -> AnyElement {
        let home = self.sky.home();
        let rows = reading.packets.iter().rev().take(200).map(|heard| {
            let (from, words) = shown_words(heard, home);
            row()
                .flex_none()
                .items_start()
                .gap(px(tight(10.0)))
                .child(dim(clock_at(seconds(heard))).flex_none())
                .child(bold(raw(from)).flex_none())
                .child(div().flex_1().min_w_0().child(words))
        });
        let list = column()
            .id("packets")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(rows.collect::<Vec<_>>());
        self.scrolls("packets", list, cx).into_any_element()
    }

    /// The tabs with their modes, and the places of the open one.
    pub fn digital_tabs(&self, cx: &mut Context<Self>) -> Div {
        let tabs = &self.digital.tabs;
        let all = (0..tabs.all.len()).map(|number| {
            let (mode, reversed) = self.mode_of_tab(number);
            let label = format!("{}: {}", number + 1, name_of(mode, reversed));
            small_chip(format!("digital tab {number}"), label, number == tabs.open)
                .on_click(Self::act(cx, move |s| s.open_digital_tab(number)))
        });
        let all: Vec<_> = all.collect();
        let several = all.len() > 1;
        let open = tabs.open;
        let close = several.then(|| {
            small_chip("close digital tab", "×", false)
                .named("Close this tab")
                .on_click(Self::act(cx, move |s| s.close_digital_tab(open)))
        });
        let add = small_chip("new digital tab", "+", false)
            .named("New tab")
            .on_click(Self::act(cx, Self::add_digital_tab));
        let places = NAMES.iter().enumerate().map(|(number, name)| {
            let is_used = tabs.now().channels[number].is_some();
            let label = if is_used {
                name.to_string()
            } else {
                format!("+ {name}")
            };
            small_chip(format!("place {name}"), label, false)
                .text_color(rgb(if is_used {
                    color_of(number)
                } else {
                    hue().text_dim
                }))
                .when(tabs.active == number, |d| {
                    d.pressed(true)
                        .border_1()
                        .border_color(rgb(color_of(number)))
                })
                .on_click(Self::act(cx, move |s| s.choose_digital_place(number)))
        });
        let places: Vec<_> = places.collect();
        let active = tabs.active;
        let end = (active > 0).then(|| {
            small_chip("end place", "End", false)
                .on_click(Self::act(cx, move |s| s.end_digital_place(active)))
        });
        row()
            .flex_none()
            .flex_wrap()
            .gap(px(tight(6.0)))
            .children(all)
            .child(add)
            .children(close)
            .child(div().flex_1())
            .children(places)
            .children(end)
            .children(self.info("Digital places", cx))
            .children(
                self.out_button(Module::DigitalText, cx)
                    .filter(|_| !phone()),
            )
    }

    /// What can be done with the whole text.
    pub fn digital_text_buttons(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let small = |id: &'static str, label: &'static str, on: bool| small_chip(id, label, on);
        flowing("digital text buttons")
            .children([
                small("read again", "Read again", false)
                    .on_click(Self::act(cx, Self::read_digital_again)),
                small("save digital", "Save", false)
                    .on_click(Self::act(cx, Self::save_digital_text)),
                small("clear digital", "Clear", false)
                    .on_click(Self::act(cx, Self::clear_digital_text)),
                self.switch_chip(TIMES, "Times", cx),
                self.option_chip(SIZE, &small, cx),
                self.option_chip(COLORS, &small, cx),
            ])
            .children(self.info("Read again", cx))
    }

    /// In one line, for a phone: whether something is read, how strong it is, and what is needed most.
    fn digital_state_line(&self, cx: &mut Context<Self>) -> Div {
        let reading = self.reading_of(self.digital.tabs.chosen().id);
        let snr = reading.and_then(|r| r.text.snr);
        let words = match (reading, snr) {
            (Some(r), Some(snr)) if r.text.is_locked => format!("Reading, {snr:.0} dB"),
            (Some(r), None) if r.text.is_locked => "Reading".into(),
            _ => "Waiting for a signal".into(),
        };
        row()
            .flex_none()
            .gap(px(8.0))
            .child(dim(words).flex_1().min_w_0().truncate())
            .child(
                small_chip("save digital", "Save", false)
                    .on_click(Self::act(cx, Self::save_digital_text)),
            )
            .child(
                small_chip("clear digital", "Clear", false)
                    .on_click(Self::act(cx, Self::clear_digital_text)),
            )
    }

    /// The window with the text alone.
    pub fn digital_text_part(&self, cx: &mut Context<Self>) -> Div {
        if phone() {
            // The meters have a page of their own there.
            return card()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .child(self.digital_tabs(cx))
                .children(self.announced_row(cx))
                .child(self.digital_text_box(cx))
                .child(self.digital_state_line(cx));
        }
        card()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(self.digital_tabs(cx))
            .children(self.announced_row(cx))
            .child(self.digital_meters(cx))
            .child(self.digital_text_box(cx))
            .children(self.again_box(cx))
            .child(self.digital_text_buttons(cx))
    }
}

/// The words of a text, each of which can be pressed. A link is one word.
fn pressed(text: &str) -> Vec<Range<usize>> {
    let mut all = links(text);
    let is_part = |c: char| c.is_alphanumeric() || matches!(c, '/' | '-' | '\'');
    let mut from = None;
    for (at, letter) in text.char_indices().chain([(text.len(), ' ')]) {
        match (from, is_part(letter)) {
            (None, true) => from = Some(at),
            (Some(start), false) => {
                if !all.iter().any(|l| l.contains(&start)) {
                    all.push(start..at);
                }
                from = None;
            }
            _ => {}
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_links_without_the_end_of_the_sentence() {
        let text = "more at https://example.com/q1abc, or www.example.org. http:// is none";
        let found: Vec<_> = links(text).into_iter().map(|l| &text[l]).collect();
        assert_eq!(found, ["https://example.com/q1abc", "www.example.org"]);
        assert_eq!(address("www.example.org"), "https://www.example.org");
        assert_eq!(address("HTTP://example.org"), "HTTP://example.org");
    }

    #[test]
    fn every_word_can_be_pressed() {
        let text = "ä =Q1ABC/P= www.example.org";
        let found: Vec<_> = pressed(text).into_iter().map(|w| &text[w]).collect();
        assert_eq!(found, ["www.example.org", "ä", "Q1ABC/P"]);
    }
}
