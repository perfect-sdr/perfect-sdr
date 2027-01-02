// SPDX-License-Identifier: MPL-2.0

//! One page of the settings as lines that are large enough for a finger. What is on it is the same as everywhere.

use gpui::{AnyElement, Context, Div, SharedString, div, px, rgb};

use super::kit::*;
use crate::dialogs::{Item, items};
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;

/// A page with so many headings is a list of its subjects first.
const SUBJECTS: usize = 3;

/// The subject of the lines that stand above the first heading of a long page.
const GENERAL: &str = "General";

/// A page with fewer lines is read in one go.
const LONG: usize = 20;

/// More choices than these get a page of their own, one in each line.
const FEW: usize = 8;

/// From so many choices on they are offered in families, if they have any.
const MANY: usize = 16;

/// Where somebody is inside one page of the settings. A small screen shows one thing at a time.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Inside {
    /// The heading whose lines are open.
    pub subject: Option<&'static str>,
    /// The option whose choices are open: its label and its key.
    pub choice: Option<(&'static str, &'static str)>,
    /// The family of choices that is open.
    pub family: Option<&'static str>,
}

/// What choices that belong together have in common. A mode of Digital knows its family, everything else is taken by
/// the letters it begins with.
pub fn family(key: &str, choice: &'static str) -> &'static str {
    if key == crate::digital::MODE {
        return crate::digital::family_of(choice);
    }
    let end = choice.find(|c: char| !c.is_alphabetic());
    match end {
        Some(0) | None => choice,
        Some(end) => &choice[..end],
    }
}

/// The families of these choices in their order, or nothing where families would not make the list shorter.
pub fn families(key: &str, all: &[&'static str]) -> Vec<&'static str> {
    let mut found: Vec<&'static str> = Vec::new();
    for choice in all {
        let family = family(key, choice);
        if !found.contains(&family) {
            found.push(family);
        }
    }
    match all.len() >= MANY && found.len() >= 3 && found.len() * 2 <= all.len() {
        true => found,
        false => Vec::new(),
    }
}

impl Station {
    /// The name above the page of the settings that is open.
    pub fn setting_title(&self) -> &'static str {
        let inside = self.phone.inside;
        let choice = inside.choice.map(|c| c.0);
        inside
            .family
            .or(choice)
            .or(inside.subject)
            .unwrap_or(self.page)
    }

    /// One step back inside the settings. Leaves them from their first page.
    pub fn leave_setting(&mut self) {
        let inside = &mut self.phone.inside;
        if inside.family.take().is_some() {
            return;
        }
        if inside.choice.take().is_some() || inside.subject.take().is_some() {
            return;
        }
        self.close_dialog();
    }

    /// The lines of the page split where a heading stands. The first part has none.
    fn subjects(
        all: Vec<(&'static str, Item)>,
    ) -> Vec<(Option<&'static str>, Vec<(&'static str, Item)>)> {
        let mut parts = vec![(None, Vec::new())];
        for (name, item) in all {
            match item {
                Item::Heading => parts.push((Some(name), Vec::new())),
                item => parts.last_mut().expect("never empty").1.push((name, item)),
            }
        }
        parts
    }

    /// The page that is opened where a larger screen has the window with the settings.
    pub fn setting_page(&self, cx: &mut Context<Self>) -> Div {
        let way = self.way(self.page);
        let inside = self.phone.inside;
        let mut parts = Self::subjects(items(self.page, way));
        let all = items(self.page, way);
        // A page that leads through steps keeps them together, and a short one needs no list.
        let steps = |item: &Item| matches!(item, Item::Stations | Item::Ways | Item::Steps);
        let listed =
            parts.len() > SUBJECTS && all.len() >= LONG && !all.iter().any(|i| steps(&i.1));
        // What stands above the first heading is a subject too, but for the first line and a long choice: those are
        // what such a page is opened for.
        if listed && parts[0].1.len() > FEW / 2 {
            let (mut top, mut rest) = (Vec::new(), Vec::new());
            for (place, (name, item)) in std::mem::take(&mut parts[0].1).into_iter().enumerate() {
                let long = matches!(item, Item::Options) && Self::entries(name).len() > FEW;
                match place == 0 || long {
                    true => top.push((name, item)),
                    false => rest.push((name, item)),
                }
            }
            parts[0].1 = top;
            parts.insert(1, (Some(GENERAL), rest));
        }
        let mut content = Vec::new();
        if let Some((_, key)) = inside.choice {
            content = self.choice_lines(key, cx);
        } else if !listed {
            content = self.setting_lines(items(self.page, way), cx);
        } else if let Some(subject) = inside.subject {
            let open = parts.into_iter().find(|p| p.0 == Some(subject));
            content = self.setting_lines(open.map(|p| p.1).unwrap_or_default(), cx);
        } else {
            for (subject, lines) in parts {
                let Some(subject) = subject else {
                    content.extend(self.setting_lines(lines, cx));
                    continue;
                };
                if lines.is_empty() {
                    continue;
                }
                content.push(
                    entry(subject)
                        .min_h(px(60.0))
                        .child(div().flex_1().min_w_0().child(subject))
                        .child(more(""))
                        .on_click(Self::act(cx, move |s| {
                            s.phone.inside.subject = Some(subject);
                            s.scroll_up(s.page);
                        }))
                        .into_any_element(),
                );
            }
        }
        let note = self.setting_note();
        if !note.is_empty() && inside == Inside::default() {
            content.push(remark(note).into_any_element());
        }
        column()
            .flex_1()
            .min_h_0()
            .children(self.caution(cx))
            .child(self.rolls(self.page, div(), content, cx))
    }

    pub(super) fn setting_lines(
        &self,
        items: Vec<(&'static str, Item)>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut content: Vec<AnyElement> = Vec::new();
        for (name, item) in items {
            match item {
                Item::Heading => content.push(caption(name).into_any_element()),
                Item::Text(empty) => {
                    content.push(self.typing_line(name, name, empty, cx).into_any_element())
                }
                Item::Check => content.push(self.switch_line(name, name, cx)),
                Item::Options => {
                    let key = match name {
                        "Waterfall colors" => "Colors",
                        name => name,
                    };
                    // A wall of choices is a page of its own inside the settings.
                    let many = Self::entries(key).len() > FEW;
                    let inside = self.dialog == Some(Dialog::Settings);
                    content.push(match many && inside {
                        true => entry(SharedString::from(format!("choose {key}")))
                            .min_h(px(60.0))
                            .child(div().flex_1().min_w_0().child(self.label(name, key, cx)))
                            .child(more(self.option(key)))
                            .on_click(Self::act(cx, move |s| {
                                s.phone.inside.choice = Some((name, key));
                                s.scroll_up(s.page);
                            }))
                            .into_any_element(),
                        false => self.option_line(name, key, cx),
                    });
                }
                Item::Slide(slider) => {
                    let value = self.slider_words(slider);
                    content.push(
                        column()
                            .flex_none()
                            .px(px(SIDES))
                            .pt(px(12.0))
                            .pb(px(4.0))
                            .child(
                                row()
                                    .child(self.label(name, name, cx).flex_1())
                                    .child(dim(value).flex_none()),
                            )
                            .child(row().h(px(HIGH)).child(self.slider(slider, cx)))
                            .into_any_element(),
                    );
                }
                Item::Fact(text) => content.push(
                    entry(name)
                        .cursor_default()
                        .child(two_lines(name, text))
                        .into_any_element(),
                ),
                Item::Info(text) => content.push(self.fact_line(name, name, text, cx)),
                Item::State(words, deed) => {
                    let deed = deed(self);
                    content.push(
                        entry(name)
                            .cursor_default()
                            .child(
                                column()
                                    .flex_1()
                                    .min_w_0()
                                    .py(px(9.0))
                                    .gap(px(1.0))
                                    .child(self.label(name, name, cx))
                                    .children(
                                        Some(words(self))
                                            .filter(|w| !w.is_empty())
                                            .map(|w| dim(w).text_size(px(14.0))),
                                    ),
                            )
                            .children(deed.map(|(label, run)| {
                                chip(SharedString::from(format!("{name} {label}")), label, false)
                                    .named(format!("{name}, {label}"))
                                    .on_click(Self::act(cx, run))
                            }))
                            .into_any_element(),
                    );
                }
                Item::Own(draw) => {
                    content.push(caption(name).into_any_element());
                    content.push(
                        div()
                            .flex_none()
                            .px(px(SIDES))
                            .py(px(8.0))
                            .child(draw(self, cx))
                            .into_any_element(),
                    );
                }
                Item::Devices => {
                    content.push(caption(name).into_any_element());
                    let chosen = self.text(name).to_string();
                    let all = self.device_choices(name).into_iter().enumerate();
                    content.extend(all.map(|(i, (id, label))| {
                        Self::tick_line((name, i), label, "", id == chosen)
                            .on_click(Self::act(cx, move |s| s.choose_device(name, id.clone())))
                            .into_any_element()
                    }));
                }
                Item::Ports(empty) => {
                    content.push(caption(name).into_any_element());
                    content.push(
                        div()
                            .flex_none()
                            .px(px(SIDES))
                            .py(px(8.0))
                            .child(self.port_list(name, empty, cx))
                            .into_any_element(),
                    );
                }
                Item::Callsigns => {
                    content.push(caption(name).into_any_element());
                    content.push(
                        div()
                            .flex_none()
                            .px(px(SIDES))
                            .py(px(8.0))
                            .child(self.callsign_list(cx))
                            .into_any_element(),
                    );
                }
                Item::Stations | Item::Ways | Item::Steps => {
                    let part = match item {
                        Item::Stations => self.station_list(cx),
                        Item::Ways => self.way_list(cx),
                        _ => self.way_steps(),
                    };
                    content.push(
                        div()
                            .flex_none()
                            .px(px(SIDES))
                            .py(px(8.0))
                            .child(part)
                            .into_any_element(),
                    );
                }
                Item::Callbooks | Item::CallbookTest => {
                    content.push(caption(name).into_any_element());
                    let list = match item {
                        Item::Callbooks => self.callbook_list(cx),
                        _ => self.callbook_test(cx),
                    };
                    let list = div().flex_none().px(px(SIDES)).py(px(8.0)).child(list);
                    content.push(list.into_any_element());
                }
                Item::Part(part) => {
                    content.push(caption(name).into_any_element());
                    let part = div()
                        .flex_none()
                        .px(px(SIDES))
                        .py(px(8.0))
                        .child(part(self, cx));
                    content.push(part.into_any_element());
                }
                Item::Bands => content.push(
                    div()
                        .flex_none()
                        .px(px(SIDES))
                        .py(px(8.0))
                        .child(self.band_layouts(cx))
                        .into_any_element(),
                ),
                Item::Corrections => content.extend(self.correction_lines(cx)),
                Item::Keyer => {
                    content.push(caption(name).into_any_element());
                    content.push(
                        div()
                            .flex_none()
                            .px(px(SIDES))
                            .py(px(8.0))
                            .child(self.keyer_panel(cx))
                            .into_any_element(),
                    );
                }
                Item::Ramp => content.push(
                    column()
                        .flex_none()
                        .px(px(SIDES))
                        .py(px(12.0))
                        .gap(px(8.0))
                        .child(self.label(name, name, cx))
                        .child(self.ramp_editor(cx))
                        .into_any_element(),
                ),
                Item::Level(meter) => content.push(
                    column()
                        .flex_none()
                        .px(px(SIDES))
                        .py(px(12.0))
                        .gap(px(8.0))
                        .child(self.label(name, name, cx))
                        .child(meter(self))
                        .into_any_element(),
                ),
            }
        }
        content
    }

    /// The choices of one option, one in each line. Many of them come in families first.
    fn choice_lines(&self, key: &'static str, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let all = Self::entries(key);
        let chosen = self.option(key);
        let groups = families(key, &all);
        let line = |choice: &'static str, cx: &mut Context<Self>| {
            entry(choice)
                .min_h(px(56.0))
                .child(div().flex_1().min_w_0().child(choice))
                .children((choice == chosen).then(|| icon("check", 20.0, hue().text_strong)))
                .pressed(choice == chosen)
                .on_click(Self::act(cx, move |s| {
                    s.set_option(key, choice);
                    s.phone.inside.choice = None;
                    s.phone.inside.family = None;
                }))
                .into_any_element()
        };
        let open = self.phone.inside.family;
        if groups.is_empty() || open.is_some() {
            let shown = all
                .into_iter()
                .filter(|c| open.is_none_or(|f| family(key, c) == f));
            return shown.map(|c| line(c, cx)).collect();
        }
        let mut content = vec![caption("Chosen").into_any_element()];
        if let Some(now) = all.iter().copied().find(|c| *c == chosen) {
            content.push(line(now, cx));
        }
        content.push(caption("All").into_any_element());
        for group in groups {
            let members: Vec<_> = all
                .iter()
                .copied()
                .filter(|c| family(key, c) == group)
                .collect();
            // A family of one is the choice itself.
            if let [only] = members[..] {
                if only != chosen {
                    content.push(line(only, cx));
                }
                continue;
            }
            content.push(
                entry(SharedString::from(format!("family {group}")))
                    .min_h(px(56.0))
                    .child(div().flex_1().min_w_0().child(group))
                    .child(more(members.len().to_string()))
                    .on_click(Self::act(cx, move |s| {
                        s.phone.inside.family = Some(group);
                        s.scroll_up(s.page);
                    }))
                    .into_any_element(),
            );
        }
        content
    }

    /// How far off each radio is, with a line of buttons below it.
    fn correction_lines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut lines = vec![caption("Correction").into_any_element()];
        let real = self.radios.iter().filter(|r| r.is_real());
        lines.extend(real.map(|radio| {
            let device = radio.device;
            let now = self.correction(device);
            let steps = [
                ("\u{2212}1", -1.0),
                ("\u{2212}0.1", -0.1),
                ("0", -now),
                ("+0.1", 0.1),
                ("+1", 1.0),
            ];
            let steps = steps.map(|(name, by)| {
                chip((name, device), name, false)
                    .on_click(Self::act(cx, move |s| s.set_correction(device, now + by)))
            });
            column()
                .flex_none()
                .pt(px(8.0))
                .border_b_1()
                .border_color(rgb(hue().line))
                .child(
                    row()
                        .px(px(SIDES))
                        .gap(px(12.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(self.radio_title(radio)),
                        )
                        .child(bold(format!("{now:.1} ppm")).flex_none()),
                )
                .child(chip_grid(steps.into(), 5))
                .into_any_element()
        }));
        if lines.len() == 1 {
            lines.push(remark("Connect a real radio first").into_any_element());
        }
        lines
    }
}
