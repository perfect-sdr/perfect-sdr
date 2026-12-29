// SPDX-License-Identifier: MPL-2.0

//! Where one types in a text, and which part of it is chosen.
//!
//! The texts themselves are in [`Station::texts`]. Every field shows its text with [`Station::typed_text`], which also
//! follows the mouse, and gives its keys to [`Station::caret_key`] and what is typed or pasted to [`Station::put`].
//! A text that was changed by something else has its caret at the end.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use gpui::{
    AnyElement, Bounds, ClipboardItem, ContentMask, Context, Div, HighlightStyle, HitboxBehavior,
    Keystroke, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, SharedString,
    Styled, StyledText, TextAlign, TextLayout, Window, canvas, div, fill, point, px, rgb, size,
};

use crate::station::{Screen, Station};
use crate::theme::*;
use crate::windows::Module;
use crate::words::prelude::*;

/// How far beside its letters a field can be clicked.
const BESIDE: f32 = 15.0;
/// How wide the caret is.
const WIDE: f32 = 1.5;

/// The chosen part of a text in bytes. The caret is at `to`, which may be before `from`.
#[derive(Clone, Debug, Default, PartialEq)]
struct Mark {
    /// The text this belongs to.
    seen: String,
    from: usize,
    to: usize,
}

/// What a key did.
#[derive(Debug, PartialEq)]
enum Press {
    /// It is for somebody else.
    Other,
    Done,
    /// This is for the clipboard. It is still in the text.
    Copy(String),
    Cut(String),
}

/// Callsigns, words and numbers with their point.
fn is_word(text: &str, at: usize) -> bool {
    let Some(c) = text[at..].chars().next() else {
        return false;
    };
    let digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
    let inside = matches!(c, '.' | ',')
        && digit(text[..at].chars().next_back())
        && digit(text[at + 1..].chars().next());
    c.is_alphanumeric() || c == '_' || inside
}

fn before(text: &str, at: usize) -> usize {
    text[..at].char_indices().next_back().map_or(0, |c| c.0)
}

fn after(text: &str, at: usize) -> usize {
    at + text[at..].chars().next().map_or(0, char::len_utf8)
}

/// Where the word before this place begins.
fn word_before(text: &str, mut at: usize) -> usize {
    while at > 0 && !is_word(text, before(text, at)) {
        at = before(text, at);
    }
    while at > 0 && is_word(text, before(text, at)) {
        at = before(text, at);
    }
    at
}

/// Where the word after this place ends.
fn word_after(text: &str, mut at: usize) -> usize {
    while at < text.len() && !is_word(text, at) {
        at = after(text, at);
    }
    while at < text.len() && is_word(text, at) {
        at = after(text, at);
    }
    at
}

/// The word at this place, or the signs between two words.
fn word_at(text: &str, at: usize) -> Range<usize> {
    // Behind the last letter of a word that word is meant.
    let at = match at > 0 && !is_word(text, at) {
        true => before(text, at),
        false => at,
    };
    let word = is_word(text, at);
    let (mut start, mut end) = (at, at);
    while start > 0 && is_word(text, before(text, start)) == word {
        start = before(text, start);
    }
    while end < text.len() && is_word(text, end) == word {
        end = after(text, end);
    }
    start..end
}

impl Mark {
    fn end_of(text: &str) -> Self {
        Self {
            seen: text.into(),
            from: text.len(),
            to: text.len(),
        }
    }

    fn range(&self) -> Range<usize> {
        self.from.min(self.to)..self.from.max(self.to)
    }

    fn go(&mut self, to: usize, choose: bool) {
        self.to = to;
        if !choose {
            self.from = to;
        }
    }

    /// Puts something in the place of what is chosen.
    fn put(&mut self, text: &mut String, new: &str) {
        let range = self.range();
        text.replace_range(range.clone(), new);
        self.go(range.start + new.len(), false);
        self.seen.clone_from(text);
    }

    fn press(&mut self, text: &mut String, key: &Keystroke, mac: bool) -> Press {
        let keys = &key.modifiers;
        let (command, other) = match mac {
            true => (keys.platform, keys.control),
            false => (keys.control, keys.platform),
        };
        if other || keys.alt && !mac {
            return Press::Other;
        }
        let by_word = if mac { keys.alt } else { command };
        let (at, range) = (self.to, self.range());
        let line_start = text[..at].rfind('\n').map_or(0, |p| p + 1);
        let line_end = text[at..].find('\n').map_or(text.len(), |p| at + p);
        let plain = command && !keys.shift && !keys.alt;
        match key.key.as_str() {
            "a" if plain => (self.from, self.to) = (0, text.len()),
            "c" if plain => return Press::Copy(text[range].into()),
            "x" if plain => return Press::Cut(text[range].into()),
            name @ ("left" | "right" | "home" | "end") => {
                let back = matches!(name, "left" | "home");
                let to = match (name, back) {
                    ("left", _) if !keys.modified() && !range.is_empty() => range.start,
                    ("right", _) if !keys.modified() && !range.is_empty() => range.end,
                    ("left", _) if by_word => word_before(text, at),
                    ("right", _) if by_word => word_after(text, at),
                    ("left", _) if !command => before(text, at),
                    ("right", _) if !command => after(text, at),
                    ("home", _) if command => 0,
                    ("end", _) if command => text.len(),
                    (_, true) => line_start,
                    (_, false) => line_end,
                };
                self.go(to, keys.shift);
            }
            name @ ("backspace" | "delete") => {
                if range.is_empty() {
                    self.from = match name {
                        "backspace" if by_word => word_before(text, at),
                        "backspace" if command => line_start,
                        "backspace" => before(text, at),
                        _ if by_word => word_after(text, at),
                        _ if command => line_end,
                        _ => after(text, at),
                    };
                }
                self.put(text, "");
            }
            _ => return Press::Other,
        }
        Press::Done
    }

    /// The mouse was pressed here, that many times.
    fn point(&mut self, text: &str, at: usize, count: usize, choose: bool) {
        match count {
            0 | 1 => self.go(at, choose),
            2 => {
                let word = word_at(text, at);
                (self.from, self.to) = (word.start, word.end);
            }
            _ => (self.from, self.to) = (0, text.len()),
        }
    }
}

/// The carets of all fields.
#[derive(Default)]
pub struct Carets {
    marks: HashMap<&'static str, Mark>,
    /// The field whose caret was just put somewhere. It stays there when the field is chosen.
    placed: Option<&'static str>,
    /// The field in which the mouse is held.
    drags: Option<&'static str>,
    /// How far the text one types in is moved to the left.
    shift: Rc<Cell<(&'static str, Pixels)>>,
    /// Where the letters of fields with several lines are, and at which of them the text begins.
    lines: RefCell<HashMap<&'static str, (TextLayout, usize)>>,
}

impl Carets {
    fn mark(&self, field: &str, text: &str) -> Mark {
        let mark = self.marks.get(field).filter(|m| m.seen == text);
        mark.cloned().unwrap_or_else(|| Mark::end_of(text))
    }

    /// The mouse was pressed somewhere.
    pub fn touched(&mut self) {
        (self.placed, self.drags) = (None, None);
    }

    /// The caret of this field is at the end again.
    pub fn forget(&mut self, field: &str) {
        self.marks.remove(field);
    }

    pub fn is_placed(&self, field: &str) -> bool {
        self.placed == Some(field)
    }

    pub fn place(&mut self, field: &'static str) {
        self.placed = Some(field);
    }
}

/// Where a byte of the text is in what is shown. Of a secret only dots are.
fn shown_place(text: &str, at: usize, secret: bool) -> usize {
    match secret {
        true => text[..at].chars().count() * DOT.len(),
        false => at,
    }
}

fn text_place(text: &str, at: usize, secret: bool) -> usize {
    let mut at = match secret {
        true => (text.char_indices().nth(at / DOT.len())).map_or(text.len(), |c| c.0),
        false => at.min(text.len()),
    };
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

const DOT: &str = "\u{2022}";

/// How far a line has to be moved to the left, so that the caret is in sight.
fn moved(shift: Pixels, caret: Pixels, line: Pixels, room: Pixels) -> Pixels {
    let room = (room - px(2.0)).max(px(0.0));
    let shift = shift.min(line - room).max(px(0.0));
    shift.min(caret).max(caret - room)
}

/// The caret in a line of this height.
fn draw_caret(top: gpui::Point<Pixels>, height: Pixels, window: &mut Window) {
    let letters = window.text_style().font_size.to_pixels(window.rem_size());
    let tall = (letters * 1.2).min(height);
    let corner = point(top.x, top.y + (height - tall) / 2.0);
    let caret = Bounds::new(corner, size(px(WIDE), tall));
    window.paint_quad(fill(caret, rgb(hue().text_strong)));
}

impl Station {
    fn text_of(&self, field: &str) -> &str {
        match field == crate::search::LINE {
            true => self.search.typed(),
            false => self.text(field),
        }
    }

    /// The chosen part of what is in this field. Without one it is empty and where the caret is.
    pub fn chosen_text(&self, field: &str) -> Range<usize> {
        self.carets.mark(field, self.text_of(field)).range()
    }

    fn with_text<T>(
        &mut self,
        field: &'static str,
        change: impl FnOnce(&mut Mark, &mut String) -> T,
    ) -> T {
        let mut mark = self.carets.mark(field, self.text_of(field));
        let text = match field == crate::search::LINE {
            true => self.search.text_mut(),
            false => self.texts.entry(field).or_default(),
        };
        let result = change(&mut mark, text);
        self.carets.marks.insert(field, mark);
        result
    }

    /// Puts something where the caret is, instead of what is chosen.
    pub fn put(&mut self, field: &'static str, new: &str) {
        self.with_text(field, |mark, text| mark.put(text, new));
    }

    /// Writes the text in another way, such as in capitals. The caret stays behind the same letter.
    pub fn rewrite(&mut self, field: &'static str, change: impl FnOnce(&str) -> String) {
        self.with_text(field, |mark, text| {
            let count = |at: usize| text[..at].chars().count();
            let (from, to) = (count(mark.from), count(mark.to));
            *text = change(text);
            let place = |n: usize| text.char_indices().nth(n).map_or(text.len(), |c| c.0);
            (mark.from, mark.to) = (place(from), place(to));
            mark.seen.clone_from(text);
        });
    }

    /// The keys that move the caret, choose, delete and copy. Returns whether it was one.
    pub fn caret_key(
        &mut self,
        field: &'static str,
        key: &Keystroke,
        cx: &mut Context<Self>,
    ) -> bool {
        self.carets.placed = None;
        let mac = cx.platform_info().is_mac();
        let (copied, cut) = match self.with_text(field, |mark, text| mark.press(text, key, mac)) {
            Press::Other => return self.line_key(field, key),
            Press::Done => return true,
            Press::Copy(text) => (text, false),
            Press::Cut(text) => (text, true),
        };
        // A password that nobody can see is not given away either.
        if copied.is_empty() || self.hides(field) {
            return true;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(copied));
        if cut {
            self.put(field, "");
        }
        true
    }

    /// Goes one line up or down, in fields that have several.
    fn line_key(&mut self, field: &'static str, key: &Keystroke) -> bool {
        let down = key.key == "down";
        let keys = &key.modifiers;
        if !down && key.key != "up" || keys.control || keys.alt || keys.platform {
            return false;
        }
        let Some((layout, start)) = self.carets.lines.borrow().get(field).cloned() else {
            return false;
        };
        let mark = self.carets.mark(field, self.text_of(field));
        let Some(mut place) = layout.position_for_index(start + mark.to) else {
            return false;
        };
        let step = layout.line_height();
        place.y += step / 2.0 + if down { step } else { -step };
        let (Ok(at) | Err(at)) = layout.index_for_position(place);
        self.with_text(field, |mark, text| {
            let at = text_place(text, at.saturating_sub(start), false);
            mark.go(at, keys.shift);
        });
        true
    }

    /// The mouse was pressed at this letter, or is held there.
    fn point_at(&mut self, field: &'static str, at: usize, count: usize, choose: bool) {
        let secret = self.hides(field);
        self.with_text(field, |mark, text| {
            // There are no words in dots.
            let count = if secret && count == 2 { 3 } else { count };
            mark.point(text, text_place(text, at, secret), count, choose);
        });
    }

    fn mouse_down(&mut self, field: &'static str, at: usize, event: &MouseDownEvent) {
        let here = self.is_typed_into(field);
        self.point_at(field, at, event.click_count, event.modifiers.shift && here);
        self.carets.place(field);
        // A word stays chosen when the hand shakes.
        self.carets.drags = (event.click_count < 2).then_some(field);
        if !here {
            self.editing = Some(field);
        }
    }

    fn is_typed_into(&self, field: &str) -> bool {
        field == crate::search::LINE || self.editing == Some(field)
    }

    fn is_caret_seen(&self) -> bool {
        (self.ticks / 22).is_multiple_of(2)
    }

    /// The text of a field in one line, with the caret and what is chosen. It is as large as there is room.
    pub fn typed_text(&self, field: &'static str, cx: &Context<Self>) -> AnyElement {
        self.typed_line(field, false, cx)
    }

    /// The same at the right.
    pub fn typed_right(&self, field: &'static str, cx: &Context<Self>) -> AnyElement {
        self.typed_line(field, true, cx)
    }

    fn typed_line(&self, field: &'static str, at_right: bool, cx: &Context<Self>) -> AnyElement {
        let (text, secret) = (self.text_of(field), self.hides(field));
        let editing = self.is_typed_into(field);
        let mark = self.carets.mark(field, text);
        let place = |at| shown_place(text, at, secret);
        let chosen = place(mark.range().start)..place(mark.range().end);
        let chosen = if editing { chosen } else { 0..0 };
        let caret = editing.then(|| place(mark.to));
        let blinks = self.is_caret_seen();
        let shown: SharedString = match secret {
            true => DOT.repeat(text.chars().count()).into(),
            // Some signs would end the line. Those that take their place are as long.
            false => text.replace(|c: char| c.is_ascii_control(), " ").into(),
        };
        let shift = self.carets.shift.clone();
        let station = cx.entity();
        canvas(
            move |bounds: Bounds<Pixels>, window: &mut Window, _| {
                let style = window.text_style();
                let letters = style.font_size.to_pixels(window.rem_size());
                let runs = [
                    (chosen.start, false),
                    (chosen.len(), true),
                    (shown.len() - chosen.end, false),
                ];
                let runs = runs.into_iter().filter(|r| r.0 > 0).map(|(len, chosen)| {
                    let mut run = style.to_run(len);
                    if chosen {
                        run.color = rgb(hue().selected_text).into();
                    }
                    run
                });
                let runs: Vec<_> = runs.collect();
                let line = window.text_system().shape_line(shown, letters, &runs, None);
                let x = |at: usize| line.x_for_index(at);
                let mut left = px(0.0);
                if let Some(caret) = caret {
                    let before = shift.get();
                    let before = if before.0 == field { before.1 } else { px(0.0) };
                    left = moved(before, x(caret), line.width(), bounds.size.width);
                    shift.set((field, left));
                }
                let free = (bounds.size.width - line.width() - px(2.0)).max(px(0.0));
                let start = bounds.left() - left + if at_right { free } else { px(0.0) };
                let chosen = (!chosen.is_empty()).then(|| (x(chosen.start), x(chosen.end)));
                let caret = caret.filter(|_| blinks).map(x);
                let mut around = bounds;
                around.origin.x -= px(BESIDE);
                around.size.width += px(2.0 * BESIDE);
                let hitbox = window.insert_hitbox(around, HitboxBehavior::Normal);
                (line, start, chosen, caret, hitbox)
            },
            move |bounds, (line, start, chosen, caret, hitbox), window, cx| {
                let height = window.line_height();
                let top = bounds.top() + (bounds.size.height - height) / 2.0;
                // As high as the letters, even if there is less room.
                let mut mask = bounds;
                mask.origin.y = mask.origin.y.min(top);
                mask.size.height = mask.size.height.max(height);
                window.with_content_mask(Some(ContentMask { bounds: mask }), |window| {
                    if let Some((from, to)) = chosen {
                        let part = Bounds::new(point(start + from, top), size(to - from, height));
                        window.paint_quad(fill(part, rgb(hue().selected)));
                    }
                    let _ =
                        line.paint(point(start, top), height, TextAlign::Left, None, window, cx);
                    if let Some(x) = caret {
                        draw_caret(point(start + x, top), height, window);
                    }
                });
                let letter = move |at: gpui::Point<Pixels>| line.closest_index_for_x(at.x - start);
                follow_mouse(station, field, editing, hitbox, letter, window);
            },
        )
        .flex_1()
        .min_w_0()
        .h_full()
        .into_any_element()
    }

    /// How the chosen part looks in a text with several lines, where the field begins at this letter.
    pub fn chosen_look(
        &self,
        field: &'static str,
        start: usize,
    ) -> Option<(Range<usize>, HighlightStyle)> {
        let chosen = self.chosen_text(field);
        let look = HighlightStyle {
            color: Some(rgb(hue().selected_text).into()),
            background_color: Some(rgb(hue().selected).into()),
            ..Default::default()
        };
        let shows = self.is_typed_into(field) && !chosen.is_empty();
        shows.then_some((chosen.start + start..chosen.end + start, look))
    }

    /// A text with several lines and its caret. What was typed begins at the letter `start`.
    pub fn typed_lines(
        &self,
        field: &'static str,
        start: usize,
        text: StyledText,
        cx: &Context<Self>,
    ) -> Div {
        let layout = text.layout().clone();
        let there = (layout.clone(), start);
        self.carets.lines.borrow_mut().insert(field, there);
        let editing = self.is_typed_into(field);
        let caret = start + self.carets.mark(field, self.text_of(field)).to;
        let caret = (editing && self.is_caret_seen()).then_some(caret);
        let station = cx.entity();
        let over = canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                if let Some(at) = caret.and_then(|c| layout.position_for_index(c)) {
                    draw_caret(at, layout.line_height(), window);
                }
                let letter = move |at| {
                    let (Ok(at) | Err(at)) = layout.index_for_position(at);
                    at.saturating_sub(start)
                };
                follow_mouse(station, field, editing, hitbox, letter, window);
            },
        );
        div()
            .relative()
            .w_full()
            .child(text)
            .child(over.absolute().top_0().left_0().size_full())
    }

    /// Whether a frequency can be typed on this screen, because it is shown.
    pub fn shows_dial(&self) -> bool {
        self.is_out(Module::Controls)
            || (self.screen == Screen::Receive && self.is_on("Controls"))
            || self.shows_qo100()
    }

    /// Copies the frequency of the selected receiver in MHz.
    pub fn copy_frequency(&mut self) {
        let hz = self.receiver().map(|r| r.frequency + self.shown_offset(r));
        self.copy = hz.map(crate::tablet::quick_log::short);
    }

    /// Goes to a frequency that was copied.
    pub fn paste_frequency(&mut self, text: &str) {
        self.entry.clear();
        match pasted_hz(text) {
            Some(hz) => self.tune(self.at_radio(hz)),
            None => self.say("What was copied is no frequency"),
        }
    }

    /// Copies the frequency, small beside its name.
    pub fn copy_dial(&self, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        div()
            .id("copy frequency")
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(px(tap(26.0)))
            .h(px(tap(24.0)))
            .rounded(px(theme().radius))
            .cursor_pointer()
            .hover(|d| d.bg(rgb(hue().button_hover)))
            .child(icon("copy", 15.0, hue().text_dim))
            .named("Copy the frequency")
            .on_click(Self::act(cx, Self::copy_frequency))
    }
}

/// A frequency from anywhere: "145.5", "145,500 MHz", "7074 kHz", "145.500.000" or "14074000".
fn pasted_hz(text: &str) -> Option<f64> {
    let text = text.trim().to_lowercase();
    let units = [("mhz", 1e6), ("khz", 1e3), ("ghz", 1e9), ("hz", 1.0)];
    let unit = units.into_iter().find(|u| text.ends_with(u.0));
    let digits = unit.map_or(&text[..], |u| &text[..text.len() - u.0.len()]);
    let digits: String = digits.split_whitespace().collect();
    let mut groups = digits.split(['.', ',']);
    let first = groups.next()?;
    let rest: Vec<&str> = groups.collect();
    let (value, factor) = match rest.len() {
        // Points between thousands: these are Hz.
        2.. if rest.iter().all(|g| g.len() == 3) => (format!("{first}{}", rest.concat()), 1.0),
        2.. => return None,
        _ => {
            let value = digits.replace(',', ".");
            let number: f64 = value.parse().ok()?;
            let factor = match unit {
                Some((_, factor)) => factor,
                // Nobody has receivers for so many MHz, so these are kHz or Hz.
                None if rest.is_empty() && number >= 1e6 => 1.0,
                None if rest.is_empty() && perfect_sdr_logbook::band_of(number * 1e3).is_some() => {
                    1e3
                }
                None => 1e6,
            };
            (value, factor)
        }
    };
    let hz = value.parse::<f64>().ok()? * factor;
    (1e3..=1e12).contains(&hz).then(|| hz.round())
}

/// Puts the caret where the mouse is pressed, and chooses while it is held.
fn follow_mouse(
    station: gpui::Entity<Station>,
    field: &'static str,
    editing: bool,
    hitbox: gpui::Hitbox,
    letter: impl Fn(gpui::Point<Pixels>) -> usize + 'static,
    window: &mut Window,
) {
    let letter = Rc::new(letter);
    let at = letter.clone();
    let this = station.clone();
    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
        let here = phase.bubble() && event.button == MouseButton::Left;
        if here && hitbox.is_hovered(window) {
            let at = at(event.position);
            this.update(cx, |s, cx| {
                s.mouse_down(field, at, event);
                cx.notify();
            });
        }
    });
    if !editing {
        return;
    }
    let this = station.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
        let held = event.pressed_button == Some(MouseButton::Left);
        if !phase.bubble() || !held || this.read(cx).carets.drags != Some(field) {
            return;
        }
        let at = letter(event.position);
        this.update(cx, |s, cx| {
            s.point_at(field, at, 1, true);
            cx.notify();
        });
    });
    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
        if phase.bubble() {
            station.update(cx, |s, _| s.carets.drags = None);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text after these keys. `|` is the caret, and `[` and `]` stand around what is chosen.
    fn after_keys(text: &str, keys: &'static str, mac: bool) -> String {
        let mut text = text.to_string();
        let mut mark = Mark::end_of(&text);
        for key in keys.split(' ') {
            let key = Keystroke::parse(key).unwrap();
            match mark.press(&mut text, &key, mac) {
                Press::Other => mark.put(&mut text, &key.key),
                Press::Cut(_) => mark.put(&mut text, ""),
                Press::Copy(_) | Press::Done => {}
            }
        }
        let range = mark.range();
        match range.is_empty() {
            true => text.insert(range.start, '|'),
            false => {
                text.insert(range.end, ']');
                text.insert(range.start, '[');
            }
        }
        text
    }

    #[test]
    fn keys_move_choose_and_delete() {
        let linux = |text, keys| after_keys(text, keys, false);
        assert_eq!(linux("145.500", "ctrl-a"), "[145.500]");
        assert_eq!(linux("145.500", "ctrl-a backspace"), "|");
        assert_eq!(linux("145.500", "ctrl-a 7"), "7|");
        assert_eq!(linux("145.500", "ctrl-a ctrl-x"), "|");
        assert_eq!(linux("145.500", "ctrl-a left"), "|145.500");
        assert_eq!(linux("145.500", "ctrl-a right"), "145.500|");
        assert_eq!(linux("145.500", "left left backspace"), "145.|00");
        assert_eq!(linux("145.500", "home delete 2"), "2|45.500");
        assert_eq!(
            linux("145.500", "shift-left shift-left shift-left"),
            "145.[500]"
        );
        assert_eq!(linux("145.500", "shift-home shift-right delete end"), "1|");
        assert_eq!(linux("cq de Q0ABC", "ctrl-left"), "cq de |Q0ABC");
        assert_eq!(linux("cq de Q0ABC", "ctrl-backspace"), "cq de |");
        assert_eq!(linux("cq de Q0ABC", "home ctrl-delete"), "| de Q0ABC");
        assert_eq!(linux("cq de", "ctrl-shift-left"), "cq [de]");
        // Letters of several bytes stay whole.
        assert_eq!(linux("Günöş", "left left backspace"), "Gü|öş");
        // Only to the end of the line.
        assert_eq!(linux("one\ntwo", "home x"), "one\nx|two");
        // At the ends there is nothing to do.
        assert_eq!(linux("", "backspace delete left right ctrl-a"), "|");
    }

    #[test]
    fn a_mac_has_its_own_keys() {
        let mac = |text, keys| after_keys(text, keys, true);
        assert_eq!(mac("cq de", "cmd-a"), "[cq de]");
        assert_eq!(mac("cq de", "alt-left"), "cq |de");
        assert_eq!(mac("cq de", "cmd-left"), "|cq de");
        assert_eq!(mac("cq de", "cmd-shift-left"), "[cq de]");
        assert_eq!(mac("cq de", "alt-backspace"), "cq |");
        assert_eq!(mac("cq de", "cmd-backspace"), "|");
    }

    #[test]
    fn two_clicks_choose_a_word_and_three_everything() {
        let clicked = |text: &str, at, count| {
            let mut mark = Mark::end_of(text);
            mark.point(text, at, count, false);
            text[mark.range()].to_string()
        };
        assert_eq!(clicked("cq Q0ABC/P test", 4, 2), "Q0ABC");
        // Behind its last letter, too.
        assert_eq!(clicked("cq Q0ABC/P test", 8, 2), "Q0ABC");
        assert_eq!(clicked("145.500 FM", 3, 2), "145.500");
        assert_eq!(clicked("145.500 FM", 10, 2), "FM");
        assert_eq!(clicked("145.500 FM", 2, 3), "145.500 FM");
        assert_eq!(clicked("145.500 FM", 2, 1), "");
        assert_eq!(clicked("", 0, 2), "");
    }

    #[test]
    fn the_caret_stays_in_sight() {
        let moved = |shift: f32, caret: f32, line: f32| {
            f32::from(moved(px(shift), px(caret), px(line), px(102.0)))
        };
        // A short text does not move.
        assert_eq!(moved(0.0, 50.0, 50.0), 0.0);
        assert_eq!(moved(80.0, 50.0, 50.0), 0.0);
        // The end, the beginning, and in between only when needed.
        assert_eq!(moved(0.0, 300.0, 300.0), 200.0);
        assert_eq!(moved(200.0, 0.0, 300.0), 0.0);
        assert_eq!(moved(150.0, 200.0, 300.0), 150.0);
    }

    #[test]
    fn secrets_are_dots() {
        assert_eq!(shown_place("aöb", 3, true), 6);
        assert_eq!(text_place("aöb", 6, true), 3);
        assert_eq!(text_place("aöb", 9, true), 4);
        assert_eq!(text_place("aöb", 2, false), 1);
    }

    #[test]
    fn frequencies_are_pasted_as_others_write_them() {
        for (text, hz) in [
            ("145.500", 145.5e6),
            (" 145,5 MHz\n", 145.5e6),
            ("7074", 7.074e6),
            ("7074 kHz", 7.074e6),
            ("14074000", 14.074e6),
            ("145.500.000", 145.5e6),
            ("145 500 000 Hz", 145.5e6),
            ("10.489750 GHz", 10_489.75e6),
            ("433", 433e6),
        ] {
            assert_eq!(pasted_hz(text), Some(hz), "{text}");
        }
        for text in ["", "Hello", "1.2.3", "0", "-5", "inf"] {
            assert_eq!(pasted_hz(text), None, "{text}");
        }
    }
}
