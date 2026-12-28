// SPDX-License-Identifier: MPL-2.0

//! All awards in their order, own ones, and the form for them. Also the credits of one contact.

use gpui::{AnyElement, Context, Div, div, px, rgb};

use super::*;
use crate::award_marks::{Credit, FIND, Mark};
use crate::own_awards::{FIELDS, FILE, FORMAT, Field, Input, ROW_FIELDS, Source, choice_words};
use crate::words::prelude::*;

impl Station {
    pub(super) fn own_awards_list(&self, cx: &mut Context<Self>) -> Div {
        let buttons = wrap([
            chip("new award", "New award", false)
                .on_click(Self::act(cx, |s| s.open_award_form(None))),
            chip("import award", "Import", false).on_click(Self::import_awards_now(cx)),
            chip("award folder", "Open folder", false).on_click(Self::show_award_folder(cx)),
            chip("read awards", "Read again", false).on_click(Self::act(cx, |s| {
                let words = s.renew_awards();
                s.say(words);
            })),
            chip("usual order", "Usual order", false)
                .on_click(Self::act(cx, Self::usual_award_order)),
        ]);
        let wrong = self.wrong_awards().into_iter().map(|(id, wrong)| {
            let (change, delete) = (id.clone(), id.clone());
            let sure = self.awards.own.sure && self.awards.own.chosen.as_ref() == Some(&id);
            column()
                .flex_none()
                .p(px(tight(10.0)))
                .gap(px(tight(6.0)))
                .rounded(px(tight(10.0)))
                .border_1()
                .border_color(rgb(hue().transmit_text))
                .child(bold(raw(format!("{id}.toml"))))
                .child(
                    div()
                        .text_size(px(small()))
                        .text_color(rgb(hue().transmit_text))
                        .child(wrong),
                )
                .child(wrap([
                    chip(SharedString::from(format!("repair {id}")), "Change", false)
                        .on_click(Self::act(cx, move |s| s.open_award_form(Some(&change)))),
                    chip(
                        SharedString::from(format!("delete {id}")),
                        if sure { "Really delete" } else { "Delete" },
                        false,
                    )
                    .on_click(Self::act(cx, move |s| {
                        s.choose_own_award(&delete);
                        s.press_delete_award(&delete);
                    })),
                ]))
                .into_any_element()
        });
        let wrong: Vec<AnyElement> = wrong.collect();
        let all = self.awards();
        let hidden = self.hidden_awards();
        let lines = all.0.iter().map(|award| {
            let id = award.id.clone();
            let on = self.awards.own.chosen.as_ref() == Some(&id);
            let out = hidden.contains(&id);
            let source = self.award_source(&id);
            row()
                .id(SharedString::from(format!("own {id}")))
                .flex_none()
                .min_h(px(tight(44.0)))
                .px(px(tight(10.0)))
                .gap(px(tight(8.0)))
                .rounded(px(tight(10.0)))
                .cursor_pointer()
                .when(on, |d| d.bg(rgb(hue().button)).pressed(true))
                .when(out, |d| d.opacity(0.55))
                .child(bold(award.short.clone()).flex_none())
                .child(
                    dim(award.name.clone())
                        .flex_1()
                        .truncate()
                        .text_size(px(small())),
                )
                .children(
                    match (out, source) {
                        (true, _) => Some("Hidden"),
                        (_, Source::BuiltIn) => None,
                        (_, source) => Some(source.label()),
                    }
                    .map(|w| div().flex_none().text_size(px(small())).child(w)),
                )
                .on_click(Self::act(cx, move |s| s.choose_own_award(&id)))
                .into_any_element()
        });
        let lines: Vec<AnyElement> = lines.collect();
        let list = column()
            .id("own awards")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(tight(4.0)))
            .children(wrong)
            .children(lines);
        card()
            .min_h_0()
            .p(px(tight(8.0)))
            .child(buttons.flex_none())
            .child(self.scrolls("own awards", list, cx))
    }

    pub(super) fn own_award_card(&self, cx: &mut Context<Self>) -> Div {
        if self.awards.own.form.is_some() {
            return self.award_form(cx);
        }
        let chosen = self.awards.own.chosen.as_ref();
        let Some(award) = chosen.and_then(|id| self.award(id)) else {
            return card()
                .child(
                    row()
                        .flex_none()
                        .child(headline("Own awards").flex_1())
                        .children(self.info("Own awards", cx)),
                )
                .child(dim(
                    "Choose an award to change its place in the list or to make your own one of it.",
                ))
                .child(wrap([chip("new award here", "New award", false)
                    .on_click(Self::act(cx, |s| s.open_award_form(None)))]));
        };
        let source = self.award_source(&award.id);
        let hidden = self.is_award_hidden(&award.id);
        let id = award.id.clone();
        let mut deed = |name: &'static str, label: &'static str, act: fn(&mut Self, &str)| {
            let id = id.clone();
            chip(name, label, false).on_click(Self::act(cx, move |s| act(s, &id)))
        };
        let order = wrap([
            deed("award up", "Move up", |s, id| s.move_award(id, true)),
            deed("award down", "Move down", |s, id| s.move_award(id, false)),
            match hidden {
                true => deed("award hide", "Show in the list", |s, id| {
                    s.hide_award(id, false)
                }),
                false => deed("award hide", "Hide", |s, id| s.hide_award(id, true)),
            },
            deed("award numbers", "Show the numbers", Self::show_own_award),
        ]);
        let change = match source {
            Source::BuiltIn => "Copy to change",
            _ => "Change",
        };
        let delete = (source != Source::BuiltIn).then(|| {
            let label = match (self.awards.own.sure, source) {
                (true, _) => "Really delete",
                (_, Source::Changed) => "Back to the built-in one",
                _ => "Delete",
            };
            deed("award delete", label, Self::press_delete_award)
        });
        let file = wrap(
            [
                deed("award change", change, |s, id| s.open_award_form(Some(id))),
                deed("award give", "Save the file for others", |s, id| {
                    let result = s.export_award(id);
                    s.tell(result.map(|r| r.0));
                }),
            ]
            .into_iter()
            .chain(delete),
        );
        let rules = award.link.clone();
        card()
            .min_h_0()
            .child(
                row()
                    .flex_none()
                    .gap(px(tight(10.0)))
                    .child(headline(award.name.clone()).min_w_0().truncate())
                    .child(dim(source.label()).flex_none())
                    .child(div().flex_1())
                    .children((!rules.is_empty()).then(|| {
                        chip("rules", "Rules", false)
                            .on_click(Self::act(cx, move |s| s.open_rules(&rules)))
                    }))
                    .children(self.info("Own awards", cx)),
            )
            .child(dim(award.about.clone()).flex_none())
            .child(above("Place in the list"))
            .child(order.flex_none())
            .child(
                row()
                    .flex_none()
                    .gap(px(tight(6.0)))
                    .child(above("Its file"))
                    .children(self.info("Copy to change", cx)),
            )
            .child(file.flex_none())
    }

    // The form

    fn award_form(&self, cx: &mut Context<Self>) -> Div {
        let form = self.awards.own.form.as_ref();
        let title = match form.and_then(|f| f.id.as_ref()) {
            Some(id) => raw(id),
            None => "New award".into(),
        };
        let row_open = form.and_then(|f| f.row.as_ref()).is_some();
        let mut content: Vec<AnyElement> = Vec::new();
        if row_open {
            self.award_fields("A line of its own", ROW_FIELDS, &mut content, cx);
        } else {
            for (part, fields) in FIELDS {
                self.award_fields(part, fields, &mut content, cx);
            }
            content.push(self.award_form_lines(cx).into_any_element());
            content.push(
                self.named_field("Name of the file", FILE, "Made from the short name", cx)
                    .into_any_element(),
            );
        }
        let list = column()
            .id("award form")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(tight(9.0)))
            .children(content);
        if row_open {
            let foot = row()
                .flex_none()
                .gap(px(tight(8.0)))
                .child(
                    chip("take line", "Take the line", MAIN)
                        .on_click(Self::act(cx, Self::save_award_row)),
                )
                .child(
                    chip("cancel line", "Cancel", false)
                        .on_click(Self::act(cx, Self::close_award_row)),
                );
            return card()
                .min_h_0()
                .child(headline(title).flex_none())
                .child(self.scrolls("award form", list, cx))
                .child(foot);
        }
        let trial = form.and_then(|f| f.trial.clone());
        let foot = row()
            .flex_none()
            .flex_wrap()
            .gap(px(tight(8.0)))
            .child(chip("try award", "Try it", false).on_click(Self::act(cx, Self::try_award_form)))
            .child(chip("save award", "Save", MAIN).on_click(Self::act(cx, Self::save_award_form)))
            .child(
                chip("cancel award", "Cancel", false)
                    .on_click(Self::act(cx, Self::close_award_form)),
            )
            .child(div().flex_1())
            .child(
                chip("award format", "The format of the files", false)
                    .on_click(Self::act(cx, |s| s.open_rules(FORMAT))),
            );
        card()
            .min_h_0()
            .child(
                row()
                    .flex_none()
                    .child(headline(title).flex_1())
                    .children(self.info("Own awards", cx)),
            )
            .child(self.scrolls("award form", list, cx))
            .children(trial.map(|t| self.trial_words(t).flex_none()))
            .child(foot)
    }

    /// A part of the form. Fields to type stand in pairs, and choices have the whole line.
    fn award_fields(
        &self,
        part: &'static str,
        fields: &'static [Field],
        content: &mut Vec<AnyElement>,
        cx: &mut Context<Self>,
    ) {
        let count = match self.window.0 > wide(1000.0) || self.is_upright() {
            true => 2,
            false => 1,
        };
        content.push(
            bold(part)
                .flex_none()
                .pt(px(tight(8.0)))
                .text_color(rgb(hue().text_strong))
                .into_any_element(),
        );
        let mut typed: Vec<Stateful<Div>> = Vec::new();
        for field in fields {
            if field.is_typed() {
                typed.push(self.named_field(field.label, field.text, field.empty, cx));
                continue;
            }
            if !typed.is_empty() {
                content.push(columns(count, typed.drain(..)).into_any_element());
            }
            content.push(self.award_choices(field, cx).into_any_element());
        }
        if !typed.is_empty() {
            content.push(columns(count, typed).into_any_element());
        }
    }

    /// The endorsements of the award in the form.
    fn award_form_lines(&self, cx: &mut Context<Self>) -> Div {
        let lines = self.award_form_rows().into_iter().enumerate();
        let lines = lines.map(|(at, (label, about))| {
            line()
                .child(two_lines(label, about))
                .child(
                    chip(("change line", at), "Change", false)
                        .on_click(Self::act(cx, move |s| s.open_award_row(Some(at)))),
                )
                .child(
                    chip(("delete line", at), "Delete", false)
                        .on_click(Self::act(cx, move |s| s.delete_award_row(at))),
                )
        });
        let lines: Vec<_> = lines.collect();
        column()
            .flex_none()
            .child(
                row()
                    .pt(px(tight(8.0)))
                    .gap(px(tight(8.0)))
                    .child(bold("Lines of their own").text_color(rgb(hue().text_strong)))
                    .children(self.info("Own rows", cx))
                    .child(div().flex_1())
                    .child(
                        chip("add line", "Add a line", false)
                            .on_click(Self::act(cx, |s| s.open_award_row(None))),
                    ),
            )
            .children(lines)
    }

    /// What an award would count now, or what is wrong with it.
    pub fn trial_words(&self, trial: Result<Vec<String>, String>) -> Div {
        let well = column()
            .p(px(10.0))
            .rounded(px(10.0))
            .bg(rgb(hue().section));
        match trial {
            Ok(lines) => well.children(lines),
            Err(wrong) => well.text_color(rgb(hue().transmit_text)).child(wrong),
        }
    }

    fn award_choices(&self, field: &'static Field, cx: &mut Context<Self>) -> Div {
        if field.input == Input::Truth {
            let on = self.award_choice(field, "");
            return row()
                .flex_none()
                .gap(px(tight(12.0)))
                .child(self.label(field.label, field.text, cx).flex_1())
                .child(
                    checkbox(field.text, on)
                        .named(field.label)
                        .on_click(Self::act(cx, move |s| s.choose_for_award(field, ""))),
                );
        }
        let chips = field.choices().into_iter().map(|choice| {
            let id = SharedString::from(format!("{} {choice}", field.name));
            chip(
                id,
                choice_words(field.name, choice),
                self.award_choice(field, choice),
            )
            .on_click(Self::act(cx, move |s| s.choose_for_award(field, choice)))
        });
        let chips: Vec<_> = chips.collect();
        column()
            .flex_none()
            .gap(px(tight(5.0)))
            .child(self.label(field.label, field.text, cx))
            .child(wrap(chips))
    }

    // The credits of a contact

    /// Which awards count a contact, to change by a touch. It fits into the form for a contact too.
    pub fn credits_part(&self, id: &str, cx: &mut Context<Self>) -> Div {
        let (noted, others) = self.credits_found(id);
        let is_empty = noted.is_empty();
        let chips = |all: Vec<Credit>, cx: &mut Context<Self>| {
            let chips = all.into_iter().map(|credit| {
                let (id, name) = (id.to_string(), credit.name.clone());
                let label = match credit.mark {
                    Mark::Nothing => credit.label.clone(),
                    mark => format!("{}: {}", credit.label, mark.label()),
                };
                let lit = match credit.mark {
                    Mark::Granted => Lit::On,
                    _ => Lit::No,
                };
                let chip = chip(SharedString::from(format!("credit {name}")), label, lit);
                chip.when(credit.mark == Mark::Submitted, |d| {
                    d.border_1().border_color(rgb(hue().selected))
                })
                .on_click(Self::act(cx, move |s| s.next_mark(&id, &name)))
            });
            wrap(chips.collect::<Vec<_>>())
        };
        column()
            .gap(px(tight(9.0)))
            .child(
                row()
                    .child(self.label("Submitted and granted", "Credits", cx).flex_1())
                    .child(self.search_field(FIND, "Find an award", 170.0, cx)),
            )
            .children((!is_empty).then(|| chips(noted, cx)))
            .children((!is_empty).then(rule))
            .child(chips(others, cx))
    }

    pub(super) fn credits_sheet(&self, cx: &mut Context<Self>) -> Div {
        let chosen = self.chosen_award_contacts();
        let one = chosen.first().and_then(|id| self.contact_by_id(id));
        let Some(contact) = one else {
            return column()
                .child(self.sheet_head("Credits", cx))
                .child(dim("Tick a contact first."));
        };
        let about = format!("{}, {}", raw(&contact.call), contact.date);
        column()
            .child(self.sheet_head("Credits", cx))
            .child(dim(about))
            .child(self.credits_part(&chosen[0], cx))
    }
}
