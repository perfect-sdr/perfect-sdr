// SPDX-License-Identifier: MPL-2.0

//! The page Radio: frequency, meters, buttons and sliders of the connected radio.
//!
//! At the top is what one looks at all the time: the frequencies, the meters, the tuning bars and the spectrum. Below
//! are groups with everything the radio can do, in as many columns as there is room for. What is in them, and in which
//! order, the person decides, see `transceiver/layout.rs`. What is turned and pulled goes to `transceiver/face.rs`.

mod arrange;
mod bars;
mod dials;
mod groups;
mod meters;
mod send_keys;

use gpui::Context;

use super::*;
use crate::transceiver::layout::{BARS, CLOCK, Layout, METERS, SPECTRUM};
use crate::transceiver::{beside, face, setup};
use crate::words::prelude::*;

/// Beside the content of a phone.
const PHONE_SIDES: f32 = 16.0;

/// Puts parts below each other in so many columns, each where there is most room. They come with about how high they are.
pub(super) fn flow(parts: Vec<(f32, AnyElement)>, count: usize) -> Div {
    let mut columns: Vec<(f32, Vec<AnyElement>)> = (0..count).map(|_| (0.0, Vec::new())).collect();
    for (height, part) in parts {
        let shortest = columns.iter_mut().min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((used, all)) = shortest {
            *used += height + tight(10.0);
            all.push(part);
        }
    }
    row()
        .flex_none()
        .items_start()
        .gap(px(tight(10.0)))
        .children(columns.into_iter().map(|(_, parts)| {
            column()
                .flex_1()
                .min_w_0()
                .gap(px(tight(10.0)))
                .children(parts)
        }))
}

impl Station {
    pub(super) fn rig_radio(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if !self.rig_is_there() {
            return vec![self.rig_missing(cx).into_any_element()];
        }
        let width = self.rig_width();
        let layout = self.rig_layout();
        let shows = |part: &str| !layout.is_hidden(part);
        let mut all = Vec::new();
        let meters = shows(METERS).then(|| self.rig_meters(cx)).flatten();
        // The meters stand beside the frequencies if both have enough room.
        let beside = width >= wide(1080.0) && meters.is_some();
        let dials = match beside {
            true => (width - tight(10.0)) * 0.62,
            false => width,
        };
        let dials = self.rig_frequencies(dials, shows(CLOCK), cx);
        match meters {
            Some(meters) if beside => all.push(
                row()
                    .flex_none()
                    .items_stretch()
                    .gap(px(tight(10.0)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .w(gpui::relative(0.62))
                            .child(dials.flex_1()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(meters.flex_1()),
                    )
                    .into_any_element(),
            ),
            meters => {
                all.push(dials.into_any_element());
                all.extend(meters.map(IntoElement::into_any_element));
            }
        }
        if shows(BARS) {
            all.extend(self.rig_bars(width, cx));
        }
        if shows(SPECTRUM) {
            all.extend(self.rig_spectrum(0, cx));
            all.extend(self.rig_spectrum(1, cx));
        }
        let columns = match width {
            w if w >= wide(1080.0) => 3,
            w if w >= wide(700.0) => 2,
            _ => 1,
        };
        all.push(self.rig_layout_line(&layout, cx).into_any_element());
        let groups = match self.face.editing {
            true => {
                all.push(self.rig_arrange(&layout, cx).into_any_element());
                self.rig_groups_to_arrange(&layout, cx)
            }
            false => self.rig_groups(&layout, cx),
        };
        all.push(flow(groups, columns).into_any_element());
        all
    }

    /// The groups alone, for another screen.
    pub(in crate::tablet) fn transceiver_controls(
        &self,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        if !self.rig_is_there() {
            return Vec::new();
        }
        let groups = self.rig_groups(&self.rig_layout(), cx);
        groups.into_iter().map(|g| g.1).collect()
    }

    /// Room for the page.
    pub(super) fn rig_width(&self) -> f32 {
        match phone() {
            true => self.window.0 - 2.0 * PHONE_SIDES,
            false => self.window.0 - RAIL - 2.0 * tight(12.0),
        }
    }

    /// Notes where something is that is pulled, or that a list hangs on.
    fn rig_place(&self, key: impl Into<String>) -> gpui::Canvas<()> {
        let (places, key) = (self.face.places.clone(), key.into());
        canvas(
            move |bounds, _, _| {
                places.borrow_mut().insert(key, bounds);
            },
            |_, (), _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// A button that opens a list. `key` is where the list stands.
    fn rig_list_button(
        &self,
        key: &str,
        list: face::List,
        button: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let key = key.to_string();
        button
            .relative()
            .child(self.rig_place(key.clone()))
            .on_click(Self::act(cx, move |s| s.open_rig_list(list.clone(), &key)))
    }

    /// Instead of the radio: what is missing, and what can be done about it.
    pub(super) fn rig_missing(&self, cx: &mut Context<Self>) -> Div {
        let on = self.is_on(SWITCH);
        let made_up = self.option(crate::transceiver::WAY) == setup::PRETEND;
        let (title, words) = match on {
            true => ("No answer from the radio yet", self.transceiver_words()),
            false => (
                "No radio is connected",
                "Connect your radio to see its frequency, meters, buttons and sliders here.".into(),
            ),
        };
        let wake = self.can_switch_on().then(|| {
            chip("switch the radio on", "Switch the radio on", false)
                .on_click(Self::act(cx, Self::switch_radio_on))
        });
        let large = |chip: Stateful<Div>| chip.h(px(tight(44.0)));
        let connect = chip(
            "connect the radio",
            if on { "Disconnect" } else { "Connect" },
            if on { Lit::No } else { MAIN },
        );
        card()
            .flex_none()
            .p(px(tight(24.0)))
            .gap(px(tight(14.0)))
            .child(headline(title))
            .child(div().max_w(px(wide(620.0))).child(words))
            .child(
                row()
                    .flex_wrap()
                    .gap(px(tight(8.0)))
                    .child(large(connect).on_click(Self::act(cx, |s| s.toggle(SWITCH))))
                    .children(wake.map(large))
                    .children((!on || !made_up).then(|| {
                        large(chip("try a made-up radio", "Try it with a made-up radio", false))
                            .on_click(Self::act(cx, Self::try_made_up_radio))
                    }))
                    .child(
                        large(chip("to the connections", format!("Connections {MORE}"), false))
                            .on_click(Self::act(cx, |s| s.set_option(PAGE, "Connections"))),
                    ),
            )
            .child(
                dim("The made-up radio is an IC-7300 inside the app. Everything can be tried with it, and nothing is sent.")
                    .max_w(px(wide(620.0)))
                    .text_size(px(small())),
            )
    }

    /// One of the spectra the radio itself shows, or a line to switch it on.
    fn rig_spectrum(&self, which: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let portrait = &self.transceiver.status.portrait;
        if ![portrait.spectrum, portrait.sub_spectrum][which] {
            return None;
        }
        let name = beside::SPECTRA[which];
        let on = self.is_on(name);
        let tuned = match which {
            0 => self.rig_tuned(),
            _ if self.rig_control("sub").is_some() => "sub",
            _ => face::SECOND,
        };
        let head = row()
            .flex_none()
            .flex_wrap()
            .gap(px(tight(8.0)))
            .child(headline(["Spectrum of the radio", name][which]))
            .children(self.info(name, cx))
            .child(div().flex_1());
        let switch = chip(
            ("show the spectrum", which),
            if on { "Hide" } else { "Show" },
            false,
        )
        .named(if on {
            "Hide the spectrum"
        } else {
            "Show the spectrum"
        })
        .on_click(Self::act(cx, move |s| s.toggle(name)));
        let radio = self
            .spectrum_radio(which)
            .and_then(|d| self.radio(d))
            .filter(|_| on);
        let Some(radio) = radio else {
            let words = if on { "Waiting for the radio" } else { "" };
            let line = head.child(dim(words)).child(switch);
            return Some(
                card()
                    .id(("radio spectrum", which))
                    .flex_none()
                    .child(line)
                    .into_any_element(),
            );
        };
        let device = radio.device;
        let (center, span) = (radio.center, radio.span);
        let mut look = self.look(radio, center, span, true);
        look.marks.clear();
        look.flags.clear();
        look.color = theme().radios[which];
        let frequency = |name: &str, number| {
            let hz = self.rig_value(name)?;
            Some(crate::scope::Mark {
                number,
                frequency: hz,
                edges: self.rig_edges(),
                selected: name == tuned,
            })
        };
        if which == 0 {
            let split = self.rig_value("split") == Some(1.0);
            look.marks.extend(frequency(face::MAIN, 1));
            look.marks
                .extend(frequency(face::SECOND, 2).filter(|_| split));
        } else {
            look.marks.extend(frequency(tuned, 1));
        }
        let zoom = |id: &'static str, sign: &'static str, name, by: i32, cx: &mut Context<Self>| {
            chip((id, which), sign, false)
                .named(name)
                .on_click(Self::act(cx, move |s| s.zoom(device, by)))
        };
        // How wide the radio itself looks is the best zoom there is.
        let lists = self.transceiver.status.portrait.controls.iter();
        let lists = lists.filter(|c| c.name.starts_with("scope_") && c.settable);
        let lists = lists.filter(|c| matches!(c.kind, perfect_sdr_rig::Kind::Choice(_)));
        let lists: Vec<_> = lists
            .take([3, 0][which])
            .map(|c| {
                self.rig_choice(c, "beside the spectrum", cx)
                    .min_w(px(wide(120.0)))
            })
            .collect();
        let head = head
            .children(lists)
            .child(zoom("wider spectrum", "\u{2212}", "Zoom out", 1, cx))
            .child(dim(crate::screen::khz(span)))
            .child(zoom("narrower spectrum", "+", "Zoom in", -1, cx))
            .child(
                chip(
                    ("spectrum on Listen", which),
                    format!("Listen {MORE}"),
                    false,
                )
                .named("Open it on the Listen screen")
                .on_click(Self::act(cx, move |s| {
                    s.show(Screen::Receive);
                    let _ = s.select_radio(device);
                })),
            )
            .child(switch);
        let scope = radio.scope.clone();
        let picture = div()
            .id(("picture of the radio", which))
            .picture(format!(
                "Spectrum and waterfall, {} to {} MHz",
                crate::screen::mhz(center - span / 2.0),
                crate::screen::mhz(center + span / 2.0)
            ))
            .relative()
            .flex_none()
            .h(px(sized(300.0, 240.0)))
            .overflow_hidden()
            .cursor(gpui::CursorStyle::Crosshair)
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, (), window, cx| {
                        scope.borrow_mut().paint(bounds, &look, window, cx)
                    },
                )
                .size_full(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, event: &gpui::MouseDownEvent, _, cx| {
                    let there = s.radio(device).and_then(|r| {
                        let scope = r.scope.borrow();
                        scope.frequency_at(event.position, r.center, r.span)
                    });
                    if let Some((hz, _)) = there {
                        s.tune_rig(tuned, (hz / 100.0).round() * 100.0);
                    }
                    cx.notify();
                }),
            )
            .child(rounded_off(tight(10.0), None));
        let card = card()
            .id(("radio spectrum", which))
            .flex_none()
            .child(head)
            .child(picture);
        Some(card.into_any_element())
    }

    /// What the radio hears around its frequency, as far as the mode tells.
    fn rig_edges(&self) -> (f64, f64) {
        use perfect_sdr_rig::Mode as Heard;
        let width = self.rig_value("width").filter(|w| *w > 50.0);
        match self.transceiver.status.mode.as_ref().and_then(|m| m.like) {
            Some(Heard::Usb) => (0.0, width.unwrap_or(2_700.0)),
            Some(Heard::Lsb) => (-width.unwrap_or(2_700.0), 0.0),
            Some(Heard::Cw) => (-width.unwrap_or(500.0) / 2.0, width.unwrap_or(500.0) / 2.0),
            Some(Heard::Am) => (-3_000.0, 3_000.0),
            Some(Heard::Fm | Heard::Wfm) => (-6_000.0, 6_000.0),
            None => (0.0, 0.0),
        }
    }

    /// The frequency, the signal and the key of the connected radio in one line, for the Listen screen.
    pub(in crate::tablet) fn rig_strip(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        if !self.rig_is_there() {
            return None;
        }
        let status = &self.transceiver.status;
        let sends = status.sending || status.keyed;
        let level = status.level;
        let part = level.map_or(0.0, |l| (l + 54.0) / 114.0);
        let narrow = self.window.0 < wide(900.0);
        let transmit = chip(
            "transmit with the radio",
            if sends { "Stop" } else { "Transmit" },
            false,
        )
        .named(if sends {
            "Stop the radio"
        } else {
            "Transmit with the radio"
        })
        .when(
            sends || self.is_on(crate::transceiver::send::ALLOWED),
            |d| {
                let back = if sends {
                    hue().transmit
                } else {
                    hue().transmit_ready
                };
                d.bg(rgb(back)).text_color(rgb(0xffffff))
            },
        )
        .on_click(Self::act(cx, |s| s.toggle_rig_key()));
        Some(
            row()
                .id("transceiver strip")
                .part(gpui::Role::Group, "Transceiver")
                .flex_none()
                .gap(px(tight(16.0)))
                .mb(px(tight(10.0)))
                .px(px(tight(14.0)))
                .py(px(tight(6.0)))
                .rounded(px(tight(14.0)))
                .bg(rgb(hue().panel))
                .whitespace_nowrap()
                .child(
                    chip(
                        "to the transceiver",
                        format!("{} {MORE}", self.transceiver_words()),
                        false,
                    )
                    .on_click(Self::act(cx, Self::open_transceiver)),
                )
                .children(self.rig_value(face::MAIN).map(|hz| {
                    bold(format!("{} MHz", crate::screen::mhz(hz)))
                        .text_size(px(letters(20.0)))
                        .text_color(rgb(hue().text_strong))
                }))
                .children(self.rig_mode().map(|m| div().child(m)))
                .children((!narrow).then(|| {
                    div().flex_1().min_w_0().max_w(px(300.0)).child(self.meter(
                        part,
                        part,
                        theme().radios[0],
                        8.0,
                    ))
                }))
                .children(level.map(|l| dim(crate::transceiver::strength(l)).w(px(wide(76.0)))))
                .child(div().flex_1())
                .children(status.portrait.keys.then_some(transmit)),
        )
    }
}
