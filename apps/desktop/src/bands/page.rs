// SPDX-License-Identifier: MPL-2.0

//! The band layouts in the settings: choosing, copying and changing them. The same on every device.

use gpui::{AnyElement, Context, Div, div, px, rgb};

use super::*;
use crate::picked::{Picked, Saved};
use crate::records::{Ask, FileWish};
use crate::theme::*;
use crate::words::prelude::*;

const LAYOUT_NAME: &str = "Name of the layout";
const NAME: &str = "Name of the band";
const FROM: &str = "Begins at, kHz";
const TO: &str = "Ends at, kHz";
const HOME: &str = "First frequency, kHz";
const PARTS: &str = "Parts of the band";

/// What is typed here, which is nothing to remember.
pub const TYPED: [&str; 6] = [LAYOUT_NAME, NAME, FROM, TO, HOME, PARTS];

/// The band that is being changed.
#[derive(Default)]
pub struct Page {
    editing: Option<usize>,
    mode: Option<Mode>,
    service: bool,
}

fn khz(hz: f64) -> String {
    format!("{}", (hz * 10.0).round() / 1e4)
}

impl Station {
    /// Fills the fields with this band of the chosen layout, or closes them.
    pub fn edit_band(&mut self, index: Option<usize>) {
        let layout = self.band_layout();
        let band = index.and_then(|i| layout.bands.get(i));
        self.bands.page.editing = index.filter(|_| band.is_some());
        let Some(band) = band else { return };
        for (field, text) in [
            (NAME, band.name.clone()),
            (FROM, khz(band.from)),
            (TO, khz(band.to)),
            (HOME, khz(band.home)),
            (PARTS, band.parts()),
        ] {
            self.texts.insert(field, text);
        }
        (self.bands.page.mode, self.bands.page.service) = (Some(band.mode), band.service);
    }

    /// Adds a band where the receiver is, and opens it.
    fn add_band(&mut self) {
        let hz = self
            .receiver()
            .map_or(7.1e6, |r| (r.frequency / 1e5).floor() * 1e5);
        let mode = self.receiver().map_or(Mode::Lsb, |r| r.mode);
        let mut index = 0;
        let result = self.change_bands(|all| {
            let names = (1..).map(|i| format!("Band {i}"));
            let mut names = names.filter(|n| !all.iter().any(|b| b.name == *n));
            index = all.len();
            all.push(Band {
                name: names.next().unwrap_or_default(),
                from: hz,
                to: hz + 1e5,
                mode,
                home: hz + 5e4,
                on: true,
                service: false,
                segments: Vec::new(),
            });
        });
        match result {
            Ok(()) => self.edit_band(Some(index)),
            Err(e) => self.say(e),
        }
    }

    /// Keeps what is in the fields.
    pub fn save_typed_band(&mut self) {
        let result = self.keep_typed_band();
        if self.tell(result) {
            self.bands.page.editing = None;
        }
    }

    fn keep_typed_band(&mut self) -> Result<String, String> {
        let index = self.bands.page.editing.ok_or("No band is open")?;
        let number = |field: &'static str| {
            let text = self.text(field).trim().replace(',', ".");
            let khz = text.parse::<f64>().ok().filter(|n| n.is_finite());
            khz.map(|k| (k * 1e4).round() / 10.0)
                .ok_or(format!("{field}: this is not a frequency"))
        };
        let new = Band {
            name: self.text(NAME).trim().into(),
            from: number(FROM)?,
            to: number(TO)?,
            home: number(HOME)?,
            segments: read_parts(self.text(PARTS))?,
            mode: self.bands.page.mode.unwrap_or(Mode::Usb),
            service: self.bands.page.service,
            on: true,
        };
        let layout = self.band_layout();
        let mut others = layout.bands.iter().enumerate().filter(|(i, _)| *i != index);
        if others.any(|(_, b)| b.name.eq_ignore_ascii_case(&new.name)) {
            return Err(format!("There is already a band {}", raw(&new.name)));
        }
        let name = new.name.clone();
        self.change_bands(|all| {
            if let Some(band) = all.get_mut(index) {
                *band = Band { on: band.on, ..new };
            }
        })?;
        Ok(format!("{} is saved", raw(name)))
    }

    /// Enter was pressed in one of the fields.
    pub fn band_typed(&mut self, field: &'static str) {
        match field {
            LAYOUT_NAME => self.rename_typed_layout(),
            _ => self.save_typed_band(),
        }
    }

    pub fn rename_typed_layout(&mut self) {
        let result = self.rename_band_layout(&self.text(LAYOUT_NAME).to_string());
        self.tell(result);
    }

    pub fn rename_band_layout(&mut self, new: &str) -> Result<String, String> {
        if !self.has_own_band_layout() {
            return Err("Copy this layout first. Those of the app stay as they are".into());
        }
        let mut layout = (*self.band_layout()).clone();
        let old = std::mem::replace(&mut layout.name, new.trim().into());
        self.save_band_layout(Some(&old), layout)?;
        Ok(format!("Renamed to {}", raw(new.trim())))
    }

    /// Everything about layouts in one piece.
    pub fn band_layouts(&self, cx: &mut Context<Self>) -> Div {
        let own = self.own_band_layouts();
        let chosen = self.text(CHOSEN);
        let layout = self.band_layout();
        let itself = self.band_layout_is_by_itself();
        let choose = |id: String,
                      title: gpui::SharedString,
                      name: String,
                      on: bool,
                      cx: &mut Context<Self>| {
            button(gpui::SharedString::from(format!("layout {id}")), title, on).on_click(Self::act(
                cx,
                move |s| {
                    let result = s.choose_band_layout(&name);
                    s.or_say(result);
                },
            ))
        };
        let mut chips = vec![choose(
            String::new(),
            BY_ITSELF.into(),
            String::new(),
            itself,
            cx,
        )];
        for (name, title) in shipped()
            .iter()
            .map(|l| (&l.name, l.name.clone().into()))
            .chain(own.iter().map(|l| (&l.name, raw(&l.name))))
        {
            let on = !itself && name == chosen;
            chips.push(choose(name.clone(), title, name.clone(), on, cx));
        }
        let mine = self.has_own_band_layout();
        let deeds: [(&'static str, fn(&mut Self)); 4] = [
            ("New", |s| {
                let result = s
                    .new_band_layout(None)
                    .map(|n| format!("{} is made and in use", raw(n)));
                s.tell(result);
            }),
            ("Copy", |s| {
                let result = s
                    .copy_band_layout(None)
                    .map(|n| format!("{} is made and in use", raw(n)));
                s.tell(result);
            }),
            ("Import", |s| {
                s.file_wish = Some(FileWish::Read(Picked::BandLayout))
            }),
            ("Export", |s| {
                s.file_wish = Some(FileWish::Write(Saved::BandLayout))
            }),
        ];
        let deeds = deeds.map(|(name, run)| {
            button(
                gpui::SharedString::from(format!("{name} layout")),
                name,
                false,
            )
            .on_click(Self::act(cx, run))
        });
        let soft = |text: gpui::SharedString| div().text_color(rgb(hue().text_soft)).child(text);
        let title = match mine {
            true => raw(&layout.name),
            false => layout.name.clone().into(),
        };
        column()
            .w_full()
            .gap(px(8.0))
            .child(row().flex_wrap().gap(px(5.0)).children(chips))
            .child(row().flex_wrap().gap(px(5.0)).children(deeds))
            .child(soft(format!("In use: {title}").into()))
            .when(mine, |d| {
                let name = layout.name.clone();
                d.child(
                    row()
                        .flex_wrap()
                        .gap(px(5.0))
                        .child(div().flex_1().min_w(px(150.0)).child(self.field(
                            LAYOUT_NAME,
                            "Another name",
                            cx,
                        )))
                        .child(
                            button("rename layout", "Rename", false)
                                .on_click(Self::act(cx, Self::rename_typed_layout)),
                        )
                        .child(
                            button("delete layout", "Delete", false)
                                .on_click(Self::act(cx, move |s| {
                                    s.ask(Ask::DeleteBandLayout(name.clone()))
                                })),
                        ),
                )
            })
            .when(!mine, |d| {
                d.child(soft("Copy this layout to change it.".into()))
            })
            .child(self.label("Bands of the layout", "Bands of the layout", cx))
            .child(
                column()
                    .w_full()
                    .children(self.band_lines(&layout, mine, cx)),
            )
            .when(mine, |d| {
                d.child(row().child(
                    button("add band", "Add a band", false).on_click(Self::act(cx, Self::add_band)),
                ))
            })
    }

    fn band_lines(&self, layout: &Layout, mine: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let count = layout.bands.len();
        let mut lines = Vec::new();
        for (i, band) in layout.bands.iter().enumerate() {
            let title = band.title();
            let small = |id: &'static str, picture: &'static str, what: &str| {
                row()
                    .id((id, i))
                    .flex_none()
                    .justify_center()
                    .size(px(tap(26.0)))
                    .cursor_pointer()
                    .child(icon(picture, 15.0, hue().text_soft))
                    .named(format!("{what}, {title}"))
            };
            let arrow = |id: &'static str, sign: &'static str, what: &str| {
                row()
                    .id((id, i))
                    .flex_none()
                    .justify_center()
                    .size(px(tap(26.0)))
                    .cursor_pointer()
                    .text_color(rgb(hue().text_soft))
                    .child(sign)
                    .named(format!("{what}, {title}"))
            };
            let swap = |a: usize, b: usize| {
                move |s: &mut Self| {
                    let result = s.change_bands(|all| {
                        if a.max(b) < all.len() {
                            all.swap(a, b)
                        }
                    });
                    s.edit_band(None);
                    s.or_say(result);
                }
            };
            let tick = checkbox(("band on", i), band.on)
                .named(format!("Button, {title}"))
                .on_click(Self::act(cx, move |s| {
                    let result = s.change_bands(|all| {
                        if let Some(band) = all.get_mut(i) {
                            band.on = !band.on;
                        }
                    });
                    s.or_say(result);
                }));
            let about = format!(
                "{} to {} kHz, {}",
                khz(band.from),
                khz(band.to),
                band.mode.label()
            );
            let words = column()
                .flex_1()
                .min_w_0()
                .child(div().truncate().child(title.clone()))
                .child(
                    div()
                        .truncate()
                        .text_size(px(crate::theme::small()))
                        .text_color(rgb(hue().text_dim))
                        .child(about),
                );
            let line = row()
                .w_full()
                .gap(px(6.0))
                .py(px(4.0))
                .border_t_1()
                .border_color(rgb(hue().line));
            let line = match mine {
                false => line.child(words).when(!band.on, |d| {
                    d.child(div().text_color(rgb(hue().text_dim)).child("No button"))
                }),
                true => line
                    .child(tick)
                    .child(words)
                    .when(i > 0, |d| {
                        d.child(
                            arrow("band up", "\u{25b4}", "Up")
                                .on_click(Self::act(cx, swap(i, i - 1))),
                        )
                    })
                    .when(i + 1 < count, |d| {
                        d.child(
                            arrow("band down", "\u{25be}", "Down")
                                .on_click(Self::act(cx, swap(i, i + 1))),
                        )
                    })
                    .child(small("change band", "edit", "Change").on_click(Self::act(
                        cx,
                        move |s| {
                            let open = s.bands.page.editing == Some(i);
                            s.edit_band(Some(i).filter(|_| !open));
                        },
                    )))
                    .child(small("remove band", "trash", "Remove").on_click(Self::act(
                        cx,
                        move |s| {
                            let result = s.change_bands(|all| {
                                if i < all.len() {
                                    all.remove(i);
                                }
                            });
                            s.edit_band(None);
                            s.or_say(result);
                        },
                    ))),
            };
            lines.push(line.into_any_element());
            if mine && self.bands.page.editing == Some(i) {
                lines.push(self.band_fields(cx).into_any_element());
            }
        }
        lines
    }

    /// What can be changed about the open band.
    fn band_fields(&self, cx: &mut Context<Self>) -> Div {
        let page = &self.bands.page;
        let field = |name: &'static str, empty: &'static str, cx: &mut Context<Self>| {
            column()
                .flex_1()
                .min_w(px(110.0))
                .gap(px(3.0))
                .child(self.label(name, name, cx).text_color(rgb(hue().text_dim)))
                .child(self.field(name, empty, cx))
        };
        let modes = Mode::ALL.map(|m| {
            button(
                gpui::SharedString::from(format!("usual {}", m.label())),
                m.label(),
                Some(m) == page.mode,
            )
            .on_click(Self::act(cx, move |s| s.bands.page.mode = Some(m)))
        });
        let kinds = [("Amateur band", false), ("Only received", true)].map(|(name, service)| {
            button(name, name, page.service == service)
                .on_click(Self::act(cx, move |s| s.bands.page.service = service))
        });
        column()
            .w_full()
            .gap(px(8.0))
            .py(px(8.0))
            .child(
                row()
                    .flex_wrap()
                    .items_end()
                    .gap(px(6.0))
                    .child(field(NAME, "40 m", cx))
                    .child(field(FROM, "7000", cx))
                    .child(field(TO, "7200", cx))
                    .child(field(HOME, "7100", cx)),
            )
            .child(row().flex_wrap().gap(px(5.0)).children(modes))
            .child(row().flex_wrap().gap(px(5.0)).children(kinds))
            .child(field(PARTS, "7000-7040 CW, 7040-7200 All", cx).flex_none())
            .child(
                row()
                    .gap(px(5.0))
                    .child(
                        button("save band", "Save", MAIN)
                            .on_click(Self::act(cx, Self::save_typed_band)),
                    )
                    .child(
                        button("cancel band", "Cancel", false)
                            .on_click(Self::act(cx, |s| s.edit_band(None))),
                    ),
            )
    }

    /// Band and part under the frequency, in a color of its own outside of the bands.
    pub fn band_sign(&self, radio: bool) -> Option<Div> {
        let (words, outside) = self.band_words(radio)?;
        let color = if outside {
            hue().transmit
        } else {
            hue().text_soft
        };
        Some(
            row()
                .flex_none()
                .gap(px(5.0))
                .truncate()
                .text_size(px(crate::theme::small()))
                .text_color(rgb(color))
                .children(outside.then(|| {
                    div()
                        .flex_none()
                        .size(px(8.0))
                        .rounded(px(4.0))
                        .bg(rgb(color))
                }))
                .child(div().min_w_0().truncate().child(words)),
        )
    }
}
