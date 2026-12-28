// SPDX-License-Identifier: MPL-2.0

//! The list of alarms before a pass, what is said aloud, and the bell of a pass. On a computer and an iPad it opens below
//! its button, on a phone it is a page. What it does is in `crate::sat::alarms`.

use gpui::{Context, Div, Stateful, div, px, rgb};

use super::*;
use crate::orbit::Pass;
use crate::sat::alarms::{self, LEADS, LOWEST, Of, Rule, SOUNDS};
use crate::words::prelude::*;

/// So many of the coming passes are listed.
const COMING: usize = 6;

/// Chips that go on in the next line where there is no room.
fn wraps(chips: impl IntoIterator<Item = Stateful<Div>>) -> Div {
    row()
        .flex_wrap()
        .gap(px(tight(6.0)))
        .children(chips.into_iter().map(|c| c.px(px(tight(11.0)))))
}

impl Station {
    /// The button above the Satellites screen.
    pub(in crate::tablet) fn alarm_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let open = self.tablet.sheet == Some(Sheet::SatAlarms);
        let button = pill("alarms", format!("Alarms {DOWN}"), open);
        self.sheet_button("alarms", Sheet::SatAlarms, button, cx)
    }

    /// The bell in a list of passes: whether this one rings, and a press changes it.
    pub(in crate::tablet) fn pass_bell(
        &self,
        pass: &Pass,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (pass, on) = (*pass, self.pass_alarm(pass).is_some());
        let color = match on {
            true => self.mark_color(),
            false => hue().text_dim,
        };
        row()
            .id("bell")
            .flex_none()
            .justify_center()
            .w(px(tight(32.0)))
            .h(px(tight(44.0)))
            .my(px(tight(-4.0)))
            .cursor_pointer()
            .child(icon("bell", wide(20.0), color))
            .named("Alarm")
            .pressed(on)
            .on_click(cx.listener(move |s, _: &gpui::ClickEvent, _, cx| {
                // The line below it would choose the pass.
                cx.stop_propagation();
                let number = s.sky.keep(&pass);
                s.toggle_pass_alarm(number);
                cx.notify();
            }))
    }

    pub(in crate::tablet) fn alarm_sheet(&self, cx: &mut Context<Self>) -> Div {
        column()
            .child(self.sheet_head("Alarms", cx))
            .child(self.alarm_list(cx))
    }

    /// Everything about alarms and announcements, for any width.
    pub fn alarm_list(&self, cx: &mut Context<Self>) -> Div {
        let mut lines = Vec::new();
        for rule in self.alarm_rules() {
            lines.push(self.alarm_line(&rule, cx).into_any_element());
            if self.sat.alarms.open == Some(rule.of) {
                lines.push(self.alarm_editor(&rule, cx).into_any_element());
            }
        }
        let adding = self.sat.alarms.adding;
        let add = chip("add alarm", "+ Add alarm", adding).on_click(Self::act(cx, move |s| {
            s.sat.alarms.adding = !adding;
        }));
        let choices = adding.then(|| {
            let all = self.alarm_choices().into_iter().enumerate();
            let chips = all.map(|(i, of)| {
                chip(("alarm for", i), self.alarm_name(of), false).on_click(Self::act(
                    cx,
                    move |s| {
                        s.change_alarm(of, |_| ());
                        (s.sat.alarms.adding, s.sat.alarms.open) = (false, Some(of));
                    },
                ))
            });
            wraps(chips.collect::<Vec<_>>())
        });
        let coming = self.coming_alarms();
        let coming = coming.iter().take(COMING).map(|(pass, alarm)| {
            let leads: Vec<String> = alarm.leads.iter().map(u32::to_string).collect();
            let about = format!(
                "{} {}, up to {:.0}°, {} min before",
                self.sat_minute(pass.rise),
                self.sat_zone(),
                pass.highest,
                leads.join(" + ")
            );
            line()
                .id(("rings", pass.number))
                .child(two_lines(pass.satellite().name, about))
                .child(self.pass_bell(pass, cx))
        });
        let coming: Vec<_> = coming.collect();
        let none = coming.is_empty().then(|| {
            dim("No pass has an alarm. Add one here, or press the bell of a pass in the list.")
                .whitespace_normal()
        });
        let title = self.label("Before a pass", alarms::LIST, cx);
        column()
            .gap(px(tight(8.0)))
            .child(above("").child(title))
            .child(column().children(lines))
            .child(row().child(add))
            .children(choices)
            .child(self.option_row("Volume", alarms::VOLUME, cx))
            .child(above("These ring next"))
            .children(none)
            .child(column().children(coming))
            .child(headline("Announcements"))
            .child(self.announcement_lines(cx))
            .child(row().child(
                chip("alarm settings", format!("Settings {MORE}"), false).on_click(Self::act(
                    cx,
                    |s| {
                        s.tablet.sheet = None;
                        s.open_settings("Satellites")
                    },
                )),
            ))
    }

    /// One alarm. A press on it opens what can be set.
    fn alarm_line(&self, rule: &Rule, cx: &mut Context<Self>) -> Stateful<Div> {
        let of = rule.of;
        let open = self.sat.alarms.open == Some(of);
        let name = self.alarm_name(of);
        let id = SharedString::from(format!("alarm {name}"));
        let switch = (of != Of::Single).then(|| {
            checkbox("on", rule.on)
                .flex_none()
                .named("Alarm")
                .on_click(cx.listener(move |s, _: &gpui::ClickEvent, _, cx| {
                    cx.stop_propagation();
                    s.change_alarm(of, |r| r.on = !r.on);
                    cx.notify();
                }))
        });
        line()
            .id(id)
            .cursor_pointer()
            .child(two_lines(name, raw(rule.words())))
            .children(switch)
            .child(dim(if open { DOWN } else { MORE }).flex_none())
            .on_click(Self::act(cx, move |s| {
                s.sat.alarms.open = (!open).then_some(of);
            }))
    }

    fn alarm_editor(&self, rule: &Rule, cx: &mut Context<Self>) -> Div {
        let of = rule.of;
        let leads = LEADS.map(|lead| {
            let on = rule.leads.contains(&lead);
            chip(("lead", lead as usize), lead.to_string(), on).on_click(Self::act(cx, move |s| {
                s.change_alarm(of, |r| r.toggle_lead(lead))
            }))
        });
        let sounds = SOUNDS.iter().enumerate().map(|(i, (name, _))| {
            chip(("alarm sound", i), *name, rule.sound == *name).on_click(Self::act(cx, move |s| {
                s.change_alarm(of, |r| r.sound = name);
                s.try_alarm(name);
            }))
        });
        let sounds: Vec<_> = sounds.collect();
        let sound = rule.sound;
        let try_it =
            chip("try alarm", "Try", false).on_click(Self::act(cx, move |s| s.try_alarm(sound)));
        let single = of == Of::Single;
        let more = (!single).then(|| {
            let lowest = LOWEST.map(|lowest| {
                chip(
                    ("lowest", lowest as usize),
                    format!("{lowest}°"),
                    rule.lowest == lowest,
                )
                .on_click(Self::act(cx, move |s| {
                    s.change_alarm(of, |r| r.lowest = lowest)
                }))
            });
            column()
                .gap(px(tight(6.0)))
                .child(above("Lowest height of the pass"))
                .child(wraps(lowest))
                .child(above("When it may ring, in local time"))
                .child(self.alarm_hours(rule, cx))
        });
        let delete = (!single).then(|| {
            chip("delete alarm", "Delete this alarm", false).on_click(Self::act(cx, move |s| {
                s.remove_alarm(of);
                s.sat.alarms.open = None;
            }))
        });
        column()
            .gap(px(tight(6.0)))
            .px(px(tight(10.0)))
            .py(px(tight(8.0)))
            .border_b_1()
            .border_color(rgb(hue().line))
            .child(above("Minutes before the rise"))
            .child(wraps(leads))
            .children(more)
            .child(above("Sound"))
            .child(wraps(sounds))
            .child(row().gap(px(tight(6.0))).child(try_it).children(delete))
    }

    /// Always, or from one hour to another.
    fn alarm_hours(&self, rule: &Rule, cx: &mut Context<Self>) -> Div {
        let of = rule.of;
        let always =
            chip("always", "At any hour", rule.hours.is_none()).on_click(Self::act(cx, move |s| {
                s.change_alarm(of, |r| {
                    r.hours = match r.hours {
                        None => Some((8, 22)),
                        Some(_) => None,
                    }
                })
            }));
        let Some((from, to)) = rule.hours else {
            return row().child(always);
        };
        let step = |end: usize, by: u32, cx: &mut Context<Self>| {
            let (sign, name) = match by {
                1 => ("+", "One hour later"),
                _ => ("\u{2212}", "One hour earlier"),
            };
            chip(("hour", end * 2 + usize::from(by == 1)), sign, false)
                .named(name)
                .on_click(Self::act(cx, move |s| {
                    s.change_alarm(of, |r| {
                        if let Some((from, to)) = &mut r.hours {
                            let hour = if end == 0 { from } else { to };
                            *hour = (*hour + by) % 24;
                        }
                    })
                }))
        };
        let part = |end: usize, name: &'static str, hour: u32, cx: &mut Context<Self>| {
            row()
                .gap(px(tight(6.0)))
                .child(dim(name))
                .child(step(end, 23, cx))
                .child(
                    div()
                        .w(px(letters(42.0)))
                        .text_center()
                        .child(format!("{hour}:00")),
                )
                .child(step(end, 1, cx))
        };
        column()
            .items_start()
            .gap(px(tight(6.0)))
            .child(always)
            .child(
                row()
                    .flex_wrap()
                    .gap(px(tight(12.0)))
                    .child(part(0, "From", from, cx))
                    .child(part(1, "to", to, cx)),
            )
    }

    fn announcement_lines(&self, cx: &mut Context<Self>) -> Div {
        let part = column().child(self.switch_row(alarms::SPEAK, alarms::SPEAK, cx));
        let missing = (!self.has_voice()).then(|| {
            dim(self.voice_words())
                .py(px(tight(6.0)))
                .text_size(px(small()))
                .whitespace_normal()
        });
        if !self.is_on(alarms::SPEAK) {
            return part.children(missing);
        }
        part.children(missing)
            .child(self.option_row(alarms::WHOM, alarms::WHOM, cx))
            .child(self.option_row("Before it rises", alarms::SOON, cx))
            .child(self.switch_row(alarms::UP, alarms::UP, cx))
            .child(self.switch_row(alarms::HIGHEST, alarms::HIGHEST, cx))
            .child(self.switch_row(alarms::SETS, alarms::SETS, cx))
            .child(self.option_row(alarms::WHERE, alarms::WHERE, cx))
            .child(self.option_row(alarms::VOICE_VOLUME, alarms::VOICE_VOLUME, cx))
            .child(row().pt(px(tight(8.0))).child(
                chip("try voice", "Try the voice", false).on_click(Self::act(cx, Self::try_voice)),
            ))
    }

    pub fn show_alarms(&mut self) {
        self.show(Screen::Satellites);
        self.leave_signal();
        self.close_dialog();
        match self.phone.on {
            true => self.open_alarm_page(),
            false => {
                self.tablet.leave();
                self.tablet.opener = "alarms";
                self.tablet.open(Sheet::SatAlarms);
            }
        }
    }
}
