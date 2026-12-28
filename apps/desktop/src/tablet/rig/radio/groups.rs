// SPDX-License-Identifier: MPL-2.0

//! Everything the radio can do, in groups: switches and what is done once as buttons, what can be chosen as lists, and
//! levels as sliders.

use gpui::{AccessibleAction, Context, KeyDownEvent, MouseDownEvent, Role, accesskit::ActionData};
use perfect_sdr_rig::{Control, Kind};

use super::*;
use crate::screen::paint_slider;
use crate::transceiver::face::{List, label_of};
use crate::transceiver::layout::{
    BANDS, FOLLOW, Item, KEYS, MACROS, MEMORIES, MODES, Own, RECORDER, Style,
};
use crate::transceiver::panel::shown;

/// Things of the same kind that stand together.
#[derive(Clone, Copy, PartialEq)]
enum Shape {
    Button,
    List,
    Slider,
    /// Has a form of its own.
    Part,
}

impl Station {
    /// The cards with everything the layout shows, each with about its height.
    pub(super) fn rig_groups(
        &self,
        layout: &Layout,
        cx: &mut Context<Self>,
    ) -> Vec<(f32, AnyElement)> {
        let mut all = Vec::new();
        for (number, group) in layout.groups.iter().enumerate() {
            let mut height = tight(60.0);
            // What stands behind each other and has the same form shares a line.
            let mut blocks: Vec<(Shape, Vec<Stateful<Div>>)> = Vec::new();
            for (place, item) in group.items.iter().enumerate() {
                let Some((shape, part)) = self.rig_item(layout, number, place, item, cx) else {
                    continue;
                };
                height += match shape {
                    Shape::Button => tight(16.0),
                    Shape::List => tight(29.0),
                    Shape::Slider => tight(44.0),
                    Shape::Part => self.height_of_part(item),
                };
                match blocks.last_mut() {
                    Some((last, parts)) if *last == shape && shape != Shape::Part => {
                        parts.push(part)
                    }
                    _ => blocks.push((shape, vec![part])),
                }
            }
            if blocks.is_empty() {
                continue;
            }
            let blocks = blocks.into_iter().map(|(shape, parts)| match shape {
                Shape::Button => wrap(parts),
                Shape::List => columns(2, parts),
                Shape::Slider | Shape::Part => column().children(parts),
            });
            let card = card()
                .id(("group of the radio", number))
                .flex_none()
                .px(px(tight(16.0)))
                .child(headline(label_of(&group.name)))
                .children(blocks);
            all.push((height, card.into_any_element()));
        }
        all
    }

    fn height_of_part(&self, item: &Item) -> f32 {
        let portrait = &self.transceiver.status.portrait;
        let lines = |count: usize, columns: usize| count.div_ceil(columns) as f32 * tight(45.0);
        match item {
            Item::Control(name) => match name.as_str() {
                KEYS if portrait.morse => tight(230.0),
                KEYS => tight(160.0),
                BANDS => lines(self.rig_bands().len(), 4),
                MODES => lines(portrait.modes.len(), 4),
                MEMORIES => tight(400.0),
                RECORDER => tight(100.0),
                MACROS => lines(self.macros_here().iter().filter(|m| m.1.button).count(), 3),
                _ => tight(150.0),
            },
            Item::Own(_) => 0.0,
        }
    }

    fn rig_item(
        &self,
        layout: &Layout,
        group: usize,
        place: usize,
        item: &Item,
        cx: &mut Context<Self>,
    ) -> Option<(Shape, Stateful<Div>)> {
        let name = match item {
            Item::Own(own) => {
                let id = SharedString::from(format!("own button {group} {place}"));
                return Some((Shape::Button, self.own_button(id, own, cx)));
            }
            Item::Control(name) if layout.is_hidden(name) => return None,
            Item::Control(name) => name,
        };
        let part = match name.as_str() {
            KEYS => Some(self.rig_send_keys(cx)?),
            BANDS => Some(self.rig_band_buttons(cx)),
            MODES => Some(self.rig_mode_buttons(cx)?),
            MACROS => Some(self.rig_macro_buttons(cx)?),
            MEMORIES => Some(self.memories_of_radio(cx)),
            RECORDER => (!self.receivers.is_empty()).then(|| div().child(self.recorder_strip(cx))),
            FOLLOW => Some(self.rig_and_receiver(cx)),
            _ => None,
        };
        if let Some(part) = part {
            let id = SharedString::from(format!("part {name}"));
            return Some((Shape::Part, part.id(id)));
        }
        let control = self.rig_control(name)?;
        let value = self.rig_value(name);
        match &control.kind {
            Kind::Switch => {
                let on = value.is_some_and(|v| v > 0.0);
                let name = name.clone();
                let button = chip(
                    SharedString::from(format!("switch {name}")),
                    control.label.clone(),
                    on,
                )
                .pressed(on);
                let button = match control.settable {
                    true => button.on_click(Self::act(cx, move |s| {
                        s.change_rig(&name, f64::from(u8::from(!on)))
                    })),
                    false => button.cursor_default(),
                };
                Some((Shape::Button, button))
            }
            Kind::Action => {
                let name = name.clone();
                let button = chip(
                    SharedString::from(format!("action {name}")),
                    control.label.clone(),
                    false,
                );
                let button = button.on_click(Self::act(cx, move |s| s.change_rig(&name, 1.0)));
                Some((Shape::Button, button))
            }
            Kind::Choice(_) => Some((Shape::List, self.rig_choice(control, "in its group", cx))),
            Kind::Level { .. } if layout.has_slider(name) => {
                Some((Shape::Slider, self.rig_slider(control, value, cx)))
            }
            _ => None,
        }
    }

    /// A small frame with the name of a list and what is chosen. It opens the list.
    pub(super) fn rig_choice(
        &self,
        control: &Control,
        place: &str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let words = self.rig_choice_words(control);
        let key = format!("list {} {place}", control.name);
        let frame = column()
            .id(SharedString::from(key.clone()))
            .justify_center()
            .min_h(px(tight(50.0)))
            .px(px(tight(12.0)))
            .py(px(tight(4.0)))
            .rounded(px(tight(10.0)))
            .bg(rgb(hue().button))
            .cursor_pointer()
            .named(control.label.clone())
            .valued(words.clone())
            .child(
                div()
                    .truncate()
                    .text_size(px(letters(12.0)))
                    .line_height(px(wide(16.0)))
                    .text_color(rgb(hue().text_dim))
                    .silent(crate::words::t(control.label.clone())),
            )
            .child(
                row()
                    .justify_between()
                    .gap(px(tight(6.0)))
                    .line_height(px(wide(19.0)))
                    .text_color(rgb(hue().text_strong))
                    .child(div().min_w_0().truncate().silent(crate::words::t(words)))
                    .child(dim(DOWN).flex_none()),
            );
        if !control.settable {
            return frame.cursor_default();
        }
        let list = List::Control(control.name.clone());
        self.rig_list_button(
            &key,
            list,
            frame.hover(|d| d.bg(rgb(hue().button_hover))),
            cx,
        )
    }

    /// A level with its name and value.
    fn rig_slider(
        &self,
        control: &Control,
        value: Option<f64>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let Kind::Level {
            low, high, step, ..
        } = control.kind.clone()
        else {
            return div().id("no level");
        };
        let part = value.map_or(0.0, |v| ((v - low) / (high - low).max(1e-9)) as f32);
        let part = part.clamp(0.0, 1.0);
        let words = value.map_or("\u{2013}".into(), |v| shown(&control.kind, v));
        let one = (step / (high - low).max(1e-9) * 100.0).max(1.0) as f32;
        let name = control.name.clone();
        let change = |by: f64| {
            let name = name.clone();
            cx.listener(move |s, _: &(), _, cx| {
                s.step_rig(&name, by);
                cx.notify();
            })
        };
        let (less, more) = (change(-1.0), change(1.0));
        let set = {
            let name = name.clone();
            cx.listener(move |s, to: &f64, _, cx| {
                s.slide_rig(&name, to / 100.0);
                cx.notify();
            })
        };
        let (keyed, pressed, touched) = (name.clone(), name.clone(), name.clone());
        let slider = div()
            .id(SharedString::from(format!("level {name}")))
            .control(Role::Slider)
            .named(control.label.clone())
            .valued(words.clone())
            .percent(part * 100.0, one)
            .on_reader(AccessibleAction::Decrement, move |_, window, cx| {
                less(&(), window, cx)
            })
            .on_reader(AccessibleAction::Increment, move |_, window, cx| {
                more(&(), window, cx)
            })
            .on_reader(AccessibleAction::SetValue, move |data, window, cx| {
                if let Some(ActionData::NumericValue(value)) = &data {
                    set(value, window, cx)
                }
            })
            .on_key_down(cx.listener(move |s, event: &KeyDownEvent, _, cx| {
                let by = match event.keystroke.key.as_str() {
                    _ if event.keystroke.modifiers.modified() => return,
                    "left" | "down" => -1.0,
                    "right" | "up" => 1.0,
                    "pagedown" => -10.0,
                    "pageup" => 10.0,
                    "home" => -100.0,
                    "end" => 100.0,
                    _ => return,
                };
                s.step_rig(&keyed, by);
                cx.stop_propagation();
                cx.notify();
            }))
            .relative()
            .flex_1()
            .min_w_0()
            .h(px(sized(44.0, 26.0)))
            .cursor(gpui::CursorStyle::ResizeLeftRight)
            .child(self.rig_place(format!("slider {name}")))
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, (), window, _| paint_slider(bounds, part, window),
                )
                .size_full(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, event: &MouseDownEvent, _, cx| {
                    s.grab_slider(&pressed, event.position);
                    cx.notify();
                }),
            )
            .child(Self::finger(cx, move |s, position| {
                s.grab_slider(&touched, position);
                true
            }));
        row()
            .id(SharedString::from(format!("line of level {name}")))
            .flex_none()
            .min_h(px(tight(44.0)))
            .gap(px(tight(12.0)))
            .child(
                div()
                    .flex_none()
                    .w(px(wide(136.0)))
                    .line_height(px(wide(18.0)))
                    .child(control.label.clone()),
            )
            .child(slider)
            .child(
                row()
                    .flex_none()
                    .justify_end()
                    .w(px(wide(66.0)))
                    .whitespace_nowrap()
                    .text_color(rgb(hue().text_soft))
                    .child(words),
            )
    }

    /// A button of the person, in the style they gave it.
    pub(super) fn own_button(
        &self,
        id: SharedString,
        own: &Own,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let deed = own.deed.clone();
        let on = self.is_own_on(&deed);
        styled(chip(id, crate::words::raw(&own.text), on), own.style, on)
            .on_click(Self::act(cx, move |s| s.run_own(&deed)))
    }

    fn rig_mode_buttons(&self, cx: &mut Context<Self>) -> Option<Div> {
        let modes = &self.transceiver.status.portrait.modes;
        let now = self.rig_mode();
        let chips = modes.iter().map(|mode| {
            let name = mode.clone();
            chip(
                SharedString::from(format!("radio mode {mode}")),
                mode.clone(),
                now.as_ref() == Some(mode),
            )
            .px(px(2.0))
            .on_click(Self::act(cx, move |s| s.choose_rig_mode(&name)))
        });
        (!modes.is_empty()).then(|| columns(4, chips.collect::<Vec<_>>()))
    }

    fn rig_band_buttons(&self, cx: &mut Context<Self>) -> Div {
        let chips = self.rig_bands().into_iter().map(|band| {
            let here = self.is_rig_on(&band);
            chip(
                SharedString::from(format!("radio band {}", band.name)),
                band.title.clone(),
                here,
            )
            .px(px(2.0))
            .on_click(Self::act(cx, move |s| s.go_to_rig_band(&band)))
        });
        columns(4, chips.collect::<Vec<_>>())
    }

    /// How the radio and the receiver of the app go together.
    fn rig_and_receiver(&self, cx: &mut Context<Self>) -> Div {
        // The first one says what the radio is, which stands above already.
        let parts = self.transceiver_parts(cx).into_iter().skip(1).take(2);
        column()
            .gap(px(tight(9.0)))
            .children(self.info("Follow transceiver", cx))
            .children(parts)
    }
}

/// A button in one of the styles.
pub(super) fn styled(button: Stateful<Div>, style: Style, on: bool) -> Stateful<Div> {
    // Which one is on is seen in every style.
    let colored = |button: Stateful<Div>, color: u32| {
        button
            .bg(rgb(color))
            .text_color(rgb(0xffffff))
            .border_2()
            .border_color(rgb(if on { hue().text_strong } else { color }))
    };
    match style {
        Style::Plain => button,
        Style::Outlined if on => button,
        Style::Outlined => button
            .bg(rgb(hue().panel))
            .border_1()
            .border_color(rgb(hue().input_line)),
        Style::Bright => button
            .bg(rgb(hue().accent))
            .text_color(rgb(hue().accent_text))
            .when(on, |d| d.border_2().border_color(rgb(hue().text_strong))),
        Style::Red => colored(button, 0x8f2820),
        Style::Green => colored(button, 0x2f6e3a),
        Style::Blue => colored(button, 0x2b5688),
    }
}
