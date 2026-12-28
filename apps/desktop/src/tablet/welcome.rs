// SPDX-License-Identifier: MPL-2.0

//! How the setup at the first start looks, on every device. What it does is in `welcome.rs`.

use gpui::{Context, linear_color_stop, linear_gradient};

use super::*;
use crate::modules::{self, GROUPS, MODULES};
use crate::welcome::{FIELDS, Step};

/// Width of what is read.
const WIDE: f32 = 1080.0;

type Deed = fn(&mut Station);

/// The large buttons at the lower edge.
fn large(id: &'static str, label: &'static str, on: bool) -> Stateful<Div> {
    let (back, text) = match on {
        true => (hue().selected, hue().selected_text),
        false => (hue().button, hue().text),
    };
    row()
        .id(id)
        .flex_none()
        .justify_center()
        .h(px(48.0))
        .px(px(either(18.0, 26.0)))
        .rounded(px(12.0))
        .whitespace_nowrap()
        .cursor_pointer()
        .bg(rgb(back))
        .text_color(rgb(text))
        .when(on, |d| d.font_weight(BOLD))
        .when(!on, |d| d.hover(|d| d.bg(rgb(hue().button_hover))))
        .child(label)
}

/// A button without a background, for the way that is not meant for most.
fn quiet(id: &'static str, label: &'static str) -> Stateful<Div> {
    large(id, label, false)
        .bg(clear(hue().button, 0))
        .px(px(16.0))
        .text_color(rgb(hue().text_soft))
}

/// Something to choose, with a picture. What is chosen has a frame.
fn tile(id: &'static str, picture: &'static str, about: &'static str, on: bool) -> Stateful<Div> {
    let color = if on { hue().text_strong } else { hue().text };
    let edge = if on { hue().selected } else { hue().panel };
    let words = column()
        .flex_1()
        .min_w_0()
        .gap(px(3.0))
        .child(bold(id).text_color(rgb(hue().text_strong)))
        .child(
            dim(about)
                .text_size(px(small()))
                .line_height(px((small() * 1.4).round())),
        );
    div()
        .id(id)
        .flex()
        .p(px(either(14.0, 18.0)))
        .gap(px(either(16.0, 14.0)))
        .rounded(px(14.0))
        .border_2()
        .border_color(rgb(edge))
        .bg(rgb(hue().panel))
        .cursor_pointer()
        .when(!on, |d| d.hover(|d| d.border_color(rgb(hue().line))))
        .map(|d| match phone() {
            true => d.items_center(),
            false => d.flex_col(),
        })
        .child(
            row()
                .flex_none()
                .child(icon(picture, 28.0, color))
                .child(div().flex_1())
                .when(on && !phone(), |d| {
                    d.child(icon("check", 20.0, hue().text_strong))
                }),
        )
        .child(words)
        .when(on && phone(), |d| {
            d.child(icon("check", 20.0, hue().text_strong))
        })
}

fn panel() -> Div {
    column()
        .relative()
        .flex_none()
        .rounded(px(14.0))
        .bg(rgb(hue().panel))
        .overflow_hidden()
}

impl Station {
    /// The whole window, as long as the setup is open.
    pub fn welcome_screen(
        &mut self,
        sides: (Pixels, Pixels),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // It is read, not watched.
        let _room = roomy();
        let content = match self.welcome.step() {
            Some(Step::You) => self.welcome_you(cx),
            Some(Step::Modules) => self.welcome_modules(cx),
            Some(Step::Radio) => self.welcome_radio(cx),
            Some(Step::Hello) | None => return self.welcome_hello(sides, cx),
        };
        let (width, height) = self.window;
        // Where it is low, or the keyboard is open, the page needs all the room.
        let above = match height {
            h if h >= 860.0 => 168.0,
            h if h >= 700.0 => 126.0,
            h if h >= 600.0 => 84.0,
            _ => 0.0,
        };
        let fall = (above > 0.0).then(|| {
            self.welcome.fall.fit(width, above);
            div()
                .relative()
                .flex_none()
                .h(px(above))
                .border_b_1()
                .border_color(rgb(hue().line))
                .child(self.welcome.fall.view(0.0).size_full())
        });
        let page = column()
            .id("welcome")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(
                row().flex_none().justify_center().items_start().child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .max_w(px(WIDE + 48.0))
                        .px(px(either(16.0, 24.0)))
                        .py(px(either(18.0, 26.0)))
                        .gap(px(14.0))
                        .children(content),
                ),
            );
        column()
            .flex_1()
            .min_h_0()
            .pl(sides.0)
            .pr(sides.1)
            .bg(rgb(hue().background))
            .text_size(px(normal()))
            .line_height(px((normal() * 1.4).round()))
            .children(fall)
            .child(self.scrolls("welcome", page, cx))
            .child(self.welcome_foot(cx))
            .into_any_element()
    }

    /// The opening picture: the name of the app comes in on the waterfall.
    fn welcome_hello(&mut self, sides: (Pixels, Pixels), cx: &mut Context<Self>) -> AnyElement {
        let (width, height) = self.window;
        let low = height < 560.0;
        let spectrum = (height * 0.15).clamp(36.0, 150.0);
        self.welcome.fall.fit(width, height - spectrum);
        let side = if phone() {
            24.0
        } else {
            (width * 0.06).max(40.0)
        };
        let shade = linear_gradient(
            180.0,
            linear_color_stop(clear(hue().background, 0), 0.0),
            linear_color_stop(rgb(hue().background), 0.62),
        );
        let title = if phone() { 34.0 } else { 52.0 };
        let words = column()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .pl(px(side) + sides.0)
            .pr(px(side) + sides.1)
            .pt(px(if low { 60.0 } else { 150.0 }))
            .pb(px(if low { 18.0 } else { 44.0 }))
            .gap(px(if low { 8.0 } else { 14.0 }))
            .bg(shade)
            .child(
                bold("Your station starts here")
                    .text_size(px(title))
                    .line_height(px(title * 1.15))
                    .text_color(rgb(hue().text_strong)),
            )
            .child(
                div()
                    .max_w(px(620.0))
                    .text_size(px(normal() + 1.0))
                    .line_height(px((normal() * 1.5).round()))
                    .text_color(rgb(hue().text_soft))
                    .child(
                        "Three short steps: your callsign, the modules you want, and your radio. \
                         You can change all of it later.",
                    ),
            )
            .child(
                row()
                    .pt(px(if low { 0.0 } else { 10.0 }))
                    .gap(px(10.0))
                    .child(
                        large("next step", "Set up my station", true)
                            .on_click(Self::act(cx, Self::next_step)),
                    )
                    .child(quiet("skip setup", "Skip").on_click(Self::act(cx, Self::end_welcome))),
            );
        div()
            .id("welcome")
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .child(
                self.welcome
                    .fall
                    .view(spectrum)
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
            )
            .child(words)
            .into_any_element()
    }

    /// Where one is, and the ways back and ahead.
    fn welcome_foot(&self, cx: &mut Context<Self>) -> Div {
        let here = self.welcome.step();
        let steps = Step::ALL.into_iter().skip(1).enumerate();
        let steps = steps.map(|(i, step)| {
            let on = here == Some(step);
            let color = if on {
                hue().text_strong
            } else {
                hue().text_faint
            };
            row()
                .gap(px(8.0))
                .text_color(rgb(color))
                .when(on, |d| d.font_weight(BOLD))
                .map(|d| match phone() {
                    true => d.child(div().size(px(8.0)).rounded_full().bg(rgb(color))),
                    false => d.child(format!("{}  {}", i + 1, step.name())),
                })
        });
        let last = here == Some(Step::Radio);
        row()
            .flex_none()
            .h(px(either(64.0, 76.0)))
            .px(px(either(10.0, 24.0)))
            .gap(px(either(6.0, 10.0)))
            .border_t_1()
            .border_color(rgb(hue().line))
            .child(quiet("previous step", "Back").on_click(Self::act(cx, Self::previous_step)))
            .child(
                row()
                    .flex_1()
                    .min_w_0()
                    .justify_center()
                    .gap(px(either(9.0, 34.0)))
                    .children(steps),
            )
            // At the end both would be the same.
            .when(!last, |d| {
                d.child(quiet("skip setup", "Skip").on_click(Self::act(cx, Self::end_welcome)))
            })
            .child(
                large("next step", if last { "Start" } else { "Continue" }, true)
                    .on_click(Self::act(cx, Self::next_step)),
            )
    }

    fn welcome_title(title: &'static str, about: &'static str) -> AnyElement {
        let size = either(26.0, 32.0);
        column()
            .flex_none()
            .pb(px(6.0))
            .gap(px(6.0))
            .child(
                bold(title)
                    .text_size(px(size))
                    .line_height(px(size * 1.2))
                    .text_color(rgb(hue().text_strong)),
            )
            .child(div().text_color(rgb(hue().text_soft)).child(about))
            .into_any_element()
    }

    /// A field with its name above, in letters of this size.
    fn welcome_field(
        &self,
        label: &'static str,
        name: &'static str,
        empty: &'static str,
        size: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let editing = self.editing == Some(name);
        let text = self.text(name).to_string();
        let blank = text.is_empty() && !editing;
        let caret = editing && (self.ticks / 22).is_multiple_of(2);
        let edge = match editing {
            true => hue().text_strong,
            false => hue().input_line,
        };
        column()
            .flex_none()
            .gap(px(6.0))
            .child(dim(label).text_size(px(small())))
            .child(
                row()
                    .id(name)
                    .relative()
                    .h(px((size * 1.3 + 20.0).round()))
                    .px(px(14.0))
                    .rounded(px(10.0))
                    .border_1()
                    .border_color(rgb(edge))
                    .bg(rgb(hue().input))
                    .cursor(gpui::CursorStyle::IBeam)
                    .text_field(name)
                    .named(label)
                    .valued(crate::words::raw(&text))
                    .children(editing.then(|| self.typed_place(name)))
                    .child(
                        row()
                            .size_full()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_size(px(size))
                            .line_height(px((size * 1.3).round()))
                            .child(match blank {
                                true => div().text_color(rgb(hue().text_faint)).silent(empty),
                                false => div()
                                    .text_color(rgb(hue().text_strong))
                                    .when(size > 24.0, |d| d.font_weight(BOLD))
                                    .silent(text),
                            })
                            .child(
                                div()
                                    .flex_none()
                                    .ml(px(1.0))
                                    .w(px(1.5))
                                    .h(px(size * 1.1))
                                    .when(caret, |d| d.bg(rgb(hue().text_strong))),
                            ),
                    )
                    .on_click(Self::act(cx, move |s| s.edit(name))),
            )
    }

    fn welcome_you(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let title = Self::welcome_title(
            "Your station",
            "For the logbook, your QSL cards and the satellites above you. It stays on your device. \
             No callsign yet? Leave it empty, you can listen to everything without one.",
        );
        let country = match self.callsign_words() {
            Some(words) => words,
            None if self.text(FIELDS[0]).trim().is_empty() => {
                "The waterfall shows it as soon as you type it".into()
            }
            None => "No country begins like this. You can keep it anyway".into(),
        };
        let place = match self.text(FIELDS[2]).trim() {
            "" => "Type it, or let the app find it from your address".to_string(),
            _ => self.position_words(),
        };
        let below = |text: String| {
            dim(text)
                .text_size(px(small()))
                .line_height(px((small() * 1.4).round()))
        };
        let [call, name, grid] = FIELDS;
        let who = panel()
            .p(px(either(16.0, 24.0)))
            .gap(px(16.0))
            .child(
                self.welcome_field("Callsign", call, "YOURCALL", 34.0, cx)
                    .child(below(country)),
            )
            .child(self.welcome_field("Your name", name, "As on your QSL cards", 17.0, cx))
            .child(
                self.welcome_field("Grid locator", grid, "JO40AB", 17.0, cx)
                    .child(below(place)),
            );
        let search = self.address_search(cx).pt(px(18.0));
        let map = (!phone()).then(|| self.place_map(either(220.0, 330.0), cx));
        let find = panel()
            .children(map)
            .child(search)
            .child(corners(14.0, hue().background, None));
        // Beside each other only where the map keeps a useful width.
        let content = match self.window.0 >= 1000.0 {
            true => div()
                .flex()
                .items_start()
                .gap(px(14.0))
                .child(who.w(px(400.0)))
                .child(find.flex_1().min_w_0()),
            false => column().gap(px(14.0)).child(who).child(find),
        };
        vec![title, content.into_any_element()]
    }

    fn welcome_modules(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let title = Self::welcome_title(
            "What do you want to do?",
            "Choose one or more. Your menu gets what belongs to it, and nothing you do not need.",
        );
        let (groups, wide) = match self.window.0 {
            w if phone() && w < 700.0 => (1, 1),
            w if w < 1000.0 => (2, 2),
            _ => (4, 3),
        };
        let tiles = GROUPS.iter().enumerate().map(|(i, group)| {
            tile(
                group.name,
                group.picture,
                group.about,
                self.welcome.has_picked(i),
            )
            .on_click(Self::act(cx, move |s| s.pick_group(i)))
        });
        let tiles: Vec<_> = tiles.collect();
        let modules = MODULES.iter().map(|module| {
            let on = self.is_on(module.switch);
            let color = if on {
                hue().text_strong
            } else {
                hue().text_faint
            };
            row()
                .id(module.switch)
                .h(px(66.0))
                .px(px(16.0))
                .gap(px(14.0))
                .rounded(px(12.0))
                .bg(rgb(hue().panel))
                .cursor_pointer()
                .child(icon(module.picture, 24.0, color))
                .child(two_lines(module.name, module.about).when(!on, |d| d.opacity(0.6)))
                .role(Role::Switch)
                .pressed(on)
                .named(module.name)
                .child(tick("on", on))
                .on_click(Self::act(cx, move |s| s.toggle(module.switch)))
        });
        let modules: Vec<_> = modules.collect();
        vec![
            title,
            columns(groups, tiles).into_any_element(),
            div()
                .flex_none()
                .pt(px(12.0))
                .child(bold("In your menu").text_color(rgb(hue().text_strong)))
                .child(
                    dim(format!(
                        "Listen, Search and Settings are always there. Change the rest later in Settings, {}.",
                        modules::PAGE
                    ))
                    .text_size(px(small())),
                )
                .into_any_element(),
            columns(wide, modules).into_any_element(),
        ]
    }

    fn welcome_radio(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let title = Self::welcome_title(
            "Which radio do you have?",
            "One is enough to begin with. The app can use up to four at the same time.",
        );
        let there = match self.radios.len() {
            0 => None,
            1 => Some("1 radio is connected already".to_string()),
            n => Some(format!("{n} radios are connected already")),
        };
        let sticks = self.sticks.iter().enumerate().map(|(i, stick)| {
            let address = stick.address.clone();
            row()
                .px(px(20.0))
                .py(px(12.0))
                .gap(px(16.0))
                .child(icon("radio", 28.0, hue().text_strong))
                .child(two_lines(stick.name.clone(), "Plugged into this computer"))
                .child(
                    large("connect stick", "Connect", true)
                        .id(("connect stick", i))
                        .on_click(Self::act(cx, move |s| {
                            s.end_welcome();
                            s.connect_address(&address);
                        })),
                )
        });
        let mut found: Vec<Div> = sticks.collect();
        if found.is_empty() && !crate::MOBILE {
            found.push(
                row()
                    .px(px(20.0))
                    .py(px(16.0))
                    .gap(px(16.0))
                    .child(icon("radio", 28.0, hue().text_faint))
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .child(bold("RTL-SDR stick").text_color(rgb(hue().text_strong)))
                            .child(dim("Plug it in, and it appears here.").text_size(px(small()))),
                    ),
            );
        }
        let network = match crate::MOBILE {
            true => "A stick on another computer, or a SpyServer.",
            false => "An rtl_tcp server or a SpyServer, by its address.",
        };
        let ways: [(&'static str, &'static str, &'static str, Deed); 4] = [
            ("Radio in the network", "net", network, |s| {
                s.dialog = Some(Dialog::Radios);
                s.tablet.wanted = Some(Sheet::AddRadio);
            }),
            (
                "Public radio",
                "listen",
                "Listen at once with a radio that somebody shares on the internet.",
                Self::show_shared,
            ),
            (
                "Transceiver",
                "tx",
                "Its sound is enough to receive with, and the app can control it.",
                |s| s.open_settings("Transceiver"),
            ),
            (
                "No radio yet",
                "wf",
                "Try everything with sample signals.",
                Self::play_sample,
            ),
        ];
        let ways: Vec<_> = ways
            .into_iter()
            .map(|(name, picture, about, run)| {
                tile(name, picture, about, false).on_click(Self::act(cx, move |s| {
                    s.end_welcome();
                    run(s);
                }))
            })
            .collect();
        let count = match self.window.0 {
            w if phone() && w < 700.0 => 1,
            w if w < 1000.0 => 2,
            _ => 4,
        };
        let help = "Show info buttons";
        let explain = row()
            .id(help)
            .px(px(20.0))
            .py(px(10.0))
            .gap(px(16.0))
            .cursor_pointer()
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .child(bold("New to all this?").text_color(rgb(hue().text_strong)))
                    .child(
                        dim("Puts a small i beside every control. It explains what that does.")
                            .text_size(px(small()))
                            .line_height(px((small() * 1.4).round())),
                    ),
            )
            .role(Role::Switch)
            .pressed(self.is_on(help))
            .named("New to all this?")
            .child(tick("on", self.is_on(help)))
            .on_click(Self::act(cx, move |s| s.toggle(help)));
        let reports = crate::report::built_in().map(|_| {
            dim(
                "Error reports are off. They are kept on this device; Settings, Error log shows them and has the switch \
                 to send them.",
            )
            .text_size(px(small()))
            .into_any_element()
        });
        let mut content = vec![title];
        content.extend(there.map(|t| dim(t).into_any_element()));
        if !found.is_empty() {
            content.push(panel().children(found).into_any_element());
        }
        content.push(columns(count, ways).into_any_element());
        content.push(panel().child(explain).into_any_element());
        content.extend(reports);
        content
    }
}
