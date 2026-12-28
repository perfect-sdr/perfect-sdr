// SPDX-License-Identifier: MPL-2.0

//! The window in which macros and their sets are changed.

use gpui::{
    Context, Div, HighlightStyle, Hsla, Keystroke, MouseButton, MouseDownEvent, SharedString,
    Stateful, StyledText, div, px, rgb,
};

use super::fields::{FIELDS, Kind};
use super::set::{MOST, Macro, Set};
use super::*;
use crate::records::{Ask, FileWish};

/// The parts of the fields: their kinds, and what the transceiver can do.
const PARTS: usize = Kind::ALL.len() + 1;
const RADIO: &str = "Transceiver";

/// Whole pieces to begin with.
const EXAMPLES: [(&str, &str); 6] = [
    ("Call CQ", "CQ CQ CQ de {mycall} {mycall} {mycall} pse k"),
    (
        "Call CQ until somebody answers",
        "CQ CQ de {mycall} {mycall} pse k {repeat:10}",
    ),
    ("Report", "{call} de {mycall} = ur rst {rst} {rst} ="),
    (
        "Contest exchange and save",
        "{call} {rst} {number} {number} {log}{next}",
    ),
    (
        "Say goodbye and save",
        "73 {name} = {call} de {mycall} sk{log}",
    ),
    (
        "My station",
        "Radio: {myradio}\nAntenna: {myantenna}\nPower: {mypower}\n",
    ),
];

/// Commands for the transceiver to fill out.
const ORDERS: [(&str, &str); 7] = [
    ("Press a button", "press Tuner"),
    ("Set a control", "set AF gain = 30"),
    ("Mode", "mode USB-D"),
    ("Filter width", "filter 500"),
    ("Center the signal", "center-on 1500"),
    ("Back from the center", "center-off"),
    ("Command from the manual", "command "),
];

/// How a macro is sent, as switches.
type Choice = (&'static str, fn(&mut Macro) -> &mut bool);
const CHOICES: [Choice; 5] = [
    ("Only into the field", |m| &mut m.waits),
    ("Signal goes on afterwards", |m| &mut m.stays),
    ("Begin on a new line", |m| &mut m.new_line),
    ("Empty the field first", |m| &mut m.clears),
    ("Without a button", |m| &mut m.is_off),
];

fn part(head: impl gpui::IntoElement + 'static) -> Div {
    column().flex_none().gap(px(8.0)).child(head)
}

fn line() -> Div {
    div().flex().flex_none().flex_wrap().gap(px(6.0))
}

/// The nearest place at or before this one that does not cut a letter.
fn whole(text: &str, place: usize) -> usize {
    let mut place = place.min(text.len());
    while !text.is_char_boundary(place) {
        place -= 1;
    }
    place
}

/// Whether the caret stands in a block of commands.
fn is_in_block(text: &str, caret: usize) -> bool {
    let before = &text[..caret];
    let open = before.rfind("{{");
    open.is_some_and(|o| before.rfind("}}").is_none_or(|c| c < o))
}

impl Station {
    /// The window with everything about macros.
    pub fn macro_window(&self, cx: &mut Context<Self>) -> Div {
        let content = match self.macros.draft.is_some() {
            true => self.macro_editor(cx),
            false => vec![self.sets_part(cx), self.macros_part(cx), self.view_part(cx)],
        };
        column()
            .px(px(14.0))
            .py(px(12.0))
            .gap(px(16.0))
            .children(content)
    }

    fn sets_part(&self, cx: &mut Context<Self>) -> Div {
        let sets = &self.macros.sets;
        let chosen = sets.all.iter().enumerate().map(|(i, set)| {
            let id = SharedString::from(format!("set {i}"));
            button(id, raw(&set.name), i == sets.in_use)
                .on_click(Self::act(cx, move |s| s.use_macro_set(i)))
        });
        let chosen: Vec<_> = chosen.collect();
        let is_new = self.text(SET_NAME).trim() != sets.used().name;
        let name = row()
            .flex_none()
            .gap(px(6.0))
            .child(div().flex_1().child(self.field(SET_NAME, "Name", cx)))
            .when(is_new, |d| {
                d.child(
                    button("rename set", "Rename", false).on_click(Self::act(cx, |s| {
                        let result = s.rename_macro_set(&s.text(SET_NAME).to_string());
                        s.or_say(result);
                    })),
                )
            });
        let takes = self.macros.takes;
        let some = [
            button("new set", "New set", false).on_click(Self::act(cx, |s| {
                let result = s.add_macro_set("My macros", false);
                s.or_say(result);
            })),
            button("copy set", "Copy set", false).on_click(Self::act(cx, |s| {
                let name = s.macro_set_name();
                let result = s.add_macro_set(&name, true);
                s.or_say(result);
            })),
            button("delete set", "Delete set", false)
                .on_click(Self::act(cx, |s| s.ask(Ask::DeleteMacroSet))),
            button("take over", "Take over from another set", takes)
                .on_click(Self::act(cx, |s| s.macros.takes = !s.macros.takes)),
            button("save set", "Save to a file", false)
                .on_click(Self::act(cx, |s| s.file_wish = Some(FileWish::SaveMacros))),
            button("load set", "Load a file", false)
                .on_click(Self::act(cx, |s| s.file_wish = Some(FileWish::LoadMacros))),
            button("reset macros", "As at the start", false)
                .on_click(Self::act(cx, |s| s.ask(Ask::ResetMacros))),
        ];
        let others = sets
            .all
            .iter()
            .enumerate()
            .filter(|(i, _)| takes && *i != sets.in_use);
        let others = others.map(|(i, set)| {
            let mut take = |name: &'static str, replaces: bool| {
                let id = SharedString::from(format!("{name} {i}"));
                let named = format!("{name}: {}", raw(&set.name));
                button(id, name, false)
                    .named(named)
                    .on_click(Self::act(cx, move |s| {
                        let result = s.take_macros(i, replaces);
                        s.tell(result);
                    }))
            };
            row()
                .flex_none()
                .gap(px(8.0))
                .child(div().flex_1().min_w_0().truncate().child(raw(&set.name)))
                .child(dim(format!("{} macros", set.macros.len())).flex_none())
                .child(take("Add", false))
                .child(take("Replace", true))
        });
        let others: Vec<_> = others.collect();
        let is_alone = takes && others.is_empty();
        part(self.title("Set", SET, cx))
            .child(line().children(chosen))
            .child(name)
            .child(line().children(some))
            .children(others)
            .when(is_alone, |d| d.child(dim("There is no other set")))
    }

    fn view_part(&self, cx: &mut Context<Self>) -> Div {
        let chosen = self.option(VIEW);
        let some = VIEWS.iter().map(|view| {
            let id = SharedString::from(format!("view {view}"));
            button(id, *view, *view == chosen)
                .on_click(Self::act(cx, move |s| s.set_option(VIEW, view)))
        });
        let some: Vec<_> = some.collect();
        part(self.title("Buttons below the waterfall", VIEW, cx)).child(line().children(some))
    }

    fn macros_part(&self, cx: &mut Context<Self>) -> Div {
        let set = self.macros.sets.used();
        let keys = self.macros_shown();
        let mut rows = Vec::new();
        for (place, one) in set.macros.iter().enumerate() {
            let key = keys.iter().find(|k| k.1 == place);
            rows.push(self.macro_line(place, one, key.map(|k| key_words(k.0)), cx));
        }
        let is_empty = rows.is_empty();
        let new = button("new macro", "New macro", false).on_click(Self::act(cx, Self::new_macro));
        let back = self.macros.gone.as_ref().map(|(_, one)| {
            button("bring back macro", "Bring back", false)
                .named(format!("Bring back {}", raw(&one.title)))
                .on_click(Self::act(cx, Self::bring_macro_back))
        });
        part(self.title("Macros in this set", PAGE, cx))
            .child(line().child(new).children(back))
            .when(is_empty, |d| d.child(dim("Nothing yet")))
            .child(column().gap(px(4.0)).children(rows))
    }

    /// A macro in the list, with what can be done with it once it is chosen.
    fn macro_line(
        &self,
        place: usize,
        one: &Macro,
        key: Option<String>,
        cx: &mut Context<Self>,
    ) -> Div {
        let is_chosen = place == self.macros.selected;
        let id = |what: &str| SharedString::from(format!("{what} {place}"));
        let (signs, _) = one.signs();
        let modes = match one.modes.is_empty() {
            true => String::new(),
            false => one.modes.join(", "),
        };
        let about = [one.group.clone(), modes, signs];
        let about: Vec<String> = about.into_iter().filter(|a| !a.is_empty()).collect();
        let text = one.text.replace('\n', " ");
        let color = if one.is_off {
            hue().text_dim
        } else {
            hue().text
        };
        let words = column()
            .id(id("choose macro"))
            .flex_1()
            .min_w_0()
            .cursor_pointer()
            .part(gpui::Role::Button, raw(&one.title))
            .pressed(is_chosen)
            .child(
                row()
                    .gap(px(8.0))
                    .child(bold(raw(&one.title)).truncate().text_color(rgb(color)))
                    .when(!one.button.is_empty(), |d| {
                        d.child(dim(raw(format!("[{}]", one.button))).flex_none())
                    })
                    .child(dim(raw(about.join(" · "))).flex_1().min_w_0().truncate()),
            )
            .child(dim(raw(text)).truncate())
            .on_click(Self::act(cx, move |s| match s.macros.selected == place {
                true => s.change_macro(place),
                false => s.macros.selected = place,
            }));
        let head = row()
            .flex_none()
            .gap(px(8.0))
            .child(
                checkbox(id("macro on"), !one.is_off)
                    .named(format!("Show {}", raw(&one.title)))
                    .on_click(Self::act(cx, move |s| s.switch_macro(place))),
            )
            .when(!phone(), |d| {
                d.child(dim(raw(key.unwrap_or_default())).flex_none().w(px(56.0)))
            })
            .child(words);
        let some = is_chosen.then(|| {
            line().children([
                button(id("change macro"), "Change", false)
                    .on_click(Self::act(cx, move |s| s.change_macro(place))),
                button(id("copy macro"), "Copy", false).on_click(Self::act(cx, move |s| {
                    let result = s.copy_macro(place);
                    s.or_say(result);
                })),
                button(id("macro up"), "Up", false)
                    .on_click(Self::act(cx, move |s| _ = s.move_macro(place, -1))),
                button(id("macro down"), "Down", false)
                    .on_click(Self::act(cx, move |s| _ = s.move_macro(place, 1))),
                button(id("delete macro"), "Delete", false)
                    .on_click(Self::act(cx, move |s| _ = s.delete_macro(place))),
            ])
        });
        column()
            .flex_none()
            .gap(px(6.0))
            .p(px(6.0))
            .rounded(px(theme().radius))
            .when(is_chosen, |d| d.bg(rgb(hue().input)))
            .child(head)
            .children(some)
    }

    // The editor

    fn macro_editor(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let Some(draft) = &self.macros.draft else {
            return Vec::new();
        };
        let named = |label: &'static str,
                     key: &'static str,
                     empty: &'static str,
                     cx: &mut Context<Self>| {
            column()
                .flex_1()
                .min_w(px(130.0))
                .gap(px(3.0))
                .child(dim(label))
                .child(self.field(key, empty, cx))
        };
        let names = div()
            .flex()
            .flex_none()
            .flex_wrap()
            .gap(px(8.0))
            .child(named("Title", TITLE, "Call CQ", cx))
            .child(named("On the button", BUTTON, "CQ", cx))
            .child(named("Group", GROUP_NAME, "Calling", cx));
        let families = families().into_iter().map(|family| {
            let on = draft.one.modes.iter().any(|m| m == family);
            let id = SharedString::from(format!("family {family}"));
            button(id, raw(family), on)
                .on_click(Self::act(cx, move |s| s.toggle_macro_family(family)))
        });
        let families: Vec<_> = families.collect();
        let every =
            button("every mode", "All", draft.one.modes.is_empty()).on_click(Self::act(cx, |s| {
                if let Some(draft) = &mut s.macros.draft {
                    draft.one.modes.clear();
                }
            }));
        let mut copy = draft.one.clone();
        let choices = CHOICES.map(|(name, of)| {
            let on = *of(&mut copy);
            row()
                .flex_none()
                .gap(px(10.0))
                .child(checkbox(name, on).on_click(Self::act(cx, move |s| {
                    if let Some(draft) = &mut s.macros.draft {
                        let value = of(&mut draft.one);
                        *value = !*value;
                    }
                })))
                .child(name)
        });
        let preview = match self.macro_preview() {
            Ok(text) if text.trim().is_empty() => dim("Nothing yet"),
            Ok(text) => div().child(raw(text)),
            Err(why) => div()
                .text_color(rgb(hue().transmit))
                .child(SharedString::from(why)),
        };
        let done = line()
            .child(
                button("save macro", "Save", false).on_click(Self::act(cx, |s| {
                    let result = s.save_macro_draft();
                    s.or_say(result);
                })),
            )
            .child(
                button("leave macro", "Cancel", false)
                    .on_click(Self::act(cx, |s| s.macros.draft = None)),
            );
        let examples = EXAMPLES.map(|(name, text)| {
            button(name, name, false).on_click(Self::act(cx, move |s| s.insert_into_macro(text)))
        });
        vec![
            names,
            part(self.title("Text", WORDS, cx)).child(self.macro_area(cx)),
            part(bold("As it is sent now")).child(preview.whitespace_normal()),
            done,
            self.field_part(cx),
            part(bold("Examples")).child(line().children(examples)),
            part(self.title("How it is sent", "Macro options", cx)).children(choices),
            part(bold("Shown in these modes")).child(line().child(every).children(families)),
        ]
    }

    /// The field with several lines. A click puts the caret there.
    fn macro_area(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let is_editing = self.editing == Some(WORDS);
        let text = self.text(WORDS);
        let caret = whole(text, self.macros.caret);
        let shown = match is_editing {
            true => format!("{}|{}", &text[..caret], &text[caret..]),
            false => text.to_string(),
        };
        // It keeps its place while it blinks, so that the letters behind it do not jump.
        let color = match (self.ticks / 22).is_multiple_of(2) {
            true => hue().text_strong,
            false => hue().input,
        };
        let mark = HighlightStyle {
            color: Some(Hsla::from(rgb(color))),
            ..Default::default()
        };
        let marks = is_editing.then_some((caret..caret + 1, mark));
        let styled = StyledText::new(shown).with_highlights(marks);
        let layout = styled.layout().clone();
        *self.macros.letters.borrow_mut() = Some(layout.clone());
        let blank = text.is_empty() && !is_editing;
        div()
            .id(WORDS)
            .w_full()
            .min_h(px(110.0))
            .p(px(8.0))
            .rounded(px(theme().radius))
            .border_1()
            .border_color(rgb(match is_editing {
                true => hue().text_strong,
                false => hue().input_line,
            }))
            .bg(rgb(hue().input))
            .cursor(gpui::CursorStyle::IBeam)
            .relative()
            .whitespace_normal()
            .text_field(WORDS)
            .named(WORDS)
            .valued(raw(text))
            .children(is_editing.then(|| self.typed_place(WORDS)))
            .child(match blank {
                true => dim("What is sent. Press a field below to insert it").into_any_element(),
                false => styled.into_any_element(),
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, event: &MouseDownEvent, _, cx| {
                    let place = match blank {
                        true => 0,
                        false => match layout.index_for_position(event.position) {
                            Ok(place) | Err(place) => place,
                        },
                    };
                    // The caret itself was one of the letters.
                    let after = is_editing && place > caret;
                    s.macros.caret = place - usize::from(after);
                    s.edit(WORDS);
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_click(cx.listener(|s, _: &gpui::ClickEvent, _, cx| {
                s.edit(WORDS);
                cx.notify();
            }))
    }

    /// What can be inserted, with what stands for it now.
    fn field_part(&self, cx: &mut Context<Self>) -> Div {
        let part_now = self.macros.part.min(PARTS - 1);
        let names = Kind::ALL.map(Kind::label).into_iter().chain([RADIO]);
        let tabs = names.enumerate().map(|(i, name)| {
            button(name, name, i == part_now).on_click(Self::act(cx, move |s| s.macros.part = i))
        });
        let tabs = line().children(tabs.collect::<Vec<_>>());
        let head = part(self.title("Insert", WORDS, cx)).child(tabs);
        if part_now == PARTS - 1 {
            return head.child(self.command_part(cx));
        }
        let mode = self.mode_to_send();
        let some = FIELDS.iter().filter(|f| f.kind == Kind::ALL[part_now]);
        let some = some.map(|field| {
            let value = match field.kind {
                Kind::Does => String::new(),
                _ => self
                    .field_value(field.name, "", mode, 0)
                    .unwrap_or_default(),
            };
            let insert = match field.name {
                "file" => "{file:weather.txt}".to_string(),
                "repeat" => "{repeat:15}".into(),
                name => format!("{{{name}}}"),
            };
            column()
                .id(field.name)
                .w(px(match phone() {
                    true => 150.0,
                    false => 160.0,
                }))
                .p(px(6.0))
                .rounded(px(theme().radius))
                .bg(rgb(hue().button))
                .cursor_pointer()
                .part(gpui::Role::Button, raw(&insert))
                .child(bold(raw(&insert)).truncate())
                .child(dim(field.about).truncate())
                .when(!value.is_empty(), |d| {
                    d.child(div().truncate().child(raw(value.replace('\n', " "))))
                })
                .on_click(Self::act(cx, move |s| s.insert_into_macro(&insert)))
        });
        let some: Vec<_> = some.collect();
        head.child(line().children(some))
    }

    fn command_part(&self, cx: &mut Context<Self>) -> Div {
        let orders = ORDERS.map(|(name, text)| {
            button(name, name, false).on_click(Self::act(cx, move |s| s.insert_order(text)))
        });
        let record = button("record commands", "Record what I change there", false)
            .on_click(Self::act(cx, Self::record_radio));
        let own = self.transceiver_orders().into_iter().map(|text| {
            let id = SharedString::from(format!("order {text}"));
            button(id, raw(&text), false).on_click(Self::act(cx, move |s| s.insert_order(&text)))
        });
        let own: Vec<_> = own.collect();
        column()
            .gap(px(8.0))
            .child(self.label("Commands", "Macro transceiver", cx))
            .child(line().children(orders).child(record))
            .when(!own.is_empty(), |d| {
                d.child(dim("As your transceiver is set now"))
                    .child(line().children(own))
            })
    }

    /// Shows this part of what can be inserted.
    #[cfg(test)]
    pub fn show_macro_part(&mut self, part: usize) {
        self.macros.part = part;
    }

    fn insert_order(&mut self, order: &str) {
        let text = self.text(WORDS);
        match is_in_block(text, whole(text, self.macros.caret)) {
            true => self.insert_into_macro(&format!("{order}\n")),
            false => self.insert_into_macro(&format!("{{{{radio\n{order}\n}}}}\n")),
        }
    }

    /// Puts something where the caret is.
    pub fn insert_into_macro(&mut self, text: &str) {
        if self.macros.draft.is_none() {
            self.new_macro();
        }
        let caret = whole(self.text(WORDS), self.macros.caret);
        self.texts.entry(WORDS).or_default().insert_str(caret, text);
        self.macros.caret = caret + text.len();
        self.edit(WORDS);
    }

    /// What stands before the caret, for a keyboard on the screen.
    pub fn before_macro_caret(&self) -> &str {
        let text = self.text(WORDS);
        &text[..whole(text, self.macros.caret)]
    }

    /// The place one line above or below, as the lines are shown.
    fn caret_beside(&self, caret: usize, is_down: bool) -> Option<usize> {
        let layout = self.macros.letters.borrow().clone()?;
        let text = self.text(WORDS);
        let mut at = layout.position_for_index(caret)?;
        let step = layout.line_height();
        at.y += step / 2.0 + if is_down { step } else { -step };
        let (Ok(place) | Err(place)) = layout.index_for_position(at);
        Some(whole(text, place - usize::from(place > caret)))
    }

    /// A key while the text of a macro is written.
    pub fn macro_key(&mut self, key: &Keystroke, pasted: Option<String>, is_command: bool) {
        let mut caret = whole(self.text(WORDS), self.macros.caret);
        let text = self.text(WORDS).to_string();
        let before = text[..caret].chars().next_back().map_or(0, char::len_utf8);
        let after = text[caret..].chars().next().map_or(0, char::len_utf8);
        let mut typed = pasted.map(|p| p.replace("\r\n", "\n"));
        if !is_command {
            match key.key.as_str() {
                "escape" | "tab" => self.editing = None,
                "left" => caret -= before,
                "right" => caret += after,
                "up" | "down" => {
                    let place = self.caret_beside(caret, key.key == "down");
                    caret = place.unwrap_or(caret);
                }
                "home" => caret = text[..caret].rfind('\n').map_or(0, |p| p + 1),
                "end" => caret += text[caret..].find('\n').unwrap_or(text.len() - caret),
                "enter" => typed = Some("\n".into()),
                "backspace" | "delete" => {
                    let range = match key.key.as_str() {
                        "backspace" => caret - before..caret,
                        _ => caret..caret + after,
                    };
                    caret = range.start;
                    self.texts
                        .entry(WORDS)
                        .or_default()
                        .replace_range(range, "");
                }
                _ => typed = key.key_char.clone(),
            }
        }
        if let Some(typed) = typed {
            let good = |c: &char| *c == '\n' || !c.is_control();
            let typed: String = typed.chars().filter(good).collect();
            self.texts
                .entry(WORDS)
                .or_default()
                .insert_str(caret, &typed);
            caret += typed.len();
        }
        self.macros.caret = caret;
    }

    // What is done with them

    fn begin_draft(&mut self, place: Option<usize>, one: Macro) {
        self.open_macros();
        for (field, text) in [
            (TITLE, &one.title),
            (BUTTON, &one.button),
            (GROUP_NAME, &one.group),
            (WORDS, &one.text),
        ] {
            self.texts.insert(field, text.clone());
        }
        self.macros.caret = one.text.len();
        self.macros.draft = Some(Draft { place, one });
        self.editing = None;
    }

    /// Opens a new one, in the group of the chosen one.
    pub(super) fn new_macro(&mut self) {
        let set = self.macros.sets.used();
        let beside = set.macros.get(self.macros.selected);
        let group = beside.map_or(String::new(), |m| m.group.clone());
        self.begin_draft(None, Macro::new("", &group, ""));
    }

    /// Opens one to change it.
    pub fn change_macro(&mut self, place: usize) {
        let one = self.macros.sets.used().macros.get(place).cloned();
        if let Some(one) = one {
            self.macros.selected = place;
            self.begin_draft(Some(place), one);
        }
    }

    fn toggle_macro_family(&mut self, family: &str) {
        let Some(draft) = &mut self.macros.draft else {
            return;
        };
        let modes = &mut draft.one.modes;
        match modes.iter().position(|m| m == family) {
            Some(place) => _ = modes.remove(place),
            None => modes.push(family.into()),
        }
    }

    pub fn save_macro_draft(&mut self) -> Result<(), String> {
        let Some(draft) = &self.macros.draft else {
            return Ok(());
        };
        if self.text(WORDS).trim().is_empty() && self.text(TITLE).trim().is_empty() {
            return Err("Type a title and a text first".into());
        }
        let one = Macro {
            title: self.text(TITLE).into(),
            button: self.text(BUTTON).into(),
            group: self.text(GROUP_NAME).into(),
            text: self.text(WORDS).into(),
            ..draft.one.clone()
        };
        self.put_macro_at(draft.place, one)?;
        self.macros.draft = None;
        Ok(())
    }

    /// Saves a macro at its place in the set, or as a new one behind the chosen one. Gives back the place.
    pub(super) fn put_macro_at(
        &mut self,
        place: Option<usize>,
        one: Macro,
    ) -> Result<usize, String> {
        // It is told now, not only when it is sent.
        super::fields::tokens(&one.text)?;
        let selected = self.macros.selected;
        let set = self.macros.sets.used_mut().ok_or("There is no set")?;
        let place = match place {
            Some(place) => {
                *set.macros.get_mut(place).ok_or("This macro is gone")? = one.tidy();
                place
            }
            None if set.macros.len() >= MOST => {
                return Err(format!("A set has room for {MOST} macros"));
            }
            None => {
                let place = set.macros.len().min(selected + 1);
                set.macros.insert(place, one.tidy());
                place
            }
        };
        self.macros.selected = place;
        self.keep_macros();
        Ok(place)
    }

    pub(super) fn copy_macro(&mut self, place: usize) -> Result<(), String> {
        let one = self.macros.sets.used().macros.get(place).cloned();
        let one = one.ok_or("There is no such macro")?;
        self.macros.selected = place;
        self.put_macro_at(None, one).map(drop)
    }

    fn switch_macro(&mut self, place: usize) {
        let set = self.macros.sets.used_mut();
        if let Some(one) = set.and_then(|s| s.macros.get_mut(place)) {
            one.is_off = !one.is_off;
            self.keep_macros();
        }
    }

    /// Moves one up or down by so many places. Gives back the new one.
    pub(super) fn move_macro(&mut self, place: usize, by: isize) -> usize {
        let Some(set) = self.macros.sets.used_mut() else {
            return place;
        };
        let last = set.macros.len().saturating_sub(1);
        let to = place.saturating_add_signed(by).min(last);
        if place <= last && to != place {
            let one = set.macros.remove(place);
            set.macros.insert(to, one);
            self.keep_macros();
        }
        self.macros.selected = to;
        to
    }

    pub(super) fn delete_macro(&mut self, place: usize) -> Result<String, String> {
        let set = self.macros.sets.used_mut().ok_or("There is no set")?;
        if place >= set.macros.len() {
            return Err("There is no such macro".into());
        }
        let one = set.macros.remove(place);
        self.macros.selected = place.min(set.macros.len().saturating_sub(1));
        let title = one.title.clone();
        self.macros.gone = Some((place, one));
        self.keep_macros();
        Ok(format!("{} deleted", raw(title)))
    }

    fn bring_macro_back(&mut self) {
        if let Some((place, one)) = self.macros.gone.take()
            && let Some(set) = self.macros.sets.used_mut()
        {
            let place = place.min(set.macros.len());
            set.macros.insert(place, one);
            self.macros.selected = place;
            self.keep_macros();
        }
    }

    // Sets

    pub fn macro_set_name(&self) -> String {
        self.macros.sets.used().name.clone()
    }

    pub(super) fn add_macro_set(&mut self, name: &str, is_copy: bool) -> Result<(), String> {
        if self.macros.sets.is_full() {
            return Err("There is no room for more sets, delete one first".into());
        }
        let macros = match is_copy {
            true => self.macros.sets.used().macros.clone(),
            false => Vec::new(),
        };
        let name = name.into();
        let place = self.macros.sets.add(Set { name, macros });
        self.use_macro_set(place);
        Ok(())
    }

    pub(super) fn rename_macro_set(&mut self, name: &str) -> Result<(), String> {
        if name.trim().is_empty() {
            return Err("Type a name first".into());
        }
        let place = self.macros.sets.in_use;
        self.macros.sets.rename(place, name);
        self.texts.insert(SET_NAME, self.macro_set_name());
        self.keep_macros();
        Ok(())
    }

    /// Deletes the set in use. The last one cannot be deleted.
    pub fn delete_macro_set(&mut self) -> Result<String, String> {
        let name = self.macro_set_name();
        let was_open = self.macros.sets.in_use;
        if self.macros.sets.all.len() < 2 {
            return Err("The last set cannot be deleted".into());
        }
        self.macros.sets.remove(was_open);
        self.sets_changed();
        self.open_macros();
        Ok(format!("The set {} is deleted", raw(name)))
    }

    /// The sets that come with the app are as they were. Those that a person has made stay.
    pub fn reset_macros(&mut self) -> Result<String, String> {
        for set in shipped::shipped().all {
            match self.macros.sets.place(&set.name) {
                Some(place) => self.macros.sets.all[place] = set,
                None if self.macros.sets.is_full() => {
                    return Err("There is no room for more sets, delete one first".into());
                }
                None => _ = self.macros.sets.add(set),
            }
        }
        self.sets_changed();
        self.open_macros();
        Ok("The macros that came with the app are back".into())
    }

    pub(super) fn take_macros(&mut self, from: usize, replaces: bool) -> Result<String, String> {
        let sets = &mut self.macros.sets;
        let other = sets.all.get(from).cloned().ok_or("There is no such set")?;
        if from == sets.in_use {
            return Err("This is the set in use, choose another one".into());
        }
        let set = sets.used_mut().ok_or("There is no set")?;
        let count = set.take(&other, replaces);
        self.sets_changed();
        self.macros.takes = false;
        Ok(format!("{count} macros taken over"))
    }

    /// Nothing that stood open fits any more.
    fn sets_changed(&mut self) {
        self.macros.selected = 0;
        self.macros.draft = None;
        self.macros.gone = None;
        self.texts.insert(SET_NAME, self.macro_set_name());
        self.keep_macros();
    }

    /// For the search.
    pub fn macro_functions(&self) -> Vec<crate::search::Function> {
        use crate::search::{Function, Kind::Do};
        let mut all = vec![
            Function::new("Change macros", PAGE, PAGE, Do, Self::open_macros),
            Function::new("New macro", PAGE, WORDS, Do, |s: &mut Self| s.new_macro()),
            Function::new("Load macros from a file", PAGE, SET, Do, |s: &mut Self| {
                s.file_wish = Some(FileWish::LoadMacros)
            }),
            Function::new("Save macros to a file", PAGE, SET, Do, |s: &mut Self| {
                s.file_wish = Some(FileWish::SaveMacros)
            }),
            Function::new("Stop repeating a macro", PAGE, WORDS, Do, |s: &mut Self| {
                s.halt_macro()
            }),
        ];
        for (i, set) in self.macros.sets.all.iter().enumerate() {
            let name = format!("Use the macros {}", raw(&set.name));
            let run = move |s: &mut Self| s.use_macro_set(i);
            all.push(Function::new(name, PAGE, SET, Do, run));
        }
        for (number, place) in self.macros_shown() {
            let one = &self.macros.sets.used().macros[place];
            let name = format!("Send the macro {}", raw(&one.title));
            let run = move |s: &mut Self| s.press_macro(number);
            all.push(Function::new(name, PAGE, PAGE, Do, run));
        }
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_caret_never_cuts_a_letter() {
        assert_eq!(whole("aß", 2), 1);
        assert_eq!(whole("aß", 9), 3);
        assert_eq!(whole("", 1), 0);
    }

    #[test]
    fn a_command_goes_into_the_block_around_it() {
        let text = "a {{radio\nx\n}} b";
        assert!(!is_in_block(text, 1) && is_in_block(text, 10));
        assert!(!is_in_block(text, text.len()));
    }

    #[test]
    fn examples_can_be_used_as_they_are() {
        for (name, text) in EXAMPLES {
            for token in crate::macros::fields::tokens(text).unwrap() {
                if let crate::macros::fields::Token::Field(field, _) = token {
                    assert!(
                        crate::macros::fields::find(&field).is_some(),
                        "{name}: {field}"
                    );
                }
            }
        }
        for (name, text) in ORDERS.into_iter().take(ORDERS.len() - 1) {
            assert!(
                crate::macros::radio::read(text).unwrap().is_some(),
                "{name}"
            );
        }
    }
}
