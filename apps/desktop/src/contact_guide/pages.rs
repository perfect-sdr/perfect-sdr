// SPDX-License-Identifier: MPL-2.0

//! The pages of the contact guide, the same in its own window, on an iPad and on a phone. Only the room decides how they are laid out.

use gpui::{
    AnyElement, Context, Div, Role as Reads, SharedString, Stateful, div, px, relative, rgb,
};
use perfect_sdr_logbook::Activity;

use super::*;
use crate::theme::*;
use crate::themes::is_bright;
use crate::words::prelude::*;
use crate::words::raw;

/// Room for the list of pages at the left.
const LIST: f32 = 196.0;
/// Room for the cards at the right of the steps.
const SIDE: f32 = 280.0;
/// From here on the list of pages stands at the left, and from the second on the cards beside the steps.
const WITH_LIST: f32 = 640.0;
const WITH_SIDE: f32 = 900.0;

/// The color of what counts, readable on dark and on white.
fn green() -> u32 {
    if is_bright() { 0x1f7a33 } else { 0x7fd08a }
}

fn block() -> Div {
    column()
        .flex_none()
        .p(px(14.0))
        .gap(px(8.0))
        .rounded(px(10.0))
        .bg(rgb(hue().panel))
}

fn title(text: impl Into<SharedString>) -> Div {
    bold(text)
        .text_size(px(normal() + 1.0))
        .text_color(rgb(hue().text_strong))
}

/// Words that take as many lines as they need.
fn words(text: impl Into<SharedString>) -> Div {
    div().min_w_0().child(text.into())
}

fn soft(text: impl Into<SharedString>) -> Div {
    words(text).text_color(rgb(hue().text_soft))
}

impl Station {
    /// The whole guide in a room this wide.
    pub fn contact_guide_view(&mut self, width: f32, cx: &mut Context<Self>) -> Div {
        let listed = width >= WITH_LIST;
        let room = if listed { width - LIST } else { width };
        let content = self.guide_content(room, cx);
        let content = column()
            .id("contact guide")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(12.0))
            .pb(px(12.0))
            .gap(px(10.0))
            .children(content);
        let content = self.scrolls("contact guide", content, cx);
        let main = column()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(self.guide_head(room, cx))
            .child(content);
        let frame = if listed {
            row().items_stretch()
        } else {
            column()
        };
        let list = match listed {
            true => self.guide_list(cx).into_any_element(),
            false => self.guide_strip(cx).into_any_element(),
        };
        frame
            .flex_1()
            .min_w_0()
            .min_h_0()
            .bg(rgb(hue().background))
            .text_size(px(normal()))
            .line_height(relative(1.4))
            .child(list)
            .child(main)
    }

    fn guide_pages() -> impl Iterator<Item = (At, &'static str, &'static str)> {
        let kinds = KINDS.iter().enumerate();
        std::iter::once((At::Counts, COUNTS, "check"))
            .chain(kinds.map(|(i, k)| (At::Kind(i, 0), k.name, k.picture)))
            .chain([(At::Confirm, CONFIRM, "cloud")])
    }

    fn is_at_page(&self, at: At) -> bool {
        match (self.contact_guide.at, at) {
            (At::Kind(shown, _), At::Kind(kind, _)) => shown == kind,
            (shown, at) => shown == at,
        }
    }

    fn guide_list(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let entries = Self::guide_pages().flat_map(|(at, name, picture)| {
            let on = self.is_at_page(at);
            let above = match at {
                At::Kind(0, _) => Some("How to do it"),
                At::Confirm => Some("Afterwards"),
                _ => None,
            };
            let color = if on {
                hue().text_strong
            } else {
                hue().text_soft
            };
            let entry = row()
                .id(SharedString::from(format!("guide {name}")))
                .flex_none()
                .min_h(px(tap(34.0)))
                .px(px(10.0))
                .gap(px(10.0))
                .rounded(px(8.0))
                .cursor_pointer()
                .text_color(rgb(color))
                .when(on, |d| {
                    d.bg(rgb(hue().header)).font_weight(BOLD).pressed(true)
                })
                .when(!on, |d| d.hover(|d| d.bg(rgb(hue().button_hover))))
                .child(icon(picture, 17.0, color))
                .child(words(name).flex_1())
                .on_click(Self::act(cx, move |s| s.show_in_guide(at)));
            let above = above.map(|text| {
                dim(text)
                    .flex_none()
                    .px(px(10.0))
                    .pt(px(12.0))
                    .pb(px(4.0))
                    .text_size(px(small()))
                    .into_any_element()
            });
            above.into_iter().chain([entry.into_any_element()])
        });
        column()
            .id("guide pages")
            .flex_none()
            .w(px(LIST))
            .p(px(8.0))
            .gap(px(1.0))
            .overflow_y_scroll()
            .border_r_1()
            .border_color(rgb(hue().line))
            .children(entries.collect::<Vec<_>>())
    }

    /// The same where there is no room at the left.
    fn guide_strip(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let chips = Self::guide_pages().map(|(at, name, _)| {
            button(
                SharedString::from(format!("guide {name}")),
                name,
                self.is_at_page(at),
            )
            .flex_none()
            .px(px(14.0))
            .on_click(Self::act(cx, move |s| s.show_in_guide(at)))
        });
        row()
            .id("guide pages")
            .flex_none()
            .px(px(12.0))
            .py(px(8.0))
            .gap(px(8.0))
            .overflow_x_scroll()
            .children(chips.collect::<Vec<_>>())
    }

    fn guide_head(&self, room: f32, cx: &mut Context<Self>) -> Div {
        let (name, roles) = match self.contact_guide.at {
            At::Counts => (COUNTS, None),
            At::Confirm => (CONFIRM, None),
            At::Kind(kind, role) => (KINDS[kind].name, Some((kind, role))),
        };
        let roles = roles.filter(|(kind, _)| KINDS[*kind].roles.len() > 1);
        let roles = roles.map(|(kind, chosen)| {
            let all = KINDS[kind].roles.iter().enumerate();
            row().gap(px(6.0)).children(
                all.map(|(i, role)| {
                    button(role.name, role.name, i == chosen)
                        .px(px(13.0))
                        .on_click(Self::act(cx, move |s| s.show_in_guide(At::Kind(kind, i))))
                })
                .collect::<Vec<_>>(),
            )
        });
        let frame = if room >= 520.0 {
            row()
        } else {
            column().items_start()
        };
        frame
            .flex_none()
            .min_h(px(50.0))
            .px(px(14.0))
            .py(px(8.0))
            .gap(px(8.0))
            .child(
                bold(name)
                    .flex_1()
                    .min_w_0()
                    .text_size(px(normal() + 7.0))
                    .text_color(rgb(hue().text_strong)),
            )
            .children(roles)
    }

    fn guide_content(&self, room: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        match self.contact_guide.at {
            At::Counts => self.guide_counts(room, cx),
            At::Confirm => self.guide_confirm(room, cx),
            At::Kind(kind, role) => {
                let role = &KINDS[kind].roles[role];
                let steps = self.guide_steps(role, room);
                let side = self.guide_side(role);
                if room + LIST < WITH_SIDE {
                    return std::iter::once(steps.into_any_element())
                        .chain(side.into_iter().map(IntoElement::into_any_element))
                        .collect();
                }
                let both = row()
                    .flex_none()
                    .items_start()
                    .gap(px(10.0))
                    .child(steps.flex_1().min_w_0())
                    .child(
                        column()
                            .flex_none()
                            .w(px(SIDE))
                            .gap(px(10.0))
                            .children(side),
                    );
                vec![both.into_any_element()]
            }
        }
    }

    /// An explanation, in which only what stands for the other station and the reports is not translated.
    fn guide_text(&self, text: &str) -> String {
        let mut text = text.to_string();
        for part in ["{them}", "{their_grid}", "{sent}", "{received}"] {
            if text.contains(part) {
                text = text.replace(part, &raw(self.guide_words(self.contact_guide.at, part)));
            }
        }
        text
    }

    fn guide_steps(&self, role: &super::Role, room: f32) -> Div {
        let beside = room >= 520.0;
        let at = self.contact_guide.at;
        let now = self.guide_now(at);
        let steps = role.steps.iter().enumerate().flat_map(|(i, step)| {
            let is_now = now == Some(i);
            let says = match step.who {
                Who::First => step.says.to_string(),
                _ => raw(self.guide_words(at, step.says)).to_string(),
            };
            let who = match step.who {
                Who::You => bold(step.who.label()).text_color(rgb(hue().text_strong)),
                _ => dim(step.who.label()),
            };
            let who = column()
                .child(who)
                .children(is_now.then(|| bold("Now").text_color(rgb(green()))));
            let otherwise = (!step.otherwise.is_empty()).then(|| {
                row()
                    .items_start()
                    .gap(px(7.0))
                    .child(icon("after", 12.0, hue().text_dim).mt(px(4.0)))
                    .child(soft(step.otherwise).flex_1())
            });
            let what = column()
                .flex_1()
                .min_w_0()
                .gap(px(3.0))
                .child(
                    words(says)
                        .font_weight(BOLD)
                        .text_size(px(normal() + 2.0))
                        .text_color(rgb(hue().text_strong)),
                )
                .child(soft(self.guide_text(step.means)))
                .children(otherwise);
            let frame = if beside {
                row().items_start().gap(px(10.0))
            } else {
                column().gap(px(2.0))
            };
            let one = frame
                .flex_none()
                .when(is_now, |d| d.rounded(px(8.0)).bg(rgb(hue().row_selected)))
                // What is over steps back.
                .when(now.is_some_and(|now| i < now), |d| d.opacity(0.6))
                .px(px(12.0))
                .py(px(9.0))
                .child(who.flex_none().w(px(88.0)).when(beside, |d| d.pt(px(2.0))))
                // Below each other it takes its own height.
                .child(what.when(!beside, |d| d.flex_none().w_full()));
            let counts = step.counts.then(|| {
                let edge = || div().flex_1().h(px(1.0)).bg(rgb(green())).opacity(0.5);
                row()
                    .flex_none()
                    .px(px(12.0))
                    .py(px(4.0))
                    .gap(px(12.0))
                    .text_color(rgb(green()))
                    .child(edge())
                    .child(
                        words("The contact counts from here on. Write it into the log.")
                            .text_center()
                            .when(!beside, |d| d.max_w(relative(0.8))),
                    )
                    .child(edge())
            });
            std::iter::once(one).chain(counts)
        });
        column()
            .flex_none()
            .p(px(6.0))
            .rounded(px(10.0))
            .bg(rgb(hue().panel))
            .children(steps.collect::<Vec<_>>())
    }

    fn guide_side(&self, role: &super::Role) -> Vec<Div> {
        let needs = NEEDS.map(|(what, how)| {
            column()
                .child(words(what))
                .child(soft(how).text_size(px(small())))
        });
        let needs = block().child(title("For it to count")).children(needs);
        let goal = role
            .goal
            .map(|(activity, needed)| self.guide_goal(activity, needed));
        let know = block()
            .child(title("Good to know"))
            .children(role.know.iter().map(|k| words(*k)));
        let after = role
            .after
            .iter()
            .map(|(what, how)| column().child(bold(*what)).child(soft(*how)));
        let after = block().child(title("After the contact")).children(after);
        goal.into_iter().chain([needs, know, after]).collect()
    }

    /// How many contacts of today the park or the summit already has.
    fn guide_goal(&self, activity: Activity, needed: usize) -> Div {
        let progress = self.guide_progress(activity, needed);
        let done = progress.done >= needed;
        let bars = (0..needed).map(|i| {
            let color = if i < progress.done {
                green()
            } else {
                hue().button
            };
            div().flex_1().h(px(10.0)).rounded(px(3.0)).bg(rgb(color))
        });
        let count = format!("{} of {needed} today (UTC)", progress.done);
        let about = match (activity, progress.reference.is_empty()) {
            (Activity::Sota, true) => {
                "Counts by itself from the log, once a contact has the summit you are on."
            }
            (_, true) => "Counts by itself from the log, once a contact has the park you are in.",
            _ => "Counted from your log.",
        };
        let name = match progress.reference.is_empty() {
            true => title(match activity {
                Activity::Sota => "Your summit",
                _ => "Your park",
            }),
            false => title(raw(&progress.reference)),
        };
        block()
            .child(name)
            .child(
                row()
                    .id("guide progress")
                    .part(Reads::Image, count.clone())
                    .gap(px(4.0))
                    .children(bars.collect::<Vec<_>>()),
            )
            .child(bold(count).when(done, |d| d.text_color(rgb(green()))))
            .child(soft(about).text_size(px(small())))
    }

    fn guide_counts(&self, room: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let wide = room >= 620.0;
        let contact = block()
            .child(title("QSO: the contact itself"))
            .child(words(
                "You heard each other, gave reports, and both said that they got them. It counts from that moment on.",
            ))
            .children(NEEDS.map(|(what, how)| {
                row()
                    .items_start()
                    .gap(px(8.0))
                    .child(icon("check", 14.0, green()).mt(px(3.0)))
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .child(words(what))
                            .child(soft(how).text_size(px(small()))),
                    )
            }));
        let proof = block()
            .child(title("QSL: the confirmation"))
            .child(words(
                "Proof for awards that the contact took place: LoTW or a card. The contact counts without it too.",
            ))
            .child(words(
                "A contact is no QSL yet, and you do not need one to write it into your log.",
            ));
        let both = match wide {
            true => row()
                .flex_none()
                .items_stretch()
                .gap(px(10.0))
                .child(contact.flex_1().min_w_0())
                .child(proof.flex_1().min_w_0()),
            false => column()
                .flex_none()
                .gap(px(10.0))
                .child(contact)
                .child(proof),
        };
        let names = [
            "What you do",
            "Contact?",
            "From when",
            "For points and awards",
        ];
        let head = wide.then(|| {
            Self::guide_row(names.map(|n| dim(n).text_size(px(small()))), true).into_any_element()
        });
        let lines = LINES.iter().enumerate().map(|(i, line)| {
            let is = match line.is_contact {
                true => row()
                    .gap(px(6.0))
                    .text_color(rgb(green()))
                    .child(icon("check", 14.0, green()))
                    .child("Yes"),
                false => row()
                    .gap(px(6.0))
                    .child(icon("close", 13.0, hue().text_dim))
                    .child("No"),
            };
            let cells = [
                bold(line.what).min_w_0().text_color(rgb(hue().text_strong)),
                is,
                words(line.when),
                soft(line.points),
            ];
            let shown = Self::guide_row(cells, wide);
            let Some(at) = line.leads.and_then(|(name, role)| At::named(name, role)) else {
                return shown.into_any_element();
            };
            shown
                .id(("counts", i))
                .cursor_pointer()
                .hover(|d| d.bg(rgb(hue().button_hover)))
                .named(line.what)
                .on_click(Self::act(cx, move |s| s.show_in_guide(at)))
                .into_any_element()
        });
        let table = block()
            .gap(px(0.0))
            .py(px(6.0))
            .children(head)
            .children(lines.collect::<Vec<_>>());
        vec![both.into_any_element(), table.into_any_element()]
    }

    /// A line of a table with four columns, or everything below each other.
    fn guide_row(cells: [Div; 4], wide: bool) -> Div {
        let frame = match wide {
            true => row().gap(px(12.0)).min_h(px(38.0)),
            false => column().gap(px(1.0)),
        };
        let parts = [1.2, 0.6, 1.7, 1.7];
        let cells = cells.into_iter().zip(parts).map(|(cell, part)| match wide {
            true => cell.flex_basis(px(0.0)).flex_grow(part).min_w_0(),
            false => cell,
        });
        frame
            .flex_none()
            .py(px(6.0))
            .border_b_1()
            .border_color(rgb(hue().line))
            .children(cells.collect::<Vec<_>>())
    }

    fn guide_confirm(&self, room: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let wide = room >= 620.0;
        let steps = TO_CONFIRM.iter().enumerate().map(|(i, step)| {
            row()
                .items_start()
                .gap(px(10.0))
                .child(
                    bold(raw((i + 1).to_string()))
                        .flex_none()
                        .w(px(14.0))
                        .text_color(rgb(hue().text_strong)),
                )
                .child(words(*step).flex_1())
        });
        let online = button("guide online logs", "Online logs", false)
            .on_click(Self::act(cx, |s| s.show(Screen::Online)));
        let steps = block()
            .child(title("What to do"))
            .children(steps)
            .child(row().child(online));
        let waiting = block()
            .child(title("Nothing comes?"))
            .child(words(
                "That is normal: many never upload, others only after months. The contact counts all the same.",
            ))
            .child(words(
                "For a rare station, see on its page at QRZ.com how it confirms: LoTW, a card through the bureau, or a direct letter.",
            ));
        let ways = WAYS.iter().map(|(way, dxcc, about)| {
            let mark = if *dxcc { "check" } else { "close" };
            let color = if *dxcc { green() } else { hue().text_dim };
            row()
                .flex_none()
                .items_start()
                .gap(px(10.0))
                .child(icon(mark, 14.0, color).mt(px(3.0)))
                .child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .child(bold(*way))
                        .child(soft(if *dxcc {
                            "Counts for DXCC"
                        } else {
                            "Does not count for DXCC"
                        }))
                        .child(words(*about)),
                )
        });
        let ways = block()
            .child(title("What counts as a confirmation"))
            .children(ways);
        let both = match wide {
            true => row()
                .flex_none()
                .items_stretch()
                .gap(px(10.0))
                .child(steps.flex_1().min_w_0())
                .child(waiting.flex_1().min_w_0()),
            false => column()
                .flex_none()
                .gap(px(10.0))
                .child(steps)
                .child(waiting),
        };
        vec![both.into_any_element(), ways.into_any_element()]
    }
}
