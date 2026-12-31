// SPDX-License-Identifier: MPL-2.0
use super::*;
use crate::{
    log_window::buttons,
    theme::*,
    words::{Language, prelude::*, raw},
};
use gpui::{Context, Div, ImageSource, SharedString, div, img, px, rgb};

impl Station {
    pub(crate) fn open_bin(&mut self, group: &str, value: &str) {
        self.log.recap.detail = Some((group.into(), value.into()));
        self.log.recap.page = 0;
        self.scroll_up("Statistics");
    }
}

fn choices(
    labels: &[&'static str],
    active: usize,
    cx: &mut Context<Station>,
    change: fn(&mut Recap, usize),
) -> Div {
    buttons(
        labels
            .iter()
            .enumerate()
            .map(|(i, &label)| {
                button(label, label, i == active).on_click(Station::act(cx, move |s| {
                    let r = &mut s.log.recap;
                    r.detail = None;
                    change(r, i)
                }))
            })
            .collect::<Vec<_>>(),
    )
}

impl Station {
    pub(crate) fn stats_part(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let r = &self.log.recap;
        let nav = choices(
            &["Analytics", "My radio recap"],
            usize::from(r.share),
            cx,
            |r, i| r.share = i == 1,
        )
        .child(div().flex_1())
        .child(
            button("stats tools", "Logbook tools", r.tools).on_click(Self::act(cx, |s| {
                s.log.alone = false;
                // From the page of the logbook it opens the window with all its parts.
                match s.dialog == Some(crate::station::Dialog::Log) {
                    true => s.log.recap.tools = !s.log.recap.tools,
                    false => s.open_log_tools(1),
                }
            })),
        );
        let periods = choices(&PERIODS, r.period, cx, |r, i| {
            r.period = i;
            r.offset = 0
        });
        let mut parts = vec![nav, periods];
        if !self.contacts.is_empty() && self.contacts_shown().len() < self.contacts.len() {
            parts.push(dim("Visible log entries only"));
        }
        if self.contacts.is_empty() {
            parts.push(
                buttons([
                    button("sample recap", "Sample data", r.sample).on_click(Self::act(cx, |s| {
                        s.log.recap.detail = None;
                        s.log.recap.sample = !s.log.recap.sample
                    })),
                ])
                .when(r.sample, |d| {
                    d.child(choices(
                        &ORIGINS.map(|(city, _)| city),
                        r.origin,
                        cx,
                        |r, i| r.origin = i,
                    ))
                }),
            );
        }
        if r.period == 5 {
            parts.push(row().gap(px(10.)).children([START, END].map(|key| {
                column()
                    .flex_1()
                    .gap(px(4.))
                    .child(dim(key))
                    .child(self.field(key, "YYYY-MM-DD", cx))
            })));
        }
        let Some(span) = Span::new(
            Utc::now().date_naive(),
            r.period,
            r.offset,
            self.text(START),
            self.text(END),
        ) else {
            parts.push(dim("Enter a valid date range."));
            return parts;
        };
        if (1..=4).contains(&r.period) {
            parts.push(
                row()
                    .gap(px(10.))
                    .child(
                        button("older", "‹", false)
                            .named("Previous period")
                            .on_click(Self::act(cx, |s| {
                                s.log.recap.offset -= 1;
                                s.log.recap.detail = None
                            })),
                    )
                    .child(bold(raw(span.label())))
                    .child(
                        button("newer", "›", false)
                            .named("Next period")
                            .on_click(Self::act(cx, |s| {
                                s.log.recap.offset += 1;
                                s.log.recap.detail = None
                            })),
                    ),
            );
        }
        let data = self.recap_report(span);
        if data.stats.contacts == 0 {
            parts.push(
                column()
                    .p(px(28.))
                    .gap(px(12.))
                    .items_center()
                    .child(icon("stats", 38., hue().text_dim))
                    .child(bold("No contacts in this period"))
                    .child(dim("Check the date range and logbook filters.")),
            );
        } else if r.share {
            parts.push(self.share_panel(data, cx));
        } else {
            if let Some(detail) = &r.detail {
                parts.push(self.detail_panel(&data, detail, cx));
                return parts;
            }
            let (summary_head, mut charts) = self.analysis(&data.stats, cx);
            parts.push(summary_head);
            let mut summary = buttons([]);
            let mut facts = Vec::new();
            if let Some(n) = data.previous {
                facts.push((
                    "Previous period",
                    format!("{n} ({:+})", data.stats.contacts as i64 - n as i64),
                ))
            }
            if let Some(km) = data.longest {
                facts.push(("Longest contact", format!("{km} km")));
                facts.push((
                    "Total distance",
                    format!("{} km · {} QSO", data.total, data.measured),
                ));
            }
            if let Some((band, _)) = data.stats.bands.iter().max_by_key(|v| v.1) {
                facts.push(("Top band", band.clone()))
            }
            if let Some((mode, _)) = data.stats.modes.first() {
                facts.push(("Top mode", mode.clone()))
            }
            for (label, v) in facts {
                summary = summary.child(
                    column()
                        .min_w(px(130.))
                        .flex_1()
                        .gap(px(3.))
                        .child(dim(label))
                        .child(bold(raw(v))),
                )
            }
            parts.push(summary);
            let intervals = ["Daily", "Weekly", "Monthly", "Yearly"];
            let bin = r.interval.unwrap_or(if r.period == 2 || r.period == 3 {
                0
            } else if data.stats.years.len() > 2 {
                3
            } else {
                2
            });
            let series = data.series(bin);
            charts.insert(
                0,
                column()
                    .gap(px(6.))
                    .child(choices(&intervals, bin, cx, |r, i| r.interval = Some(i)))
                    .child(crate::log_window::pillars(intervals[bin], &series, cx)),
            );
            if !data.routes.is_empty() {
                let map = cached(&r.map, data.clone(), || poster::map(&data));
                if let Some(image) = map.as_ref() {
                    let width = (self.window.0 - 80.).clamp(180., 420.);
                    let mut area = buttons([]).gap(px(18.)).child(
                        img(ImageSource::Render(image.clone()))
                            .w(px(width))
                            .h(px(width / 2.))
                            .rounded(px(10.)),
                    );
                    if self.window.0 >= 950. {
                        area =
                            area.child(column().flex_1().gap(px(12.)).children(charts.drain(..2)))
                    }
                    parts.push(area);
                }
            }
            if let Some(calendar) = data.calendar(cx).filter(|_| data.days.len() > 1) {
                parts.push(calendar);
            }
            parts.extend(charts);
        }
        parts
    }

    fn detail_panel(
        &self,
        data: &Report,
        (group, value): &(String, String),
        cx: &mut Context<Self>,
    ) -> Div {
        let r = &self.log.recap;
        let key = r.data.borrow().as_ref().unwrap().0.clone();
        let rows = cached(&r.matches, (key, group.clone(), value.clone()), || {
            let entries = if data.sample {
                samples(r.origin)
            } else {
                self.entries_at(self.contacts_shown())
            };
            entries
                .iter()
                .filter(|c| {
                    data.span.contains(c.date().parse().ok()) && matches_bin(c, group, value)
                })
                .map(|c| {
                    format!(
                        "{}  {}   {}   {}   {}",
                        c.date(),
                        c.time(),
                        c.get("CALL"),
                        c.band(),
                        c.mode()
                    )
                })
                .collect()
        });
        let page = r.page.min(rows.len().saturating_sub(1) / 20);
        column()
            .gap(px(8.))
            .child(buttons([
                button("close bin", "Back", false)
                    .on_click(Self::act(cx, |s| s.log.recap.detail = None)),
                button("prev bin", "‹", false)
                    .named("Previous")
                    .on_click(Self::act(cx, move |s| {
                        s.log.recap.page = page.saturating_sub(1)
                    })),
                button("next bin", "›", false)
                    .named("Next")
                    .on_click(Self::act(cx, move |s| s.log.recap.page = page + 1)),
            ]))
            .child(bold("Matching contacts"))
            .child(dim(raw(format!(
                "{} · {} · {} QSO",
                crate::words::t(group.clone()),
                value,
                rows.len()
            ))))
            .children(
                rows.iter()
                    .skip(page * 20)
                    .take(20)
                    .map(|v| div().child(raw(v))),
            )
    }

    fn share_panel(&self, data: Rc<Report>, cx: &mut Context<Self>) -> Div {
        let r = &self.log.recap;
        let mut o = r.options;
        let lang = *o.language.get_or_insert(match crate::words::language() {
            Language::English => 0,
            Language::German => 1,
            Language::Turkish => 2,
        });
        let picture = cached(&r.poster, (data.clone(), o), || poster::make(&data, o));
        let Ok(p) = picture.as_ref() else {
            return dim("Could not create the picture.");
        };
        let h = poster::HEIGHTS[o.shape] as f32;
        let extra = if r.period == 5 {
            65.
        } else if r.period == 0 {
            0.
        } else {
            42.
        };
        let available = (self.window.1 - 255. - extra).clamp(320., 605.);
        let width = (self.window.0 - 80.)
            .clamp(140., 460.)
            .min(available * 1080. / h);
        let preview = img(ImageSource::Render(p.preview.clone()))
            .w(px(width))
            .h(px(width * h / 1080.))
            .flex_none();
        let mut settings = column()
            .gap(px(10.))
            .min_w(px(220.))
            .flex_1()
            .p(px(16.))
            .rounded(px(12.))
            .bg(rgb(hue().header))
            .child(bold("Theme"))
            .child(choices(&["Aurora", "Topographic"], o.theme, cx, |r, i| {
                r.options.theme = i
            }))
            .child(bold(raw(format!("1080 × {h} px"))))
            .child(choices(
                &["Story", "Portrait", "Square"],
                o.shape,
                cx,
                |r, i| r.options.shape = i,
            ))
            .child(bold("Language"))
            .child(choices(
                &["English", "Deutsch", "Türkçe"],
                lang,
                cx,
                |r, i| r.options.language = Some(i),
            ))
            .child(bold("Privacy"))
            .child(dim("Names and other stations’ callsigns are hidden."));
        if data.stats.own.len() == 1 {
            settings = settings.child(buttons([button(
                "show call",
                "Show my callsign",
                o.show_call,
            )
            .on_click(Self::act(cx, move |s| {
                s.log.recap.options.show_call = !o.show_call
            }))]));
        }
        if o.theme == 1 && !data.routes.is_empty() {
            settings = settings.child(buttons([button(
                "show routes",
                "Show approximate routes",
                o.routes,
            )
            .on_click(Self::act(cx, move |s| {
                s.log.recap.options.routes = !o.routes
            }))]));
        }
        if o.theme == 1 && data.routes.is_empty() {
            settings = settings.child(dim("Routes need both station grids in the log."));
        }
        let save = picture.clone();
        settings = settings.child(buttons([
            button("save recap", "Save PNG", true).on_click(Self::act(cx, move |s| {
                if let Ok(p) = save.as_ref() {
                    s.tell(p.save());
                }
            })),
            button("copy recap", "Copy image", false).on_click(cx.listener(
                move |s, _: &gpui::ClickEvent, _, cx| {
                    cx.stop_propagation();
                    if let Ok(p) = picture.as_ref() {
                        match p.png() {
                            Ok(bytes) => {
                                let image = gpui::Image::from_bytes(gpui::ImageFormat::Png, bytes);
                                cx.write_to_clipboard(gpui::ClipboardItem::new_image(&image));
                                s.say("Copied");
                            }
                            Err(e) => s.say(e),
                        }
                    }
                    cx.notify();
                },
            )),
        ]));
        if desk() {
            settings = settings.child(buttons([button("recap folder", "Open folder", false)
                .on_click(cx.listener(|s, _: &gpui::ClickEvent, _, cx| {
                    cx.stop_propagation();
                    match crate::files::folder(crate::files::Folder::Pictures) {
                        Ok(path) => match std::fs::create_dir_all(&path) {
                            Ok(()) => crate::files::show(&path, cx),
                            Err(e) => s.say(e.to_string()),
                        },
                        Err(e) => s.say(e),
                    }
                    cx.notify();
                }))]));
        }
        buttons([]).gap(px(22.)).child(preview).child(settings)
    }
}

fn matches_bin(c: &Contact, group: &str, value: &str) -> bool {
    use perfect_sdr_logbook::ModeGroup;
    match group {
        "Daily" => c.date() == value,
        "Weekly" => c
            .date()
            .parse::<NaiveDate>()
            .is_ok_and(|d| monday(d).to_string() == value),
        "Monthly" | "Yearly" => c.date().starts_with(value),
        "Hours, UTC" => c.time().starts_with(value),
        "Bands" => c.band() == value,
        "Kinds" => match c.mode_group() {
            ModeGroup::Cw => value == "Morse",
            ModeGroup::Phone => value == "Voice",
            ModeGroup::Data => value == "Data",
        },
        "Modes" => c.mode() == value,
        "Countries" => c.get("COUNTRY") == value,
        "Continents" => c.get("CONT").to_uppercase() == value,
        "Satellites" => c.get("SAT_NAME") == value,
        "Contests" => c.get("CONTEST_ID") == value,
        "My callsigns" => c.get("STATION_CALLSIGN").to_uppercase() == value,
        _ => c.get("CALL").to_uppercase() == value,
    }
}

fn monday(day: NaiveDate) -> NaiveDate {
    day - Days::new(day.weekday().num_days_from_monday().into())
}

impl Report {
    fn series(&self, bin: usize) -> Vec<(String, usize)> {
        if bin == 3 {
            return self.stats.years.clone();
        }
        if bin == 2 {
            return self.stats.months.clone();
        }
        let Some((&last, _)) = self.days.last_key_value() else {
            return vec![];
        };
        let (step, end, n) = if bin == 1 {
            (7, monday(last), 52)
        } else {
            (1, last, 31)
        };
        let n = match self.span {
            Span::Dates(start, _) => n.min(
                ((end - if step == 7 { monday(start) } else { start }).num_days() as u64) / step
                    + 1,
            ),
            Span::All => n,
        };
        (0..n)
            .rev()
            .map(|i| {
                let d = end - Days::new(i * step);
                let sum = self
                    .days
                    .range(d..d + Days::new(step))
                    .map(|(_, n)| n)
                    .sum();
                (d.to_string(), sum)
            })
            .collect()
    }

    fn calendar(&self, cx: &mut Context<Station>) -> Option<Div> {
        let last = match self.span {
            Span::All => *self.days.last_key_value()?.0,
            Span::Dates(_, end) => end,
        };
        let first = match self.span {
            Span::Dates(start, _) => start.max(last - Days::new(365)),
            Span::All => last - Days::new(364),
        };
        let max = self.days.values().max().copied().unwrap_or(1) as f32;
        let mut weeks = row().gap(px(2.));
        let mut day = monday(first);
        while day <= last {
            let mut week = column().flex_1().gap(px(2.));
            for _ in 0..7 {
                let n = self.days.get(&day).copied().unwrap_or(0);
                let cell = div().h(px(9.)).rounded(px(2.));
                week = if n > 0 {
                    let date = day.to_string();
                    week.child(
                        cell.id(SharedString::from(format!("day {day}")))
                            .named(raw(format!("{day} · {n} QSO")))
                            .bg(rgb(hue().mark))
                            .opacity(0.35 + 0.65 * n as f32 / max)
                            .cursor_pointer()
                            .on_click(Station::act(cx, move |s| s.open_bin("Daily", &date))),
                    )
                } else {
                    week.child(cell.when(day >= first && day <= last, |d| d.bg(rgb(hue().line))))
                };
                day = day.succ_opt()?;
            }
            weeks = weeks.child(week);
        }
        Some(
            column()
                .gap(px(7.))
                .child(bold("Activity calendar"))
                .child(weeks)
                .child(dim(raw(format!("{first} – {last}")))),
        )
    }
}
