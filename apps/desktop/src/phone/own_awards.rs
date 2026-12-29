// SPDX-License-Identifier: MPL-2.0

//! All awards in their order and own ones on a phone.

use gpui::{AnyElement, Context, Div, SharedString, px, rgb};

use super::Page;
use super::kit::*;
use crate::own_awards::{FIELDS, FILE, FORMAT, Field, Input, ROW_FIELDS, Source, choice_words};
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;
use crate::words::raw;

impl Station {
    /// `views` leads back to the numbers.
    pub fn own_awards_page(&mut self, views: Div, cx: &mut Context<Self>) -> AnyElement {
        let new = chip("new award", "New award", false)
            .mr(px(12.0))
            .on_click(Self::act(cx, |s| {
                s.open_award_form(None);
                s.open_page(Page::OwnForm);
            }));
        let title = self.small_title("Set up awards", Some(new), cx);
        let buttons = strip(
            "own award deeds",
            [
                chip("import award", "Import", false).on_click(Self::import_awards_now(cx)),
                chip("award folder", "Open folder", false).on_click(Self::show_award_folder(cx)),
                chip("read awards", "Read again", false).on_click(Self::act(cx, |s| {
                    let words = s.renew_awards();
                    s.say(words);
                })),
                chip("usual order", "Usual order", false)
                    .on_click(Self::act(cx, Self::usual_award_order)),
            ],
        );
        let mut content = vec![views.into_any_element(), buttons.into_any_element()];
        for (id, wrong) in self.wrong_awards() {
            content.push(
                entry(SharedString::from(format!("wrong {id}")))
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .py(px(9.0))
                            .child(bold(raw(format!("{id}.toml"))))
                            .child(
                                gpui::div()
                                    .text_size(px(14.0))
                                    .text_color(rgb(hue().transmit_text))
                                    .child(wrong),
                            ),
                    )
                    .child(more(""))
                    .on_click(Self::act(cx, move |s| {
                        s.choose_own_award(&id);
                        s.open_page(Page::OwnAward);
                    }))
                    .into_any_element(),
            );
        }
        let all = self.awards();
        let hidden = self.hidden_awards();
        for award in &all.0 {
            let id = award.id.clone();
            let value = match (hidden.contains(&id), self.award_source(&id)) {
                (true, _) => "Hidden",
                (_, Source::BuiltIn) => "",
                (_, source) => source.label(),
            };
            content.push(
                entry(SharedString::from(format!("own {id}")))
                    .child(two_lines(award.short.clone(), award.name.clone()))
                    .child(more(value))
                    .on_click(Self::act(cx, move |s| {
                        s.choose_own_award(&id);
                        s.open_page(Page::OwnAward);
                    }))
                    .into_any_element(),
            );
        }
        content.push(caption("Lists that the awards need").into_any_element());
        content.push(self.deed_line(
            "Load the newest",
            self.country_file_words(),
            cx,
            Self::renew_countries,
        ));
        content.push(self.deed_line("Special callsigns", "", cx, |s| s.open_countries(1)));
        content.push(self.deed_line("Clubs and their members", "", cx, |s| s.open_countries(2)));
        self.rolls("own awards", title, content, cx)
    }

    /// One award with what can be done with its place and its file.
    pub fn own_award_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let id = self.awards.own.chosen.clone().unwrap_or_default();
        let award = self.award(&id);
        let name = award.as_ref().map_or(id.clone(), |a| a.short.clone());
        let title = self.small_title(name, None, cx);
        let source = self.award_source(&id);
        let mut content = Vec::new();
        let mut deed = |name: &'static str, act: fn(&mut Self, &str)| {
            let id = id.clone();
            entry(name)
                .child(name)
                .on_click(Self::act(cx, move |s| act(s, &id)))
                .into_any_element()
        };
        if let Some(award) = &award {
            content.push(remark(award.about.clone()).into_any_element());
            content.push(caption("Place in the list").into_any_element());
            content.push(deed("Move up", |s, id| s.move_award(id, true)));
            content.push(deed("Move down", |s, id| s.move_award(id, false)));
            content.push(match self.is_award_hidden(&id) {
                true => deed("Show in the list", |s, id| s.hide_award(id, false)),
                false => deed("Hide", |s, id| s.hide_award(id, true)),
            });
            content.push(deed("Show the numbers", |s, id| {
                s.show_own_award(id);
                s.open_page(Page::Award);
            }));
        }
        content.push(caption("Its file").into_any_element());
        let change = match source {
            Source::BuiltIn => "Copy to change",
            _ => "Change",
        };
        content.push(deed(change, |s, id| {
            s.open_award_form(Some(id));
            if s.awards.own.form.is_some() {
                s.open_page(Page::OwnForm);
            }
        }));
        content.push(deed("Save the file for others", |s, id| {
            let result = s.export_award(id);
            s.tell(result.map(|r| r.0));
        }));
        if source != Source::BuiltIn {
            let label = match (self.awards.own.sure, source) {
                (true, _) => "Really delete",
                (_, Source::Changed) => "Back to the built-in one",
                _ => "Delete",
            };
            content.push(deed(label, |s, id| {
                let sure = s.awards.own.sure;
                s.press_delete_award(id);
                if sure && s.awards.own.chosen.is_none() {
                    s.go_back();
                }
            }));
        }
        self.rolls("own award", title, content, cx)
    }

    pub fn own_award_form(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let form = self.awards.own.form.as_ref();
        let name = match form.and_then(|f| f.id.as_ref()) {
            Some(id) => raw(id),
            None => "New award".into(),
        };
        let trial = form.and_then(|f| f.trial.clone());
        let is_open = form.is_some();
        let row_open = form.is_some_and(|f| f.row.is_some());
        let title = self.small_title(name, None, cx);
        let mut content: Vec<AnyElement> = Vec::new();
        if row_open {
            content.push(caption("A line of its own").into_any_element());
            for field in ROW_FIELDS {
                content.push(self.award_field_phone(field, cx));
            }
            let page = self.rolls("award form", title, content, cx);
            let buttons = [
                large_button("cancel line", "Cancel", false)
                    .on_click(Self::act(cx, Self::close_award_row)),
                large_button("take line", "Take the line", true)
                    .on_click(Self::act(cx, Self::save_award_row)),
            ];
            return self.with_foot(page, buttons, cx);
        }
        for (part, fields) in FIELDS {
            content.push(caption(*part).into_any_element());
            for field in *fields {
                content.push(self.award_field_phone(field, cx));
            }
        }
        content.push(caption("Lines of their own").into_any_element());
        for (at, (label, about)) in self.award_form_rows().into_iter().enumerate() {
            content.push(
                row()
                    .flex_none()
                    .child(
                        entry(("change line", at))
                            .flex_1()
                            .min_w_0()
                            .child(two_lines(label, about))
                            .on_click(Self::act(cx, move |s| s.open_award_row(Some(at)))),
                    )
                    .child(
                        chip(("delete line", at), "Delete", false)
                            .mr(px(16.0))
                            .on_click(Self::act(cx, move |s| s.delete_award_row(at))),
                    )
                    .into_any_element(),
            );
        }
        content.push(self.plus_line("Add a line", cx, |s| s.open_award_row(None)));
        content.push(caption("Name of the file").into_any_element());
        content.push(
            self.typing_line("Name of the file", FILE, "Made from the short name", cx)
                .into_any_element(),
        );
        content.push(
            entry("award format")
                .child("The format of the files")
                .child(gpui::div().flex_1())
                .child(more(""))
                .on_click(Self::act(cx, |s| s.open_rules(FORMAT)))
                .into_any_element(),
        );
        let page = self.rolls("award form", title, content, cx);
        let trial = trial.map(|t| self.trial_words(t).flex_none().mx(px(12.0)));
        let page = column()
            .flex_1()
            .min_h_0()
            .child(page)
            .children(trial)
            .into_any_element();
        let buttons = is_open.then(|| {
            [
                large_button("try award", "Try it", false)
                    .on_click(Self::act(cx, Self::try_award_form)),
                large_button("save award", "Save", true).on_click(Self::act(cx, |s| {
                    s.save_award_form();
                    if s.awards.own.form.is_none() {
                        s.go_back();
                    }
                })),
            ]
        });
        self.with_foot(page, buttons.into_iter().flatten(), cx)
    }

    fn award_field_phone(&self, field: &'static Field, cx: &mut Context<Self>) -> AnyElement {
        match field.is_typed() {
            true => self
                .typing_line(field.label, field.text, field.empty, cx)
                .into_any_element(),
            false => self.award_choices_phone(field, cx),
        }
    }

    fn award_choices_phone(&self, field: &'static Field, cx: &mut Context<Self>) -> AnyElement {
        if field.input == Input::Truth {
            let on = self.award_choice(field, "");
            return entry(field.text)
                .role(Role::Switch)
                .pressed(on)
                .named(field.label)
                .child(self.label(field.label, field.text, cx).flex_1())
                .child(toggle(on))
                .on_click(Self::act(cx, move |s| s.choose_for_award(field, "")))
                .into_any_element();
        }
        let chips = field.choices().into_iter().map(|choice| {
            let id = SharedString::from(format!("{} {choice}", field.name));
            let on = self.award_choice(field, choice);
            chip(id, choice_words(field.name, choice), on)
                .on_click(Self::act(cx, move |s| s.choose_for_award(field, choice)))
        });
        let chips: Vec<_> = chips.collect();
        column()
            .flex_none()
            .py(px(9.0))
            .border_b_1()
            .border_color(rgb(hue().line))
            .child(gpui::div().px(px(20.0)).pb(px(6.0)).child(self.label(
                field.label,
                field.text,
                cx,
            )))
            .child(strip(field.text, chips))
            .into_any_element()
    }
}
