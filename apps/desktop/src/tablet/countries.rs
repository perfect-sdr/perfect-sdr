// SPDX-License-Identifier: MPL-2.0

//! All countries of the DXCC list, and beside them one of them, the callsigns that the person knows better, or the lists
//! of users and members.

use gpui::{
    AnyElement, Context, Div, SharedString, Stateful, div, px, relative, rgb, uniform_list,
};
use perfect_sdr_entity::{Exception, Proof, Roster, Status};

use super::*;
use crate::country_data::{
    CALL, CountryLine, FIND, FIND_OWN, FORM, ORDER, PART, RENEW, SHOWN, wikipedia,
};
use crate::members::{PROOFS, TOKEN, WEEKLY, list_name};
use crate::reader::Rows;
use crate::words::prelude::*;

/// Width of the part beside the list.
const BESIDE: f32 = 372.0;

/// The columns behind the name, with their widths and the order that a click on the head brings.
const COLUMNS: [(&str, f32, &str); 7] = [
    ("Prefix", 58.0, "Prefix"),
    ("Number", 58.0, "Number"),
    ("CQ", 34.0, "CQ zone"),
    ("ITU", 34.0, "ITU zone"),
    ("Continent", 72.0, "Continent"),
    ("First day", 84.0, "First day"),
    ("Last day", 84.0, "Last day"),
];
/// Room for the mark in front of the name.
const MARKED: f32 = 24.0;

fn line_height() -> f32 {
    sized(44.0, 28.0)
}

/// Full if it is confirmed, a frame if it was only worked.
fn mark(status: Status) -> Div {
    let size = px(sized(16.0, 12.0));
    let mark = div().flex_none().size(size);
    let framed = |d: Div| {
        d.rounded(px(3.0))
            .border_1()
            .border_color(rgb(hue().selected))
    };
    match status {
        Status::New => mark,
        Status::Worked => framed(mark),
        Status::Confirmed => framed(mark).bg(rgb(hue().selected)),
    }
}

/// What the columns of a line say.
fn cells(line: &CountryLine) -> [String; 7] {
    let e = &line.entity;
    let day = |d: Option<u32>| d.map_or(String::new(), perfect_sdr_entity::day_words);
    [
        e.prefix.clone(),
        e.number.to_string(),
        e.cq.to_string(),
        e.itu.to_string(),
        e.continent.clone(),
        day(e.start),
        day(e.end),
    ]
}

impl Station {
    /// The view of all countries for the screen with the awards. It fills the place it is given.
    pub(super) fn countries_card(&self, cx: &mut Context<Self>) -> Div {
        let upright = self.is_upright();
        let list = self.country_table(cx);
        let part = self.option(PART);
        let content = match part {
            "Special callsigns" => self.special_part(cx),
            "Lists" => self.lists_part(cx),
            _ => self.country_part(cx),
        };
        let beside = card()
            .min_h_0()
            .p(px(tight(12.0)))
            .child(self.option_segments(PART, cx))
            .child(content);
        let body = div().flex().size_full().min_h_0().gap(px(tight(10.0)));
        match upright {
            true => body
                .flex_col()
                .child(list.flex_1())
                .child(beside.flex_none().h(relative(0.45))),
            false => body
                .child(list.flex_1().min_w_0())
                .child(beside.flex_none().w(px(wide(BESIDE)))),
        }
    }

    fn country_table(&self, cx: &mut Context<Self>) -> Div {
        let lines = self.country_lines();
        let beside = if self.is_upright() { 0.0 } else { wide(BESIDE) };
        let room = self.window.0 - RAIL - beside - tight(70.0) - wide(210.0 + MARKED);
        let mut left = room / wide(1.0);
        let fits = COLUMNS.iter().take_while(|c| {
            left -= c.1;
            left >= 0.0
        });
        let columns = fits.count();
        let chosen = self.option(ORDER);
        let title = |id: &'static str, name: &'static str, order: &'static str| {
            row()
                .id(id)
                .cursor_pointer()
                .pressed(chosen == order)
                .when(chosen == order, |d| {
                    d.font_weight(BOLD).text_color(rgb(hue().text_strong))
                })
                .child(name)
        };
        let heads = COLUMNS.iter().take(columns).map(|&(name, width, order)| {
            title(name, name, order)
                .flex_none()
                .w(px(wide(width)))
                .on_click(Self::act(cx, move |s| s.set_option(ORDER, order)))
        });
        let heads: Vec<_> = heads.collect();
        let head = row()
            .flex_none()
            .pr(px(tight(10.0)))
            .text_size(px(small()))
            .text_color(rgb(hue().text_dim))
            .child(div().flex_none().w(px(wide(MARKED))))
            .child(
                title("country names", "Name", "Name")
                    .flex_1()
                    .on_click(Self::act(cx, |s| s.set_option(ORDER, "Name"))),
            )
            .children(heads);
        let filter = pill(SHOWN, format!("{} {DOWN}", self.option(SHOWN)), false);
        let order = pill(ORDER, format!("By {chosen} {DOWN}"), false);
        let count = match lines.len() {
            1 => "1 country".to_string(),
            count => format!("{count} countries"),
        };
        let above = row()
            .flex_none()
            .flex_wrap()
            .gap(px(tight(8.0)))
            .child(self.country_search("Name, prefix, number or callsign", FIND, cx))
            .child(self.list_button(SHOWN, filter, cx))
            .child(self.list_button(ORDER, order, cx))
            .children(self.info(SHOWN, cx))
            .child(dim(count));
        let open = self.open_country().map(|c| c.entity.number);
        let count = lines.len();
        let empty = (count == 0).then(|| dim("Nothing here.").p(px(tight(6.0))));
        let list = Rows::of("country lines", count);
        let handle = list.scroll();
        let rows = uniform_list(
            "country lines",
            count,
            cx.processor(move |_: &mut Self, range: std::ops::Range<usize>, _, cx| {
                list.lines(&lines, range, |i, line| {
                    Self::country_line(i, line, columns, open, cx)
                })
            }),
        )
        .track_scroll(&handle);
        card()
            .min_h_0()
            .gap(px(tight(6.0)))
            .child(above)
            .child(head)
            .children(empty)
            .child(rows.flex_1().min_h_0())
    }

    fn country_line(
        index: usize,
        line: &CountryLine,
        columns: usize,
        open: Option<u16>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let number = line.entity.number;
        let on = open == Some(number);
        let color = match (on, line.deleted, line.marks.ever) {
            (true, ..) => hue().text_strong,
            (_, true, _) => hue().text_faint,
            (_, _, Status::New) => hue().text_dim,
            _ => hue().text,
        };
        let cells = cells(line).into_iter().zip(COLUMNS).take(columns);
        let cells = cells.map(|(text, (_, width, _))| {
            div().flex_none().w(px(wide(width))).truncate().child(text)
        });
        let name = match line.deleted {
            true => format!("{}, deleted", line.entity.name),
            false => line.entity.name.clone(),
        };
        row()
            .id(("country line", index))
            .w_full()
            .h(px(line_height()))
            .pr(px(tight(10.0)))
            .border_b_1()
            .border_color(rgb(hue().line))
            .text_color(rgb(color))
            .whitespace_nowrap()
            .cursor_pointer()
            .when(on, |d| d.bg(rgb(hue().button)))
            .pressed(on)
            .child(
                row()
                    .flex_none()
                    .w(px(wide(MARKED)))
                    .justify_center()
                    .child(mark(line.marks.ever)),
            )
            .child(div().flex_1().min_w_0().truncate().child(name))
            .children(cells)
            .on_click(Self::act(cx, move |s| s.choose_country(number)))
            .into_any_element()
    }

    /// A field to look for something, with the sign for that.
    fn country_search(
        &self,
        label: &'static str,
        name: &'static str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let editing = self.editing == Some(name);
        let typed = self.text(name).to_string();
        let caret = editing && (self.ticks / 22).is_multiple_of(2);
        row()
            .id(name)
            .relative()
            .flex_1()
            .min_w(px(wide(200.0)))
            .h(px(tight(44.0)))
            .px(px(tight(14.0)))
            .gap(px(tight(8.0)))
            .rounded(px(tight(12.0)))
            .bg(rgb(hue().header))
            .overflow_hidden()
            .cursor_pointer()
            .when(editing, |d| {
                d.border_1().border_color(rgb(hue().text_strong))
            })
            .text_field(name)
            .named(label)
            .valued(crate::words::raw(&typed))
            .children(editing.then(|| self.typed_place(name)))
            .child(icon("zoom", wide(19.0), hue().text_dim))
            .child(match typed.is_empty() && !editing {
                true => dim(label).truncate(),
                false => div().child(crate::words::raw(&typed)),
            })
            .child(
                div()
                    .flex_none()
                    .w(px(2.0))
                    .h(px(tight(19.0)))
                    .ml(px(tight(-6.0)))
                    .when(caret, |d| d.bg(rgb(hue().text_strong))),
            )
            .on_click(Self::act(cx, move |s| s.edit(name)))
    }

    /// Everything about the country that was touched.
    fn country_part(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(line) = self.open_country() else {
            return dim("Choose a country to see its prefixes, its dates and what you have of it.")
                .into_any_element();
        };
        let facts = self.about_country(&line).into_iter().map(|(name, value)| {
            row()
                .flex_none()
                .gap(px(tight(10.0)))
                .child(dim(name).flex_none().w(px(wide(120.0))))
                .child(div().flex_1().min_w_0().child(value))
        });
        let bands = line.bands.iter().map(|(band, status)| {
            row()
                .flex_none()
                .gap(px(tight(5.0)))
                .child(mark(*status))
                .child(*band)
        });
        let url = wikipedia(&line.entity.name);
        let page = chip("wikipedia", "Wikipedia", false)
            .on_click(Self::act(cx, move |s| s.shared.open = Some(url.clone())));
        let content = column()
            .id("country")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(tight(5.0)))
            .child(
                row()
                    .flex_none()
                    .gap(px(tight(8.0)))
                    .child(headline(line.entity.name.clone()).flex_1().min_w_0())
                    .child(page),
            )
            .child(self.place_buttons(line.entity.number, cx))
            .children(facts)
            .child(
                row()
                    .flex_none()
                    .flex_wrap()
                    .gap(px(tight(12.0)))
                    .children(bands),
            )
            .children((!line.prefixes.is_empty()).then(|| above("Prefixes")))
            .child(div().flex_none().child(crate::words::raw(&line.prefixes)));
        self.scrolls("country", content, cx).into_any_element()
    }

    /// The callsigns that the person knows better, with a form for one of them.
    fn special_part(&self, cx: &mut Context<Self>) -> AnyElement {
        let changing = self.awards.country_data.changing;
        let calls = self.special_calls();
        let all_on = calls.iter().all(|c| c.1.active);
        let lines = calls.iter().map(|(at, e)| self.special_line(*at, e, cx));
        let lines: Vec<_> = lines.collect();
        let empty = lines
            .is_empty()
            .then(|| dim("Add a callsign that is somewhere else than its letters say."));
        let mut fields = FORM.iter().map(|&(name, label, empty)| {
            self.named_field(label, name, empty, cx)
                .flex_1()
                .min_w_0()
                .into_any_element()
        });
        let mut form = vec![];
        while let Some(first) = fields.next() {
            form.push(
                row()
                    .flex_none()
                    .gap(px(tight(8.0)))
                    .child(first)
                    .children(fields.next()),
            );
        }
        drop(fields);
        let deeds = wrap(
            [
                Some(
                    chip("save special", "Save", MAIN).on_click(Self::act(cx, Self::save_special)),
                ),
                changing.map(|at| {
                    chip("delete special", "Delete", false).on_click(Self::act(cx, move |s| {
                        let done = s.delete_special(at);
                        s.or_say(done);
                    }))
                }),
                Some(
                    chip("clear special", "Clear", false)
                        .on_click(Self::act(cx, Self::clear_special)),
                ),
                self.can_undo_special().then(|| {
                    chip("undo special", "Undo", false).on_click(Self::act(cx, Self::undo_special))
                }),
            ]
            .into_iter()
            .flatten(),
        );
        let every = (!calls.is_empty()).then(|| {
            let label = if all_on { "All off" } else { "All on" };
            chip("every special", label, false).on_click(Self::act(cx, move |s| {
                let done = s.activate_special(None, !all_on);
                s.or_say(done);
            }))
        });
        let again = chip("read special", "Read the file again", false)
            .on_click(Self::act(cx, Self::read_special_again));
        let content = column()
            .id("special callsigns")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(tight(8.0)))
            .child(
                row()
                    .flex_none()
                    .child(self.label(self.special_words(), CALL, cx).flex_1()),
            )
            .children(form)
            .child(deeds.flex_none())
            .child(
                self.country_search("Find a special callsign", FIND_OWN, cx)
                    .flex_none(),
            )
            .children(empty)
            .child(column().flex_none().children(lines))
            .child(wrap(every.into_iter().chain([again])).flex_none());
        self.scrolls("special callsigns", content, cx)
            .into_any_element()
    }

    fn special_line(&self, at: usize, e: &Exception, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = e.active;
        let changing = self.awards.country_data.changing == Some(at);
        line()
            .id(("special", at))
            .cursor_pointer()
            .pressed(changing)
            .when(changing, |d| d.bg(rgb(hue().button)))
            .child(two_lines(e.call.clone(), self.special_about(e)))
            .child(
                checkbox(("special on", at), on)
                    .named(format!("{} counts", e.call))
                    .on_click(cx.listener(move |s, _: &gpui::ClickEvent, _, cx| {
                        cx.stop_propagation();
                        let done = s.activate_special(Some(at), !on);
                        s.or_say(done);
                        cx.notify();
                    })),
            )
            .on_click(Self::act(cx, move |s| s.change_special(at)))
    }

    /// The country file, the lists of users and members, and what confirms a contact.
    fn lists_part(&self, cx: &mut Context<Self>) -> AnyElement {
        let former = self.former_country_file().map(|words| {
            line().child(two_lines("The one before", words)).child(
                chip("use former", "Use the one before", false)
                    .on_click(Self::act(cx, Self::use_former_countries)),
            )
        });
        let newest = line()
            .child(two_lines("Country file", self.country_file_words()))
            .child(
                chip("renew countries", "Load the newest", false)
                    .on_click(Self::act(cx, Self::renew_countries)),
            );
        let lists = Roster::ALL.map(|roster| {
            let weekly = WEEKLY.iter().find(|w| w.0 == roster).map(|w| w.1);
            let id = SharedString::from(format!("load {}", roster.label()));
            let line = line()
                .child(two_lines(list_name(roster), self.roll_words(roster)))
                .child(
                    chip(id, "Update now", false)
                        .on_click(Self::act(cx, move |s| s.renew_roll(roster))),
                );
            column()
                .flex_none()
                .child(line)
                .children(weekly.map(|key| self.switch_row(key, key, cx)))
        });
        let proofs = self.proofs();
        let proofs = Proof::ALL.map(|proof| {
            let label = match proof {
                Proof::Card => "Paper card",
                other => other.label(),
            };
            chip(
                SharedString::from(format!("proof {}", proof.label())),
                label,
                proofs.has(proof),
            )
            .on_click(Self::act(cx, move |s| s.toggle_proof(proof)))
        });
        let content = column()
            .id("country lists")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(tight(4.0)))
            .child(newest)
            .children(former)
            .child(self.option_row("Renew by itself", RENEW, cx))
            .child(row().flex_none().pt(px(tight(10.0))).child(self.label(
                "Users and members",
                "Users and members",
                cx,
            )))
            .children(lists)
            .child(self.named_field(TOKEN, TOKEN, "From the settings of Club Log", cx))
            .child(row().flex_none().pt(px(tight(10.0))).child(self.label(
                "Confirmed by",
                PROOFS,
                cx,
            )))
            .child(wrap(proofs).flex_none());
        self.scrolls("country lists", content, cx)
            .into_any_element()
    }
}
