// SPDX-License-Identifier: MPL-2.0

//! The callbooks on their page of the settings: which ones are used and in which order, their accounts, and the test.

use gpui::{AnyElement, Context, Div, Stateful, div, px, rgb};

use super::ask::Source;
use super::{QRZ, TEST, WAY};
use crate::records::FileWish;
use crate::station::Station;
use crate::theme::*;
use crate::words::prelude::*;
use crate::words::raw;

/// Lines of an answer that are shown. The whole of it can be copied.
const LINES: usize = 80;

/// The part that is above and below everything: a name with a sentence.
fn both(name: impl Into<gpui::SharedString>, about: impl Into<gpui::SharedString>) -> Div {
    column()
        .flex_1()
        .min_w_0()
        .child(bold(name).truncate())
        .child(dim(about).text_size(px(small())))
}

fn step(id: (&'static str, usize), picture: &'static str) -> Stateful<Div> {
    button(id, "", false)
        .flex_none()
        .min_w(px(tap(30.0)))
        .px(px(0.0))
        .child(icon(picture, 16.0, hue().text))
}

impl Station {
    /// All callbooks in their order. What the one that was clicked needs is below it.
    pub fn callbook_list(&self, cx: &mut Context<Self>) -> Div {
        let open = self.open_source();
        let beside = !phone() && self.window.0 >= 1250.0;
        let listed = self.sources_listed();
        let count = listed.iter().filter(|s| s.1).count();
        let mut lines: Vec<AnyElement> = Vec::new();
        for (i, (source, on)) in listed.into_iter().enumerate() {
            let label = source.label();
            let state = match on {
                true => self.callbook_state(source),
                false => "Off".into(),
            };
            let steps = on.then(|| {
                row()
                    .flex_none()
                    .gap(px(4.0))
                    .children((i > 0).then(|| {
                        step(("callbook up", i), "raise")
                            .named(format!("Move up, {label}"))
                            .on_click(Self::act(cx, move |s| s.move_source(source, true)))
                    }))
                    .children((i + 1 < count).then(|| {
                        step(("callbook down", i), "lower")
                            .named(format!("Move down, {label}"))
                            .on_click(Self::act(cx, move |s| s.move_source(source, false)))
                    }))
            });
            let line = row()
                .id(("callbook", i))
                .w_full()
                .min_h(px(tap(44.0)))
                .px(px(10.0))
                .py(px(5.0))
                .gap(px(10.0))
                .rounded(px(9.0))
                .cursor_pointer()
                .bg(rgb(match source == open {
                    true => hue().button_lit,
                    false => hue().button,
                }))
                .pressed(source == open)
                .child(
                    checkbox(("use callbook", i), on)
                        .named(format!("Use {label}"))
                        .on_click(Self::act(cx, move |s| s.switch_source(source))),
                )
                .child(both(label, state))
                .children(steps)
                .on_click(Self::act(cx, move |s| s.open_callbook(source)));
            lines.push(line.into_any_element());
            if source == open && !beside {
                lines.push(self.callbook_details(source, cx).into_any_element());
            }
        }
        lines.push(
            row()
                .px(px(10.0))
                .py(px(5.0))
                .child(both(
                    "Country file",
                    "Always the last. It knows country, zones and continent of every callsign.",
                ))
                .into_any_element(),
        );
        let list = column().gap(px(6.0)).children(lines);
        if !beside {
            return list.w_full();
        }
        // With room for both, nothing opens between the lines: the chosen callbook stands beside the list.
        row()
            .w_full()
            .items_start()
            .gap(px(14.0))
            .child(list.flex_none().w(px(330.0)))
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .gap(px(6.0))
                    .child(bold(open.label()))
                    .child(self.callbook_details(open, cx)),
            )
    }

    /// Below a callbook that was clicked: what it is, its account, and its file.
    pub(crate) fn callbook_details(&self, source: Source, cx: &mut Context<Self>) -> Div {
        let (user, secret) = source.fields();
        let named = |name: &'static str, field: AnyElement| {
            column()
                .flex_1()
                .min_w(px(180.0))
                .gap(px(2.0))
                .child(dim(name).text_size(px(small())))
                .child(field)
        };
        let user = user.map(|name| named(name, self.field(name, "", cx).into_any_element()));
        let secret = secret.map(|name| {
            let seen = self.lookup.seen.contains(name);
            let eye = button(
                ("show secret", source as usize),
                if seen { "Hide" } else { "Show" },
                seen,
            )
            .flex_none()
            .named(match seen {
                true => format!("Hide {name}"),
                false => format!("Show {name}"),
            })
            .on_click(Self::act(cx, move |s| s.show_secret(name)));
            let field = row()
                .gap(px(6.0))
                .child(div().flex_1().min_w_0().child(self.field(name, "", cx)))
                .child(eye);
            named(name, field.into_any_element())
        });
        let fields: Vec<_> = user.into_iter().chain(secret).collect();
        let mut buttons = Vec::new();
        if let Some(home) = source.home() {
            let label = format!(
                "Open {}",
                home.trim_start_matches("https://")
                    .trim_start_matches("www.")
            );
            buttons.push(
                button("callbook home", label, false).on_click(Self::act(cx, move |s| {
                    s.open_person_link(home);
                })),
            );
        }
        let loading = self.is_loading_callbook(source);
        match source {
            Source::Own => buttons.push(button("callbook file", "Choose file", false).on_click(
                Self::act(cx, |s| {
                    s.file_wish = Some(FileWish::Callbook);
                }),
            )),
            Source::Canada | Source::Usa => {
                let label = match (loading, self.has_callbook_file(source)) {
                    (true, _) => "Stop",
                    (_, true) => "Load the newest",
                    _ => "Load",
                };
                buttons.push(button("callbook file", label, false).on_click(Self::act(
                    cx,
                    move |s| {
                        if let Err(e) = s.load_callbook(source) {
                            s.say(e);
                        }
                    },
                )));
            }
            _ => {}
        }
        if source.is_file() && self.has_callbook_file(source) && !loading {
            buttons.push(
                button("forget callbook", "Delete from this device", false)
                    .on_click(Self::act(cx, move |s| s.forget_callbook(source))),
            );
        }
        column()
            .w_full()
            .px(px(10.0))
            .pb(px(8.0))
            .gap(px(8.0))
            .child(div().text_color(rgb(hue().text_soft)).child(source.about()))
            .children((!fields.is_empty()).then(|| {
                row()
                    .items_start()
                    .flex_wrap()
                    .gap(px(10.0))
                    .children(fields)
            }))
            .children((!buttons.is_empty()).then(|| {
                let buttons = buttons.into_iter().map(Stateful::flex_none);
                row().flex_wrap().gap(px(6.0)).children(buttons)
            }))
    }

    /// Shows what a callbook needs. The old choice of a service follows, for whoever asks for it.
    pub fn open_callbook(&mut self, source: Source) {
        self.options.insert(super::OPEN, source.label());
        self.show_callbook_beside(crate::log_parts::Beside::Callbook);
    }

    /// The place to see what each callbook answers for any callsign.
    pub fn callbook_test(&self, cx: &mut Context<Self>) -> Div {
        let waits = self.lookup.asking.as_ref().is_some_and(|a| a.test);
        let ask = button("try callbooks", if waits { "Asking" } else { "Try" }, false)
            .flex_none()
            .on_click(Self::act(cx, Self::try_callbook));
        let head = row()
            .gap(px(8.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(self.field(TEST, "Your own if it is empty", cx)),
            )
            .child(ask);
        let mut all = vec![head.into_any_element()];
        let Some((call, answers)) = &self.lookup.test else {
            return column().w_full().child(all.remove(0));
        };
        all.push(bold(raw(call)).into_any_element());
        for (i, tested) in answers.iter().enumerate() {
            let source = tested.source;
            let open = self.lookup.raw_of == Some(source);
            let line = row()
                .w_full()
                .min_h(px(tap(34.0)))
                .gap(px(8.0))
                .child(both(source.label(), tested.words.clone()))
                .children((!tested.raw.is_empty()).then(|| {
                    let label = if open {
                        "Hide the answer"
                    } else {
                        "Show the answer"
                    };
                    button(("raw answer", i), label, open)
                        .flex_none()
                        .named(format!("{label}, {}", source.label()))
                        .on_click(Self::act(cx, move |s| {
                            let was = s.lookup.raw_of == Some(source);
                            s.lookup.raw_of = (!was).then_some(source);
                        }))
                }));
            all.push(line.into_any_element());
            if open {
                all.push(self.raw_answer(&tested.raw, cx).into_any_element());
            }
        }
        column().w_full().gap(px(6.0)).children(all)
    }

    fn raw_answer(&self, text: &str, cx: &mut Context<Self>) -> Div {
        let lines = text.lines().map(str::trim_end).filter(|l| !l.is_empty());
        let shown: Vec<_> = lines.clone().take(LINES).collect();
        let more = lines.count() > LINES;
        // Some answer in one line, which would be cut off at the edge.
        let shown = shown.into_iter().map(|l| div().w_full().child(raw(l)));
        let whole = text.to_string();
        let copy = button("copy answer", "Copy the answer", false)
            .flex_none()
            .on_click(Self::act(cx, move |s| s.copy = Some(whole.clone())));
        column()
            .w_full()
            .p(px(9.0))
            .gap(px(6.0))
            .rounded(px(theme().radius))
            .bg(rgb(hue().section))
            .child(
                column()
                    .w_full()
                    .text_size(px(small()))
                    .text_color(rgb(hue().text_soft))
                    .children(shown)
                    .children(more.then(|| dim("The rest is in the copy."))),
            )
            .child(row().child(copy))
    }

    /// Whether a text is only shown as dots, unless the person wants to see it.
    pub fn hides(&self, name: &str) -> bool {
        crate::station::is_secret(name) && !self.lookup.seen.contains(name)
    }

    /// The choice from before there was an order starts a new order.
    pub fn choose_old_service(&mut self) {
        self.texts.insert(super::ORDER, String::new());
        let source = match self.option(WAY) {
            QRZ => Source::Qrz,
            _ => Source::HamQth,
        };
        self.open_callbook(source);
    }
}
