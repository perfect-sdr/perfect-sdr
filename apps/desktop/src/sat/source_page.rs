// SPDX-License-Identifier: MPL-2.0

//! The page with the sources of the orbits, the same on every device.

use gpui::{Context, Div, div, px, rgb};

use super::sources::{Address, NEW, READY, Read};
use crate::orbit::SATELLITES;
use crate::orbit_data::{FIRST, SECOND};
use crate::records::{Ask, FileWish};
use crate::station::Station;
use crate::theme::*;
use crate::words::prelude::*;
use crate::words::raw;

/// So many of the old satellites are listed. The question names all of them.
const MOST: usize = 30;

/// A line in a list, with lines of text below each other and buttons beside them.
fn entry() -> Div {
    row()
        .w_full()
        .min_h(px(tap(44.0)))
        .px(px(12.0))
        .py(px(6.0))
        .gap(px(10.0))
        .rounded(px(9.0))
        .bg(rgb(hue().header))
}

fn words(name: Div, about: impl IntoIterator<Item = String>, problem: Option<String>) -> Div {
    let small_line = |text: String| dim(text).text_size(px(small())).whitespace_normal();
    column()
        .flex_1()
        .min_w_0()
        .child(name.truncate().text_color(rgb(hue().text_strong)))
        .children(about.into_iter().map(small_line))
        .children(problem.map(|p| {
            small_line(format!("The last try failed: {p}")).text_color(rgb(hue().text_strong))
        }))
}

fn trash(id: (&'static str, usize), name: &str) -> gpui::Stateful<Div> {
    row()
        .id(id)
        .flex_none()
        .justify_center()
        .size(px(tap(34.0)))
        .cursor_pointer()
        .child(icon("trash", 17.0, hue().text_soft))
        .named(format!("Remove, {}", raw(name)))
}

fn buttons() -> Div {
    row().flex_wrap().gap(px(8.0))
}

impl Station {
    /// When the usual sources and all together were asked, with a button to do it now.
    pub fn loaded_list(&self, cx: &mut Context<Self>) -> Div {
        let sources = &self.sky.sources;
        let usual = [
            (FIRST, sources.first.is_some()),
            (SECOND, sources.second.is_some()),
        ];
        let lines = usual.into_iter().filter(|u| u.1).map(|(name, _)| {
            let problem = self
                .sky
                .log
                .sources
                .get(name)
                .and_then(|f| f.problem.clone());
            entry().child(words(bold(name), [self.loaded_words(name)], problem))
        });
        let lines: Vec<_> = lines.collect();
        let state = match self.sky.is_loading() {
            true => "Loading orbit data",
            false => "",
        };
        let update = button("update orbits", "Update now", false)
            .flex_none()
            .on_click(Self::act(cx, Self::update_orbits));
        column()
            .w_full()
            .gap(px(8.0))
            .children(lines)
            .child(buttons().child(update).child(dim(state)))
    }

    /// The own addresses, a field for another one, and some that are ready.
    pub fn address_list(&self, cx: &mut Context<Self>) -> Div {
        let all = self.orbit_addresses();
        let there = |address: &str| all.iter().any(|a| a.address == address);
        let ready = READY
            .into_iter()
            .filter(|r| !there(r.1))
            .map(|(name, address)| {
                button(name, raw(format!("+ {name}")), false)
                    .flex_none()
                    .on_click(Self::act(cx, move |s| {
                        let result = s.add_orbit_address(address, None);
                        s.tell(result);
                    }))
            });
        let ready: Vec<_> = ready.collect();
        let lines: Vec<_> = (all.iter().enumerate())
            .map(|(i, a)| self.address_line(i, a, cx))
            .collect();
        let changing = self.sat.sources.changing.is_some();
        let add = button(
            "add orbit address",
            if changing { "Save" } else { "Add" },
            false,
        )
        .flex_none()
        .on_click(Self::act(cx, Self::add_typed_orbit_address));
        let cancel = changing.then(|| {
            button("keep orbit address", "Cancel", false)
                .flex_none()
                .on_click(Self::act(cx, |s| {
                    s.sat.sources.changing = None;
                    s.texts.insert(NEW, String::new());
                }))
        });
        let field = self.field(
            NEW,
            "Another address, such as https://example.org/tle.txt",
            cx,
        );
        column()
            .w_full()
            .gap(px(8.0))
            .children(lines)
            .child(
                row()
                    .gap(px(8.0))
                    .child(div().flex_1().min_w_0().child(field))
                    .child(add)
                    .children(cancel),
            )
            .when(!ready.is_empty(), |d| {
                let note = "Add only what you need. CelesTrak, active has all satellites that work, more than ten thousand.";
                d.child(buttons().children(ready))
                    .child(dim(note).text_size(px(small())).whitespace_normal())
            })
    }

    fn address_line(&self, i: usize, a: &Address, cx: &mut Context<Self>) -> Div {
        let name = super::sources::label(&a.address);
        let problem = self.sky.log.sources.get(&a.address);
        let problem = problem.and_then(|f| f.problem.clone()).filter(|_| a.on);
        let about = [raw(&a.address).to_string(), self.loaded_words(&a.address)];
        let (it, on) = (a.address.clone(), a.on);
        let tick = checkbox(("use orbit address", i), on)
            .named(format!("Use, {}", raw(&name)))
            .on_click(Self::act(cx, move |s| {
                let result = s.use_orbit_address(&it, !on);
                s.or_say(result);
            }));
        let (it, gone) = (a.address.clone(), a.address.clone());
        let change = button(("change orbit address", i), "Change", false)
            .flex_none()
            .named(format!("Change, {}", raw(&name)))
            .on_click(Self::act(cx, move |s| s.change_orbit_address(&it)));
        let trash = trash(("remove orbit address", i), &name).on_click(Self::act(cx, move |s| {
            let result = s.remove_orbit_address(&gone);
            s.tell(result);
        }));
        entry()
            .child(tick)
            .child(words(bold(raw(name)), about, problem))
            .child(change)
            .child(trash)
    }

    /// The files in the folder, and buttons for more.
    pub fn orbit_files(&self, cx: &mut Context<Self>) -> Div {
        let own = self.sat.sources.parts.iter().filter(|p| p.own);
        let lines: Vec<_> = own
            .enumerate()
            .map(|(i, p)| self.orbit_file_line(i, p, cx))
            .collect();
        let wish =
            |id: &'static str, name: &'static str, wish: FileWish, cx: &mut Context<Self>| {
                button(id, name, false)
                    .flex_none()
                    .on_click(Self::act(cx, move |s| s.file_wish = Some(wish)))
            };
        let deed =
            |id: &'static str, name: &'static str, run: fn(&mut Self), cx: &mut Context<Self>| {
                button(id, name, false)
                    .flex_none()
                    .on_click(Self::act(cx, run))
            };
        let folder = self.orbit_folder().to_string_lossy().into_owned();
        // An iPad only lets the app back into its own folder after a new start.
        let choose = (!cfg!(target_os = "ios")).then(|| {
            wish(
                "choose orbit folder",
                "Choose folder",
                FileWish::OrbitFolder,
                cx,
            )
        });
        let usual = (!self.text(super::sources::FOLDER).is_empty()).then(|| {
            deed(
                "usual orbit folder",
                "Usual folder",
                |s| {
                    s.texts.insert(super::sources::FOLDER, String::new());
                    s.unsaved = true;
                },
                cx,
            )
        });
        let empty = lines.is_empty().then(|| dim("No files yet"));
        column()
            .w_full()
            .gap(px(8.0))
            .child(
                dim(raw(crate::files::short(&folder)))
                    .text_size(px(small()))
                    .whitespace_normal(),
            )
            .children(lines)
            .children(empty)
            .child(
                buttons()
                    .child(wish("add orbit file", "Add file", FileWish::OrbitFile, cx))
                    .child(wish("paste orbits", "Paste", FileWish::OrbitText, cx))
                    .child(deed(
                        "reload orbits",
                        "Reload",
                        Self::reload_orbit_files,
                        cx,
                    ))
                    .child(deed(
                        "open orbit folder",
                        "Show folder",
                        Self::open_orbit_folder,
                        cx,
                    ))
                    .children(choose)
                    .children(usual),
            )
    }

    fn orbit_file_line(&self, i: usize, p: &Read, cx: &mut Context<Self>) -> Div {
        let path = p.path.clone();
        let about = match &p.problem {
            Some(problem) => problem.clone(),
            None => {
                let count = crate::records::plural(p.count, "satellite");
                format!("{count}, {}", self.orbit_time(p.time))
            }
        };
        let trash = trash(("remove orbit file", i), &p.label).on_click(Self::act(cx, move |s| {
            s.ask(Ask::DeleteOrbitFile(path.clone()))
        }));
        entry()
            .child(words(bold(raw(&p.label)), [about], None))
            .child(trash)
    }

    /// What would go, before it goes.
    pub fn old_list(&self, cx: &mut Context<Self>) -> Div {
        let old = self.old_satellites();
        let lines = old.iter().take(MOST).map(|(i, why)| {
            entry().child(words(bold(raw(SATELLITES[*i].name)), [why.clone()], None))
        });
        let more = (old.len() > MOST).then(|| dim(format!("{} more", old.len() - MOST)));
        let note = (!old.is_empty() && !self.was_loaded_lately()).then(|| {
            dim("No orbit data was loaded for a week. Update first, or satellites that still fly go too.")
                .whitespace_normal()
        });
        let remove = match old.is_empty() {
            true => dim("None"),
            false => buttons().child(
                button("remove old satellites", "Remove them", false)
                    .on_click(Self::act(cx, Self::ask_remove_old)),
            ),
        };
        column()
            .w_full()
            .gap(px(8.0))
            .children(lines)
            .children(more)
            .children(note)
            .child(remove)
    }
}
