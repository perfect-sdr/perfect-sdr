// SPDX-License-Identifier: MPL-2.0

//! Changing the page: what is shown, in which order and group, own buttons and sets of sliders. Everything is done with
//! buttons, so it works with a finger and with the keyboard too.

use gpui::Context;
use perfect_sdr_rig::Kind;

use super::*;
use crate::records::FileWish;
use crate::transceiver::face::{BUTTON, BUTTON_COMMAND, GROUP, List, SET, label_of};
use crate::transceiver::layout::{Deed, Item, MOST_SETS, Style, TOP, part_label};

impl Station {
    /// The sets of sliders, and the way to change the page.
    pub(super) fn rig_layout_line(&self, layout: &Layout, cx: &mut Context<Self>) -> Div {
        let editing = self.face.editing;
        let choose =
            |id: SharedString, label: SharedString, set: Option<usize>, cx: &mut Context<Self>| {
                chip(id, label, layout.set == set)
                    .h(px(tight(34.0)))
                    .on_click(Self::act(cx, move |s| s.change_layout(|l| l.set = set)))
            };
        let mut sets = vec![choose("all sliders".into(), "All".into(), None, cx)];
        sets.extend(layout.sets.iter().enumerate().map(|(i, set)| {
            let id = SharedString::from(format!("sliders {i}"));
            choose(id, label_of(&set.name), Some(i), cx)
        }));
        let edit = chip(
            "change the page",
            if editing { "Done" } else { "Change this page" },
            if editing { MAIN } else { Lit::No },
        )
        .h(px(tight(34.0)))
        .on_click(Self::act(cx, move |s| s.edit_layout(!editing)));
        // What was hidden with its own button comes back with one too.
        let hidden = layout.is_hidden(BARS) && !editing;
        let bars = hidden.then(|| {
            chip("show the bars", "Tuning bars", false)
                .h(px(tight(34.0)))
                .on_click(Self::act(cx, |s| s.show_rig_part(BARS, true)))
        });
        row()
            .flex_none()
            .flex_wrap()
            .px(px(tight(4.0)))
            .gap(px(tight(7.0)))
            .child(dim("Sliders").mr(px(tight(4.0))))
            .children(self.info("Sets of sliders", cx))
            .children(sets)
            .child(div().flex_1())
            .children(bars)
            .children(self.info("Layout of the page", cx))
            .child(edit)
    }

    /// What concerns the whole page.
    pub(super) fn rig_arrange(&self, layout: &Layout, cx: &mut Context<Self>) -> Stateful<Div> {
        let deed = |label: &'static str, cx: &mut Context<Self>, run: fn(&mut Self)| {
            chip(label, label, false).on_click(Self::act(cx, run))
        };
        let top = TOP.map(|(part, name)| {
            let shown = !layout.is_hidden(part);
            chip(SharedString::from(format!("show {part}")), name, shown)
                .on_click(Self::act(cx, move |s| s.show_rig_part(part, !shown)))
        });
        let group = row()
            .items_stretch()
            .gap(px(tight(8.0)))
            .child(
                self.named_field("New group", GROUP, "Name", cx)
                    .flex_1()
                    .min_w_0(),
            )
            .child(
                deed("Add group", cx, |s| {
                    let name = s.text(GROUP).to_string();
                    let done = s.change_layout(|l| l.add_group(&name));
                    if done.is_ok() {
                        s.texts.insert(GROUP, String::new());
                    }
                    s.or_say(done);
                })
                .h_auto(),
            );
        let set = row()
            .items_stretch()
            .gap(px(tight(8.0)))
            .child(
                self.named_field("Set of sliders", SET, "Name", cx)
                    .flex_1()
                    .min_w_0(),
            )
            .child(
                deed("Add set", cx, |s| {
                    let name = s.text(SET).to_string();
                    let done = s.change_layout(|l| l.add_set(&name));
                    if done.is_ok() {
                        s.texts.insert(SET, String::new());
                    }
                    s.or_say(done);
                })
                .h_auto(),
            )
            .when(layout.set.is_some(), |d| {
                d.child(
                    deed("Rename set", cx, |s| {
                        let name = crate::transceiver::layout::named(s.text(SET));
                        let done = name.map(|name| {
                            s.change_layout(|l| {
                                if let Some(set) = l.set.and_then(|i| l.sets.get_mut(i)) {
                                    set.name = name;
                                }
                            });
                            s.texts.insert(SET, String::new());
                        });
                        s.or_say(done);
                    })
                    .h_auto(),
                )
                .child(
                    deed("Delete set", cx, |s| {
                        s.change_layout(|l| {
                            if let Some(i) = l.set.take().filter(|i| *i < l.sets.len()) {
                                l.sets.remove(i);
                            }
                        })
                    })
                    .h_auto(),
                )
            });
        let sets = match layout.set {
            None => format!(
                "Choose a set above to say which sliders it has. There can be {MOST_SETS} sets."
            ),
            Some(_) => "Every slider below has a button that puts it into the chosen set.".into(),
        };
        let narrow = self.rig_width() < wide(700.0);
        let fields = match narrow {
            true => column().gap(px(tight(8.0))).child(group).child(set),
            false => row()
                .items_start()
                .gap(px(tight(16.0)))
                .child(div().flex_1().min_w_0().child(group))
                .child(div().flex_1().min_w_0().child(set)),
        };
        card()
            .id("change of the page")
            .flex_none()
            .px(px(tight(16.0)))
            .child(headline("Change this page"))
            .child(wrap([
                chip("new own button", "New button", self.face.draft.is_some())
                    .on_click(Self::act(cx, |s| s.begin_button(None))),
                deed("Save as a file", cx, |s| {
                    s.file_wish = Some(FileWish::SaveRadioLayout)
                }),
                deed("Load from a file", cx, |s| {
                    s.file_wish = Some(FileWish::LoadRadioLayout)
                }),
                deed("As at the beginning", cx, Self::reset_layout),
            ]))
            .children(self.rig_draft(cx))
            .child(above("At the top"))
            .child(wrap(top))
            .child(fields)
            .child(dim(sets).text_size(px(small())))
    }

    /// The form for an own button.
    fn rig_draft(&self, cx: &mut Context<Self>) -> Option<Div> {
        let draft = self.face.draft.as_ref()?;
        let does = match &draft.deed {
            None => "Choose".to_string(),
            Some(Deed::Mode(name)) => format!("Mode: {name}"),
            Some(Deed::Macro(name)) => format!("Macro: {name}"),
            Some(Deed::Command(_)) => "A command that I type".into(),
            Some(Deed::Set(name, value)) => match self.rig_control(name) {
                Some(c) => {
                    let words = crate::transceiver::panel::shown(&c.kind, *value);
                    format!("{}: {words}", c.label)
                }
                None => name.clone(),
            },
        };
        let key = "deed of the button";
        let does = chip(key, "", false)
            .h(px(tight(54.0)))
            .child(format!("{does} {DOWN}"))
            .named("What the button does")
            .valued(does);
        let does = self.rig_list_button(key, List::Deed, does, cx);
        let styles = Style::ALL.map(|style| {
            let on = draft.style == style;
            let id = SharedString::from(format!("style {}", style.label()));
            super::groups::styled(chip(id, style.label(), false), style, on)
                .pressed(on)
                .when(on && style == Style::Plain, |d| {
                    d.border_2().border_color(rgb(hue().text_strong))
                })
                .on_click(Self::act(cx, move |s| {
                    if let Some(draft) = &mut s.face.draft {
                        draft.style = style;
                    }
                }))
        });
        let typed = matches!(draft.deed, Some(Deed::Command(_)));
        let new = draft.place.is_none();
        let keep = chip(
            "keep the button",
            if new {
                "Add the button"
            } else {
                "Change the button"
            },
            MAIN,
        )
        .on_click(Self::act(cx, |s| {
            let done = s.finish_button();
            s.or_say(done);
        }));
        Some(
            column()
                .gap(px(tight(8.0)))
                .p(px(tight(12.0)))
                .rounded(px(tight(10.0)))
                .bg(rgb(hue().header))
                .child(
                    row()
                        .flex_wrap()
                        .gap(px(tight(8.0)))
                        .child(does)
                        .child(
                            self.named_field("Text on the button", BUTTON, "LSB", cx)
                                .w(px(wide(220.0))),
                        )
                        .children(typed.then(|| {
                            self.named_field("Command", BUTTON_COMMAND, "FA00014074000;", cx)
                                .w(px(wide(260.0)))
                        })),
                )
                .child(wrap(styles))
                .child(wrap([
                    keep,
                    chip("no button", "Cancel", false)
                        .on_click(Self::act(cx, |s| s.face.draft = None)),
                ])),
        )
    }

    /// The groups as lists, in which everything can be moved and hidden.
    pub(super) fn rig_groups_to_arrange(
        &self,
        layout: &Layout,
        cx: &mut Context<Self>,
    ) -> Vec<(f32, AnyElement)> {
        let small_button = |id: SharedString, label: &'static str, name: SharedString| {
            chip(id, label, false)
                .named(name)
                .h(px(tight(34.0)))
                .min_w(px(tight(36.0)))
                .px(px(tight(8.0)))
        };
        let mut all = Vec::new();
        for (g, group) in layout.groups.iter().enumerate() {
            let step = |down: bool, cx: &mut Context<Self>| {
                let (sign, way) = if down {
                    ("\u{2193}", "down")
                } else {
                    ("\u{2191}", "up")
                };
                small_button(
                    format!("group {g} {way}").into(),
                    sign,
                    format!("Move {} {way}", group.name).into(),
                )
                .on_click(Self::act(cx, move |s| {
                    s.change_layout(|l| l.move_group(g, down))
                }))
            };
            let known = |item: &&Item| match item {
                Item::Own(_) => true,
                Item::Control(name) => {
                    part_label(name).is_some() || self.rig_control(name).is_some()
                }
            };
            let head = row()
                .gap(px(tight(6.0)))
                .child(
                    headline(label_of(&group.name))
                        .flex_1()
                        .min_w_0()
                        .truncate(),
                )
                .child(step(false, cx))
                .child(step(true, cx))
                .child(
                    small_button(
                        format!("rename group {g}").into(),
                        "Rename",
                        format!("Rename {}", group.name).into(),
                    )
                    .on_click(Self::act(cx, move |s| s.rename_rig_group(g))),
                )
                .children(group.items.is_empty().then(|| {
                    small_button(
                        format!("delete group {g}").into(),
                        "Delete",
                        format!("Delete {}", group.name).into(),
                    )
                    .on_click(Self::act(cx, move |s| {
                        s.change_layout(|l| {
                            if l.groups.get(g).is_some_and(|g| g.items.is_empty()) {
                                l.groups.remove(g);
                            }
                        })
                    }))
                }));
            let items = group.items.iter().enumerate();
            let items = items.filter(|(_, item)| known(item));
            let items = items.map(|(i, item)| self.rig_item_line(layout, g, i, item, cx));
            let items: Vec<_> = items.collect();
            let height = tight(70.0) + items.len() as f32 * tight(48.0);
            let card = card()
                .id(("group to change", g))
                .flex_none()
                .px(px(tight(16.0)))
                .child(head)
                .when(items.is_empty(), |d| d.child(dim("Nothing yet")))
                .child(column().children(items));
            all.push((height, card.into_any_element()));
        }
        all
    }

    /// Takes the name from the field for a new group.
    fn rename_rig_group(&mut self, group: usize) {
        match crate::transceiver::layout::named(self.text(GROUP)) {
            Ok(name) => {
                self.change_layout(|l| {
                    if let Some(g) = l.groups.get_mut(group) {
                        g.name = name;
                    }
                });
                self.texts.insert(GROUP, String::new());
            }
            Err(_) => {
                self.say("Type the new name into the field for a group first");
                self.edit(GROUP);
            }
        }
    }

    fn rig_item_line(
        &self,
        layout: &Layout,
        g: usize,
        i: usize,
        item: &Item,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (label, shown, slides): (SharedString, bool, bool) = match item {
            Item::Own(own) => (crate::words::raw(&own.text), true, false),
            Item::Control(name) => {
                let control = self.rig_control(name);
                let label = part_label(name).map(SharedString::from);
                let label = label.or(control.map(|c| c.label.clone().into()));
                let slides = control.is_some_and(|c| matches!(c.kind, Kind::Level { .. }));
                (label.unwrap_or_default(), !layout.is_hidden(name), slides)
            }
        };
        let small_button = |what: &str, sign: &'static str, name: String| {
            chip(SharedString::from(format!("{what} {g} {i}")), sign, false)
                .named(name)
                .h(px(tight(34.0)))
                .min_w(px(tight(34.0)))
                .px(px(tight(8.0)))
        };
        let step = |down: bool, cx: &mut Context<Self>| {
            let (sign, way) = if down {
                ("\u{2193}", "down")
            } else {
                ("\u{2191}", "up")
            };
            small_button(way, sign, format!("Move {label} {way}"))
                .on_click(Self::act(cx, move |s| {
                    s.change_layout(|l| l.move_item(g, i, down))
                }))
        };
        let key = format!("group of {g} {i}");
        let to = small_button("move", DOWN, format!("Move {label} to another group"));
        let to = self.rig_list_button(&key, List::Group(g, i), to, cx);
        let own = match item {
            Item::Own(_) => vec![
                small_button("change", "Change", format!("Change {label}"))
                    .on_click(Self::act(cx, move |s| s.begin_button(Some((g, i))))),
                small_button("delete", "Delete", format!("Delete {label}")).on_click(Self::act(
                    cx,
                    move |s| {
                        s.change_layout(|l| {
                            let items = l.groups.get_mut(g).map(|g| &mut g.items);
                            if let Some(items) = items.filter(|all| {
                                all.get(i).is_some_and(|item| matches!(item, Item::Own(_)))
                            }) {
                                items.remove(i);
                            }
                        })
                    },
                )),
            ],
            Item::Control(name) => {
                let hide = name.clone();
                let mut all = Vec::new();
                if slides && let Some(set) = layout.set.and_then(|s| layout.sets.get(s)) {
                    let (name, inside) = (name.clone(), layout.has_slider(name));
                    let id = SharedString::from(format!("in set {g} {i}"));
                    all.push(
                        chip(id, label_of(&set.name), inside)
                            .named(format!("{label} in {}", set.name))
                            .h(px(tight(34.0)))
                            .on_click(Self::act(cx, move |s| {
                                s.change_layout(|l| {
                                    let set = l.set.and_then(|i| l.sets.get_mut(i));
                                    let Some(set) = set else { return };
                                    set.sliders.retain(|s| *s != name);
                                    if !inside {
                                        set.sliders.push(name.clone());
                                    }
                                })
                            })),
                    );
                }
                all.push(
                    checkbox(("shown", g * 1000 + i), shown)
                        .named(format!("Show {label}"))
                        .h(px(tight(34.0)))
                        .on_click(Self::act(cx, move |s| s.show_rig_part(&hide, !shown))),
                );
                all
            }
        };
        line()
            .id(SharedString::from(format!("item {g} {i}")))
            .min_h(px(tight(46.0)))
            .gap(px(tight(6.0)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(if shown { hue().text } else { hue().text_faint }))
                    .child(label.clone()),
            )
            .children(own)
            .child(step(false, cx))
            .child(step(true, cx))
            .child(to)
    }
}
