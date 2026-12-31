// SPDX-License-Identifier: MPL-2.0

//! What is needed less often: the menus of the list and of the talk, the modes, the tuning. On a phone they are pages, on
//! larger screens they open beside their button.

use gpui::{AnyElement, Context, Div, Stateful, div, px, rgb};

use super::jobs::Job;
use super::kit::*;
use super::parts::{Page, Side};
use super::*;
use crate::ft8::send::wspr::{NAME as WSPR, POWER, POWERS};
use crate::ft8::send::{CALL, CALLS, CONTEST, CONTESTS, GIVEN, HOUND, LOG, TEXT, TURN, TURNS};
use crate::ft8::{REPORT, needed};
use crate::log_tools::LISTENS;
use crate::outgoing::Way;
use crate::transceiver::send::ALLOWED;
use crate::windows::Module;

impl Page {
    pub fn title(self) -> &'static str {
        match self {
            Page::List => "Who is on the air",
            Page::Talk => "Contact",
            Page::Modes => "Modes",
            Page::Tuning => "Fine tuning",
            Page::Meters => "Signal",
            Page::Contact => "All fields",
            Page::MoreList => "More for the list",
            Page::MoreTalk => "More for the contact",
            Page::Sending => "How it is sent",
        }
    }
}

impl Station {
    /// A button that opens one of them.
    pub fn digital_opener(
        &self,
        page: Page,
        button: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        match phone() {
            true => button.on_click(Self::act(cx, move |s| s.digital.page = page)),
            false => {
                let sheet = crate::tablet::Sheet::Digital(page);
                self.sheet_button(page.title(), sheet, button.relative(), cx)
            }
        }
    }

    /// What is in it.
    pub fn digital_more(&self, page: Page, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let parts: Vec<Div> = match page {
            Page::List | Page::Talk => Vec::new(),
            Page::Modes => return self.modes_of_job(cx),
            Page::Tuning => vec![
                column()
                    .gap(px(tight(8.0)))
                    .child(self.digital_tuning(cx).flex_wrap()),
            ],
            Page::Meters => vec![column().child(self.digital_meters(cx).flex_wrap())],
            Page::Contact => vec![self.digital_contact_pane(cx)],
            Page::MoreList => self.more_for_list(cx),
            Page::MoreTalk => match self.job() {
                Job::Quick => self.more_for_quick(cx),
                _ => self.more_for_talk(cx),
            },
            Page::Sending => self.sent_by_parts(cx),
        };
        parts
            .into_iter()
            .map(IntoElement::into_any_element)
            .collect()
    }

    /// The modes of what is being done, and what belongs to all of them.
    fn modes_of_job(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let info = self.info(MODE, cx).map(|i| row().child(i));
        let mut all: Vec<Div> = info
            .into_iter()
            .chain(self.digital_modes_list(cx))
            .collect();
        all.push(self.digital_mode_switches(cx).pt(px(tight(8.0))));
        all.push(self.switch_item("Switch to announced modes", meters::AUTO, cx));
        all.into_iter().map(IntoElement::into_any_element).collect()
    }

    fn more_for_list(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let texts =
            small_chip("saved digital", "Saved texts", false).on_click(Self::act(cx, |s| {
                s.tablet.sheet = None;
                s.show_digital_side(Side::Texts);
            }));
        match self.job() {
            Job::Quick => {
                let all = checkbox("all messages", self.digital.all_messages)
                    .named("Every message with its time and tone")
                    .on_click(Self::act(cx, |s| {
                        s.digital.all_messages = !s.digital.all_messages;
                    }));
                let report = checkbox(REPORT, self.is_on(REPORT))
                    .named(REPORT)
                    .on_click(Self::act(cx, Self::toggle_report));
                let choose = small_chip("choose needed", "What is needed", self.is_choosing_ft8())
                    .on_click(Self::act(cx, |s| {
                        s.tablet.sheet = None;
                        s.digital.page = Page::List;
                        s.choose_ft8_needed();
                    }));
                let clear = small_chip("clear ft8", "Clear", false)
                    .named("Clear the list")
                    .on_click(Self::act(cx, Self::clear_ft8));
                let other = small_chip("other programs", "Set up", false)
                    .on_click(Self::act(cx, |s| s.open_log_tools(5)));
                vec![
                    self.item_with(
                        "Every message with its time and tone",
                        "All messages",
                        all,
                        cx,
                    ),
                    self.item_with(REPORT, REPORT, report, cx),
                    self.item_with(needed::NEEDED, "FT8 marks", choose, cx),
                    self.item_with("WSJT-X and JTAlert can log here too", LISTENS, other, cx),
                    row().child(clear),
                ]
            }
            Job::Places => vec![row().child(texts)],
            _ => {
                let band = checkbox(BAND, self.reads_band())
                    .named("Read the whole band")
                    .on_click(Self::act(cx, Self::toggle_band_reading));
                vec![
                    self.item_with("Read the whole band", BAND, band, cx),
                    row().child(texts),
                ]
            }
        }
    }

    /// What belongs to an FT8 contact.
    fn more_for_quick(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let calls = CALLS.iter().map(|c| {
            small_chip(format!("answer {c}"), *c, self.option(CALL) == *c)
                .on_click(Self::act(cx, move |s| s.set_option(CALL, c)))
        });
        let calls = wrapped(calls.collect::<Vec<_>>());
        let turns = TURNS.iter().map(|c| {
            small_chip(format!("turn {c}"), *c, self.option(TURN) == *c)
                .on_click(Self::act(cx, move |s| s.set_option(TURN, c)))
        });
        let turns = wrapped(turns.collect::<Vec<_>>());
        let contests = CONTESTS.iter().map(|c| {
            small_chip(format!("contest {c}"), *c, self.option(CONTEST) == *c)
                .on_click(Self::act(cx, move |s| s.set_option(CONTEST, c)))
        });
        let contests = wrapped(contests.collect::<Vec<_>>());
        let given = match self.option(CONTEST) {
            "Field Day" => Some("1D EMA"),
            "RTTY Roundup" => Some("MA"),
            _ => None,
        };
        let mut all = vec![
            column()
                .gap(px(tight(6.0)))
                .child(self.label("Who shall answer a call", CALL, cx))
                .child(calls),
            column()
                .gap(px(tight(6.0)))
                .child(self.label("Turn of a call", TURN, cx))
                .child(turns),
            column()
                .gap(px(tight(6.0)))
                .child(self.label("Own message", TEXT, cx))
                .child(
                    row()
                        .gap(px(tight(6.0)))
                        .child(div().flex_1().child(self.field(TEXT, "TNX 73 GL", cx)))
                        .child(
                            small_chip("send ft8 text", "Send once", false)
                                .on_click(Self::act(cx, Self::press_ft8_text)),
                        ),
                ),
            self.switch_item(LOG, LOG, cx),
            self.switch_item(HOUND, HOUND, cx),
            column()
                .gap(px(tight(6.0)))
                .child(self.label("Contest", CONTEST, cx))
                .child(contests)
                .children(given.map(|example| self.field(GIVEN, example, cx))),
        ];
        if let Some(heard) = self.ft8_chosen() {
            let [title, about] = self.heard_words(heard);
            let worth = self.ft8_worth_words(heard);
            let known = column()
                .child(bold(title))
                .child(dim(about))
                .children(worth.map(dim));
            all.push(known);
            if heard.call.is_some() {
                let add = small_chip("log heard", "Add to logbook", false);
                all.push(row().child(add.on_click(Self::act(cx, Self::log_chosen))));
            }
        }
        all
    }

    /// What belongs to a talk that is typed.
    fn more_for_talk(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let chip = |id: &'static str, label: &'static str, on: bool| small_chip(id, label, on);
        let has_packets = matches!(self.digital_work(), DigitalWork::Packets(_));
        let out = [
            (Module::DigitalText, "Received text"),
            (Module::DigitalContact, "Contact"),
            (Module::DigitalMacros, "Macros"),
        ];
        let out: Vec<_> = out
            .into_iter()
            .filter(|_| !phone())
            .filter_map(|(module, name)| {
                let button = self.out_button(module, cx)?;
                let line = row().flex_none().gap(px(tight(6.0)));
                Some(line.child(div().child(name)).child(button))
            })
            .collect();
        let file = small_chip("text file", "Text file", false)
            .on_click(Self::act(cx, Self::choose_text_file));
        let mut all = vec![above("Read")];
        if !has_packets {
            all.push(self.digital_places_row(cx));
        }
        all.extend([
            div().child(self.digital_text_buttons(cx)),
            div().child(self.digital_text_look(cx)),
            above("Send"),
        ]);
        if !has_packets {
            all.push(self.sending_choices(&chip, cx));
        }
        all.push(row().child(file));
        if !out.is_empty() {
            all.push(above("In a window of its own"));
            all.push(row().flex_wrap().gap(px(tight(14.0))).children(out));
        }
        all
    }

    /// Where the signal goes and how strong it is.
    fn sent_by_parts(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let mut all = vec![dim(self.sent_by())];
        all.extend(self.air_rows(cx));
        if self.has_own_transceiver() {
            all.push(self.switch_item("Send with the transceiver", ALLOWED, cx));
        }
        // The power is in the lines above.
        let level = (self.outgoing_way() == Way::Radio).then(|| self.level_row(cx));
        all.extend(level.flatten());
        if !self.has_transmitter() && !self.sends_on_air() && !self.has_own_transceiver() {
            all.push(dim(
                "Connect a radio that can send, such as a Pluto, or a transceiver. Until then every message becomes a recording.",
            ));
        }
        all
    }

    /// The line below a talk that says where the messages go.
    pub fn way_line(&self, cx: &mut Context<Self>) -> Div {
        let change =
            small_chip("change way", "Change \u{203a}", false).named("Change how it is sent");
        row()
            .flex_none()
            .gap(px(tight(8.0)))
            .text_size(px(small()))
            .child(dim(self.sent_by()).flex_1().min_w_0().truncate())
            .child(self.digital_opener(Page::Sending, change, cx))
    }

    pub fn reading_badge(&self) -> Div {
        let status = self.digital_status();
        let color = match status {
            "Decoding" => hue().accent,
            "Listening" => hue().text_strong,
            _ => hue().text_dim,
        };
        mark(status, color)
    }

    /// The button with the mode, which opens the list of them.
    pub fn mode_opener(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let name = name_of(self.option(MODE), self.is_on(REVERSED));
        let button = chip("digital mode button", name, MAIN)
            .min_w(px(wide(105.0)))
            .h(px(sized(44.0, 36.0)))
            .text_size(px(letters(16.0)))
            .font_weight(BOLD)
            .gap(px(12.0))
            .child("▾");
        self.digital_opener(Page::Modes, button, cx)
    }

    pub fn tuning_opener(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let button = chip("fine tuning", "Fine tuning \u{25be}", false);
        self.digital_opener(Page::Tuning, button, cx)
    }

    /// The four things one can do, for the top of the screen.
    pub fn job_tiles(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let now = self.job();
        let one = |job: Job| {
            let on = job == now;
            let color = match on {
                true => hue().selected_text,
                false => hue().text_dim,
            };
            if phone() {
                // All four fit side by side.
                return chip(job.label(), "", on)
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .h(px(58.0))
                    .px(px(3.0))
                    .gap(px(4.0))
                    // The empty label of the button takes no place.
                    .line_height(px(0.0))
                    .child(icon(job.picture(), 19.0, color))
                    .child(
                        div()
                            .w_full()
                            .text_center()
                            .text_size(px(12.0))
                            .line_height(px(14.0))
                            .child(job.label()),
                    )
                    .named(job.label())
                    .on_click(Self::act(cx, move |s| s.choose_job(job)));
            }
            let ink = if on { hue().selected_text } else { hue().text };
            let button = row()
                .id(job.label())
                .pressed(on)
                .flex_1()
                .min_w_0()
                .justify_center()
                .cursor_pointer()
                .whitespace_nowrap()
                .h(px(sized(44.0, 36.0)))
                .rounded(px(10.0))
                .gap(px(tight(9.0)))
                .bg(rgb(if on { hue().selected } else { hue().header }))
                .text_color(rgb(ink))
                .text_size(px(letters(16.0)))
                .font_weight(if on { BOLD } else { MEDIUM })
                .child(icon(job.picture(), wide(21.0), ink))
                .child(job.label())
                .named(job.label());
            gpui::StatefulInteractiveElement::tooltip(button, move |_, cx| {
                use gpui::AppContext;
                cx.new(|_| super::text::Tip(crate::words::t(job.about())))
                    .into()
            })
            .on_click(Self::act(cx, move |s| s.choose_job(job)))
        };
        Job::ALL.map(one).into()
    }

    /// The usual frequencies, and for text the own ones.
    pub fn places_of_job(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        if self.job() != Job::Quick {
            return self.digital_places(cx);
        }
        let tuned = self.receiver().map(|r| r.frequency + self.lift());
        let places = self.quick_places().into_iter();
        let one = |(name, hz): (String, f64)| {
            small_chip(format!("ft8 {name}"), name, tuned == Some(hz))
                .on_click(Self::act(cx, move |s| s.read_ft8_at(hz)))
        };
        places.map(one).collect()
    }

    /// The waterfall of what is being done, or what to do to get one.
    pub fn water_of_job(&self, cx: &mut Context<Self>) -> AnyElement {
        let words = match self.job() {
            Job::Quick if self.has_ft8_waterfall() => {
                return self.ft8_waterfall(cx).into_any_element();
            }
            Job::Quick if self.receiver().is_none() => {
                "Connect a radio, and its signals appear here."
            }
            Job::Quick => "Choose a band, and everybody who sends there appears here.",
            _ if self.digital_rx().is_some() => {
                return self.digital_waterfall(cx).into_any_element();
            }
            _ => "Connect a radio, and its signals appear here.",
        };
        column()
            .size_full()
            .items_center()
            .justify_center()
            .child(dim(words).p(px(tight(16.0))))
            .into_any_element()
    }

    /// The talk with everything that belongs to it.
    pub fn talk_part(&self, cx: &mut Context<Self>) -> Div {
        let card = card().flex_1().min_w_0().min_h_0();
        let more = dots("talk more", Page::MoreTalk.title());
        let more = self.digital_opener(Page::MoreTalk, more, cx);
        let job = self.job();
        if job == Job::Quick && self.is_wspr() {
            return card
                .child(
                    row()
                        .flex_none()
                        .gap(px(tight(6.0)))
                        .child(heading("Beacon").flex_1())
                        .children(self.info(WSPR, cx)),
                )
                .child(self.wspr_talk(cx))
                .child(self.way_line(cx));
        }
        if job == Job::Quick {
            return card
                .child(
                    row()
                        .flex_none()
                        .gap(px(tight(6.0)))
                        .child(self.quick_head())
                        .children(self.info("FT8 sending", cx))
                        .child(more),
                )
                .child(self.quick_talk(cx))
                .children(self.ft8_ways(cx))
                .child(self.quick_buttons(cx))
                .child(self.way_line(cx));
        }
        let small = |id: &'static str, label: &'static str, on: bool| small_chip(id, label, on);
        let is_out = self.is_out(Module::DigitalText);
        let head = match job {
            Job::Places => row().flex_none().child(self.packet_head(cx)).child(more),
            _ => {
                let (lit, words) = self.signal_words();
                let signal = small_chip("signal", "", false)
                    .gap(px(tight(6.0)))
                    .children((lit > 0).then(|| bars(lit)))
                    // On a phone the bars have to do.
                    .when(!phone() || lit == 0, |d| d.child(words))
                    .child("\u{203a}")
                    .when(phone(), |d| d.named("Signal"));
                row()
                    .flex_none()
                    .flex_wrap()
                    .gap(px(tight(6.0)))
                    .child(self.digital_tabs(cx))
                    .children(self.info("Digital places", cx))
                    .child(div().flex_1())
                    .child(self.digital_opener(Page::Meters, signal, cx))
                    .child(more)
            }
        };
        let has_contact = job != Job::Places && !self.is_out(Module::DigitalContact);
        let speed = (job == Job::Morse).then(|| self.morse_send_speed(Slider::Morse, cx));
        card.child(head)
            .children(has_contact.then(|| self.contact_line(cx)))
            .when(!is_out, |d| {
                d.child(self.digital_text_box(cx))
                    .children(self.again_box(cx))
            })
            .when(is_out, |d| d.child(div().flex_1()))
            .children(speed)
            .children(self.talk_rows(&small, cx))
            .child(self.way_line(cx))
    }

    /// What the own signal says, its power, and the button that sends it once.
    fn wspr_talk(&self, cx: &mut Context<Self>) -> Div {
        let state = self.wspr_state_words();
        let own = match &state.0 {
            Ok(words) => bold(raw(words)).text_size(px(letters(18.0))),
            Err(why) => dim(why.clone()),
        };
        let powers = POWERS.iter().map(|p| {
            small_chip(format!("wspr power {p}"), *p, self.option(POWER) == *p)
                .on_click(Self::act(cx, move |s| s.set_option(POWER, p)))
        });
        let powers = wrapped(powers.collect::<Vec<_>>());
        let sends = self.is_wspr_sending();
        let button = chip(
            "send wspr",
            if sends { "Stop sending" } else { "Send once" },
            !sends,
        )
        .h(px(tap(38.0)))
        .font_weight(BOLD)
        .when(sends, |d| d.bg(rgb(hue().transmit)).text_color(rgb(ON_RED)))
        .on_click(Self::act(cx, Self::press_wspr));
        column()
            .flex_1()
            .min_h_0()
            .gap(px(tight(10.0)))
            .child(own)
            .child(
                column()
                    .gap(px(tight(6.0)))
                    .child(self.label("Power that is told", POWER, cx))
                    .child(powers),
            )
            .child(div().flex_1())
            .child(dim(state.1).text_size(px(small())))
            .child(button)
    }

    /// Answer, call, or stop.
    fn quick_buttons(&self, cx: &mut Context<Self>) -> Div {
        let main = |id: &'static str, label: &'static str| {
            chip(id, label, MAIN)
                .flex_1()
                .h(px(tap(38.0)))
                .font_weight(BOLD)
        };
        let row = row().flex_none().gap(px(tight(8.0)));
        if self.is_ft8_sending() {
            // Whoever is chosen meanwhile can be the next one.
            let waits = self.ft8_then().map(str::to_string);
            let then = self.ft8_could_follow().or(waits.clone()).map(|call| {
                let is_set = waits.as_deref() == Some(call.as_str());
                chip("then ft8", "", is_set)
                    .h(px(tap(38.0)))
                    .child(format!("Then {}", raw(&call)))
                    .named("Call next")
                    .pressed(is_set)
                    .on_click(Self::act(cx, Self::press_ft8_then))
            });
            return row
                .child(
                    main("call ft8", "Stop sending")
                        .bg(rgb(hue().transmit))
                        .text_color(rgb(ON_RED))
                        .on_click(Self::act(cx, Self::press_ft8_call)),
                )
                .children(then)
                .children(self.info("Call next", cx));
        }
        let chosen = self.ft8_chosen().and_then(|h| h.call.as_ref());
        let answer = chosen.map(|call| {
            main("answer ft8", "")
                .child(format!("Answer {}", raw(call)))
                .on_click(Self::act(cx, Self::press_ft8_answer))
        });
        let call = chip("call ft8", "Call everybody", false)
            .h(px(tap(38.0)))
            .when(chosen.is_none(), |d| d.flex_1())
            .on_click(Self::act(cx, Self::press_ft8_call));
        row.children(answer).child(call)
    }
}
