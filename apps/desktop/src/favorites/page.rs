// SPDX-License-Identifier: MPL-2.0

//! The list of saved frequencies with its folders, and everything that can be changed about one. The same on every
//! device, beside the spectrum, in a window of its own or on a page of a phone.

use gpui::{AnyElement, Context, Div, SharedString, Stateful, div, px, rgb};

use super::*;
use crate::picked::{Picked, Saved};
use crate::records::{Ask, FileWish};
use crate::screen::mhz;
use crate::theme::*;
use crate::words::prelude::*;

const NAME: &str = "Memory name";
const FREQUENCY: &str = "Memory frequency, MHz";
const PATH: &str = "Memory folder";
const FILTER: &str = "Memory filter, kHz";
const SHIFT: &str = "Memory shift, MHz";
const TONE: &str = "Memory tone";
const SECOND: &str = "Memory second frequency, MHz";
const RADIO_MODE: &str = "Memory mode of the radio";
const POWER: &str = "Memory power";
const NOTE: &str = "Memory note";
const CONTROLS: &str = "Memory controls";
const NEW_FOLDER: &str = "Name of the folder";

/// What is typed here, which is nothing to remember.
pub const TYPED: [&str; 12] = [
    NAME, FREQUENCY, PATH, FILTER, SHIFT, TONE, SECOND, RADIO_MODE, POWER, NOTE, CONTROLS,
    NEW_FOLDER,
];

/// The memory that is open, and what of it is no text.
#[derive(Default)]
pub struct Page {
    open: Option<String>,
    mode: Option<Mode>,
    /// The tools for folders and files are shown.
    tools: bool,
}

/// The name of a folder on the screen. The usual ones are translated.
pub fn folder_title(path: &str) -> SharedString {
    match path == USEFUL || GROUPS.contains(&path) {
        true => path.to_string().into(),
        false => raw(path),
    }
}

/// A number as people type it.
fn number(field: &'static str, text: &str) -> Result<Option<f64>, String> {
    let text = text.trim().replace(',', ".").replace('\u{2212}', "-");
    if text.is_empty() {
        return Ok(None);
    }
    let number = text.parse::<f64>().ok().filter(|n| n.is_finite());
    number
        .map(Some)
        .ok_or(format!("{field}: this is not a number"))
}

impl Station {
    /// Opens the fields of a memory, or closes them if they are open.
    fn open_memory(&mut self, id: &str) {
        if self.favorites.page.open.as_deref() == Some(id) {
            self.favorites.page.open = None;
            return;
        }
        let Ok(m) = self.memory_by_id(id).cloned() else {
            return;
        };
        self.favorites.page.open = Some(m.id.clone());
        self.favorites.page.mode = Some(m.mode);
        self.memory = Some(m.id.clone());
        let shown = |n: Option<f64>| n.map_or(String::new(), |n| n.to_string());
        let in_mhz = |hz: f64| hz / 1e6;
        for (field, text) in [
            (NAME, m.name),
            (FREQUENCY, shown(Some(in_mhz(m.frequency)))),
            (PATH, m.group),
            (FILTER, shown(m.more.width)),
            (SHIFT, shown(m.more.shift.map(in_mhz))),
            (TONE, m.more.tone.clone()),
            (SECOND, shown(m.more.second.map(in_mhz))),
            (RADIO_MODE, m.more.radio_mode.clone()),
            (POWER, shown(m.more.power)),
            (NOTE, m.more.note.clone()),
            (CONTROLS, more::write_controls(&m.more.controls)),
        ] {
            self.texts.insert(field, text);
        }
    }

    /// Enter was pressed in one of the fields.
    pub fn favorite_typed(&mut self, field: &'static str) {
        match field {
            NEW_FOLDER => self.add_typed_folder(),
            // Other programs may rename the memory that was taken last, without opening it.
            NAME if self.favorites.page.open.is_none() => self.rename_memory(),
            _ => self.save_open_memory(),
        }
    }

    /// Keeps what is in the fields.
    fn save_open_memory(&mut self) {
        let result = self.keep_open_memory();
        if self.tell(result) {
            self.favorites.page.open = None;
        }
    }

    fn keep_open_memory(&mut self) -> Result<String, String> {
        let id = self
            .favorites
            .page
            .open
            .clone()
            .ok_or("No memory is open")?;
        let mut memory = self.memory_by_id(&id)?.clone();
        let hz = |field: &'static str| {
            Ok::<_, String>(number(field, self.text(field))?.map(|mhz| (mhz * 1e7).round() / 10.0))
        };
        memory.name = self.text(NAME).trim().into();
        memory.frequency = hz(FREQUENCY)?.ok_or("The memory needs a frequency")?;
        memory.mode = self.favorites.page.mode.unwrap_or(memory.mode);
        memory.group = self.text(PATH).into();
        let typed = self.text(TONE).trim();
        let kept = tone(typed);
        if kept.is_none() && !typed.is_empty() {
            return Err("The tone is one such as 88.5, TSQL 88.5 or DCS 023".into());
        }
        memory.more = More {
            width: number(FILTER, self.text(FILTER))?,
            shift: hz(SHIFT)?,
            tone: kept.unwrap_or_default(),
            second: hz(SECOND)?,
            radio_mode: self.text(RADIO_MODE).trim().into(),
            power: number(POWER, self.text(POWER))?,
            note: self.text(NOTE).trim().into(),
            controls: read_controls(self.text(CONTROLS)),
        };
        self.change_memory(&memory)?;
        Ok(format!("{} is saved", raw(memory.name)))
    }

    /// Puts what is set at the moment into the fields, with the values of the transceiver.
    fn fill_from_here(&mut self) {
        let mut more = self.more_from_here(false);
        if let Some((hz, mode)) = self.tuned_place(false) {
            self.texts.insert(FREQUENCY, (hz / 1e6).to_string());
            self.favorites.page.mode = Some(mode);
        }
        let status = &self.transceiver.status;
        if self.is_on(transceiver::SWITCH) && status.connection == Connection::Connected {
            // Those that belong to this frequency already have fields of their own.
            let others = [
                "a",
                "b",
                "split",
                "vfo",
                "band",
                "mode",
                "power",
                "af",
                "mic",
                "lock",
                "tone",
                "tone_hz",
                "tone_squelch",
                "tone_squelch_hz",
                "dcs",
                "dcs_code",
                "repeater_shift",
                "repeater_offset",
            ];
            for control in &status.portrait.controls {
                let Some(value) = status.values.get(&control.name) else {
                    continue;
                };
                if control.name == "power" {
                    more.power = Some(value.round());
                }
                if others.contains(&control.name.as_str())
                    || !control.settable
                    || !may_set(&control.name, &control.kind)
                {
                    continue;
                }
                let text = match &control.kind {
                    perfect_sdr_rig::Kind::Switch => {
                        (if *value != 0.0 { "on" } else { "off" }).into()
                    }
                    perfect_sdr_rig::Kind::Choice(all) => {
                        all.get(*value as usize).cloned().unwrap_or_default()
                    }
                    _ => value.to_string(),
                };
                if !text.is_empty() {
                    more.controls.insert(control.name.clone(), text);
                }
            }
        }
        let shown = |n: Option<f64>| n.map_or(String::new(), |n| n.to_string());
        for (field, text) in [
            (FILTER, shown(more.width)),
            (SHIFT, shown(more.shift.map(|hz| hz / 1e6))),
            (TONE, more.tone),
            (SECOND, shown(more.second.map(|hz| hz / 1e6))),
            (RADIO_MODE, more.radio_mode),
            (POWER, shown(more.power)),
            (CONTROLS, more::write_controls(&more.controls)),
        ] {
            self.texts.insert(field, text);
        }
    }

    pub fn add_typed_folder(&mut self) {
        let around = match self.text(FOLDER) {
            USEFUL => "",
            folder => folder,
        };
        let path = format!("{around}/{}", self.text(NEW_FOLDER));
        let result = match self.text(NEW_FOLDER).trim().is_empty() {
            true => Err("The folder needs a name of its own".into()),
            false => self.add_folder(&path),
        };
        if let Ok(path) = &result {
            self.texts.insert(FOLDER, path.clone());
            self.texts.insert(NEW_FOLDER, String::new());
        }
        self.tell(result.map(|p| format!("{} is made", raw(p))));
    }

    fn rename_typed_folder(&mut self) {
        let (old, new) = (
            self.text(FOLDER).to_string(),
            self.text(NEW_FOLDER).to_string(),
        );
        let result = self.rename_folder(&old, &new);
        if result.is_ok() {
            self.texts.insert(NEW_FOLDER, String::new());
        }
        self.tell(result.map(|p| format!("Renamed to {}", raw(p))));
    }

    fn take_from_list(&mut self, id: &str) {
        let result = self.take_memory(id);
        self.or_say(result);
        // On a phone the list lies over the picture.
        self.close_sheet();
    }

    // On the screen

    /// Folders, memories and quick marks.
    pub fn saved_list(&self, cx: &mut Context<Self>) -> Div {
        let shown = self.text(FOLDER);
        let all = std::iter::once(String::new()).chain(self.folders(self.is_on(SHOW_HIDDEN)));
        let folders: Vec<_> = all
            .map(|path| {
                let title = match path.is_empty() {
                    true => "All".into(),
                    false => folder_title(&path),
                };
                let on = path == shown;
                button(SharedString::from(format!("folder {path}")), title, on).on_click(Self::act(
                    cx,
                    move |s| {
                        s.texts.insert(FOLDER, path.clone());
                        s.favorites.page.open = None;
                    },
                ))
            })
            .collect();
        let tools = self.favorites.page.tools;
        let save = row()
            .flex_wrap()
            .gap(px(5.0))
            .child(
                button("save", "Save current frequency", MAIN)
                    .on_click(Self::act(cx, |s| s.save_memory(false))),
            )
            .child(
                button("quick mark", "Mark", false)
                    .on_click(Self::act(cx, |s| s.quick_mark(false))),
            )
            .child(
                button("folder tools", "Folders and files", tools)
                    .on_click(Self::act(cx, |s| s.favorites.page.tools ^= true)),
            )
            .children(self.info("Save current frequency", cx));
        let order = ORDERS.iter().map(|order| {
            button(
                SharedString::from(format!("order {order}")),
                *order,
                self.option(ORDER) == *order,
            )
            .on_click(Self::act(cx, move |s| s.set_option(ORDER, order)))
        });
        let order: Vec<_> = order.collect();
        let memories = self.shown_memories();
        let none = memories.is_empty();
        let mut lines: Vec<AnyElement> = Vec::new();
        for (i, m) in memories.into_iter().enumerate() {
            lines.push(self.memory_line(i, m, cx).into_any_element());
            if self.favorites.page.open.as_ref() == Some(&m.id) {
                lines.push(self.memory_fields_open(m, cx).into_any_element());
            }
        }
        column()
            .w_full()
            .flex_none()
            .gap(px(8.0))
            .child(row().flex_wrap().gap(px(5.0)).children(folders))
            .child(save)
            .when(tools, |d| d.child(self.folder_tools(cx)))
            .child(
                row()
                    .flex_wrap()
                    .gap(px(5.0))
                    .child(
                        self.label("Order", FOLDER, cx)
                            .text_color(rgb(hue().text_dim)),
                    )
                    .children(order),
            )
            .child(column().w_full().children(lines))
            .when(none, |d| {
                d.child(
                    div()
                        .text_color(rgb(hue().text_soft))
                        .child("Nothing is saved here yet."),
                )
            })
            .child(self.mark_lines(cx))
    }

    fn folder_tools(&self, cx: &mut Context<Self>) -> Div {
        let shown = self.text(FOLDER).to_string();
        let own = !shown.is_empty() && shown != USEFUL && !GROUPS.contains(&shown.as_str());
        let hidden = self.is_folder_hidden(&shown);
        let (hide, gone) = (shown.clone(), shown.clone());
        let press =
            |id: &'static str, name: &'static str, run: fn(&mut Self), cx: &mut Context<Self>| {
                button(id, name, false).on_click(Self::act(cx, run))
            };
        let on = self.is_on(SHOW_HIDDEN);
        let files = [
            (
                "import memories",
                "Import",
                FileWish::Read(Picked::Memories),
            ),
            (
                "export memories",
                "Export",
                FileWish::Write(Saved::Memories),
            ),
            (
                "export table",
                "Export as CSV",
                FileWish::Write(Saved::MemoriesCsv),
            ),
            (
                "export chirp",
                "Export for CHIRP",
                FileWish::Write(Saved::MemoriesChirp),
            ),
        ]
        .map(|(id, name, wish)| {
            button(id, name, false).on_click(Self::act(cx, move |s| s.file_wish = Some(wish)))
        });
        column()
            .gap(px(6.0))
            .child(
                row()
                    .flex_wrap()
                    .gap(px(5.0))
                    .child(div().flex_1().min_w(px(120.0)).child(self.field(
                        NEW_FOLDER,
                        "Name of the folder",
                        cx,
                    )))
                    .child(press(
                        "new folder",
                        "New folder",
                        Self::add_typed_folder,
                        cx,
                    ))
                    .when(own, |d| {
                        d.child(press(
                            "rename folder",
                            "Rename",
                            Self::rename_typed_folder,
                            cx,
                        ))
                    }),
            )
            .child(
                row()
                    .flex_wrap()
                    .gap(px(5.0))
                    .when(!shown.is_empty(), |d| {
                        let name = if hidden { "Show again" } else { "Hide folder" };
                        d.child(button("hide folder", name, false).on_click(Self::act(
                            cx,
                            move |s| {
                                let result = s.hide_folder(&hide, !hidden);
                                s.or_say(result);
                            },
                        )))
                    })
                    .when(own, |d| {
                        d.child(button("delete folder", "Delete folder", false).on_click(
                            Self::act(cx, move |s| s.ask(Ask::DeleteFolder(gone.clone()))),
                        ))
                    })
                    .child(
                        button("hidden folders", SHOW_HIDDEN, on)
                            .on_click(Self::act(cx, |s| s.toggle(SHOW_HIDDEN))),
                    )
                    .child(press(
                        "restore useful",
                        "Restore the useful frequencies",
                        |s| {
                            let result = s.restore_useful();
                            s.or_say(result);
                        },
                        cx,
                    )),
            )
            .child(self.label("Files", "Files with memories", cx))
            .child(row().flex_wrap().gap(px(5.0)).children(files))
    }

    fn memory_line(&self, i: usize, m: &Memory, cx: &mut Context<Self>) -> Stateful<Div> {
        let place = self.tuned_place(false);
        let on = place.is_some_and(|p| (p.0 - m.frequency).abs() < 1.0);
        let title: SharedString = match m.group == USEFUL {
            true => m.name.clone().into(),
            false => raw(&m.name),
        };
        let words = m.more.words();
        let (id, open) = (m.id.clone(), m.id.clone());
        row()
            .id(("memory", i))
            .w_full()
            .min_h(px(tap(30.0)))
            .gap(px(8.0))
            .px(px(6.0))
            .border_t_1()
            .border_color(rgb(hue().line))
            .cursor_pointer()
            .when(on, |d| d.bg(rgb(hue().row_selected)).pressed(true))
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().child(title.clone()))
                    .when(!words.is_empty(), |d| {
                        d.child(
                            div()
                                .truncate()
                                .text_size(px(small()))
                                .text_color(rgb(hue().text_dim))
                                .child(words),
                        )
                    }),
            )
            .child(
                div()
                    .flex_none()
                    .text_color(rgb(hue().text_dim))
                    .child(m.mode.label()),
            )
            .child(
                row()
                    .flex_none()
                    .justify_end()
                    .w(px(76.0))
                    .child(mhz(m.frequency)),
            )
            .child(
                row()
                    .id(("open memory", i))
                    .flex_none()
                    .justify_center()
                    .size(px(tap(26.0)))
                    .child(icon("more", 16.0, hue().text_soft))
                    .named(format!("Change, {title}"))
                    .on_click(Self::act(cx, move |s| s.open_memory(&open))),
            )
            .on_click(Self::act(cx, move |s| s.take_from_list(&id)))
    }

    /// The memories on the page of the transceiver: only the transceiver goes there and only it is saved.
    pub fn memories_of_radio(&self, cx: &mut Context<Self>) -> Div {
        let shown = self.text(FOLDER);
        let all = std::iter::once(String::new()).chain(self.folders(false));
        let folders = all.map(|path| {
            let title = match path.is_empty() {
                true => "All".into(),
                false => folder_title(&path),
            };
            button(
                SharedString::from(format!("radio folder {path}")),
                title,
                path == shown,
            )
            .on_click(Self::act(cx, move |s| {
                drop(s.texts.insert(FOLDER, path.clone()))
            }))
        });
        let folders: Vec<_> = folders.collect();
        let here = self.tuned_place(true).map(|p| p.0);
        let on = |hz: f64| here.is_some_and(|h| (h - hz).abs() < 1.0);
        let line = |id: SharedString, title: SharedString, hz: f64, mode: Mode| {
            row()
                .id(id)
                .w_full()
                .flex_none()
                .min_h(px(tap(30.0)))
                .gap(px(8.0))
                .px(px(6.0))
                .border_t_1()
                .border_color(rgb(hue().line))
                .cursor_pointer()
                .when(on(hz), |d| d.bg(rgb(hue().row_selected)).pressed(true))
                .child(div().flex_1().min_w_0().truncate().child(title))
                .child(
                    div()
                        .flex_none()
                        .text_color(rgb(hue().text_dim))
                        .child(mode.label()),
                )
                .child(row().flex_none().justify_end().w(px(76.0)).child(mhz(hz)))
        };
        let memories = self.shown_memories().into_iter().enumerate().map(|(i, m)| {
            let title = match m.group == USEFUL {
                true => m.name.clone().into(),
                false => raw(&m.name),
            };
            let id = m.id.clone();
            line(
                format!("radio memory {i}").into(),
                title,
                m.frequency,
                m.mode,
            )
            .on_click(Self::act(cx, move |s| {
                let result = s.take_memory_on_radio(&id);
                s.or_say(result);
            }))
        });
        let memories: Vec<_> = memories.collect();
        let marks = self.quick_marks();
        let several = !marks.is_empty();
        let marks = marks.into_iter().enumerate().map(|(i, (hz, mode))| {
            line(
                format!("radio mark {i}").into(),
                "Quick mark".into(),
                hz,
                mode,
            )
            .on_click(Self::act(cx, move |s| s.go_to_mark(i, true)))
        });
        let marks: Vec<_> = marks.collect();
        column()
            .w_full()
            .gap(px(8.0))
            .child(row().flex_wrap().gap(px(5.0)).children(folders))
            .child(
                column()
                    .id("memories of the radio")
                    .w_full()
                    .max_h(px(tap(30.0) * 9.0))
                    .overflow_y_scroll()
                    .children(memories)
                    .children(marks),
            )
            .child(
                row()
                    .flex_wrap()
                    .gap(px(5.0))
                    .child(
                        button("save radio", "Save", MAIN)
                            .on_click(Self::act(cx, |s| s.save_memory(true))),
                    )
                    .child(
                        button("mark radio", "Mark", false)
                            .on_click(Self::act(cx, |s| s.quick_mark(true))),
                    )
                    .when(several, |d| {
                        d.child(
                            button("radio mark before", "Before", false)
                                .on_click(Self::act(cx, |s| s.next_saved(-1, true))),
                        )
                        .child(
                            button("next radio mark", "Next", false)
                                .on_click(Self::act(cx, |s| s.next_saved(1, true))),
                        )
                    })
                    .child(
                        button("change memories", "Change", false).on_click(Self::act(cx, |s| {
                            s.show_with_receiver(Screen::Receive);
                            s.show_memories();
                        })),
                    ),
            )
    }

    /// Everything about one memory.
    fn memory_fields_open(&self, m: &Memory, cx: &mut Context<Self>) -> Div {
        let shipped = m.group == USEFUL;
        let id = m.id.clone();
        let copy = {
            let id = id.clone();
            button("copy memory", "Copy", false).on_click(Self::act(cx, move |s| {
                let result = s.copy_memory(&id, None);
                s.favorites.page.open = None;
                s.tell(result.map(|m| format!("Copied to {}", folder_title(&m.group))));
            }))
        };
        let remove = {
            let id = id.clone();
            button(
                "delete memory",
                if shipped { "Take out" } else { "Delete" },
                false,
            )
            .on_click(Self::act(cx, move |s| match shipped {
                true => {
                    let result = s.remove_memory(&id);
                    s.tell(result);
                }
                false => s.ask(Ask::DeleteMemory(id.clone())),
            }))
        };
        let around = column().w_full().gap(px(8.0)).px(px(6.0)).py(px(8.0));
        if shipped {
            return around.child(row().gap(px(5.0)).child(copy).child(remove));
        }
        let field = |label: &'static str,
                     name: &'static str,
                     empty: &'static str,
                     cx: &mut Context<Self>| {
            column()
                .flex_1()
                .min_w(px(105.0))
                .gap(px(3.0))
                .child(
                    div()
                        .text_size(px(small()))
                        .text_color(rgb(hue().text_dim))
                        .child(label),
                )
                .child(self.field(name, empty, cx))
        };
        let modes = Mode::ALL.map(|mode| {
            let on = self.favorites.page.mode == Some(mode);
            button(
                SharedString::from(format!("memory {}", mode.label())),
                mode.label(),
                on,
            )
            .on_click(Self::act(cx, move |s| s.favorites.page.mode = Some(mode)))
        });
        let step = |id: &'static str, name: &'static str, step: isize, cx: &mut Context<Self>| {
            let memory = m.id.clone();
            button(id, name, false).on_click(Self::act(cx, move |s| {
                let result = s.move_memory(&memory, step);
                s.or_say(result);
            }))
        };
        let wrap = || row().flex_wrap().items_end().gap(px(6.0));
        around
            .child(wrap().child(field("Name", NAME, "Name", cx)).child(field(
                "Folder",
                PATH,
                "Repeaters/Berlin",
                cx,
            )))
            .child(
                wrap()
                    .child(field("Frequency, MHz", FREQUENCY, "145.5", cx))
                    .child(field("Filter, kHz", FILTER, "", cx)),
            )
            .child(row().flex_wrap().gap(px(5.0)).children(modes))
            .child(self.label("Sending", "More about a memory", cx))
            .child(
                wrap()
                    .child(field("Repeater shift, MHz", SHIFT, "-0.6", cx))
                    .child(field("Second frequency, MHz", SECOND, "", cx))
                    .child(field("Tone", TONE, "88.5", cx)),
            )
            .child(
                wrap()
                    .child(field("Mode of the transceiver", RADIO_MODE, "USB-D", cx))
                    .child(field("Power", POWER, "", cx)),
            )
            .child(field("Controls of the transceiver", CONTROLS, "att=10; nr=on", cx).flex_none())
            .child(field("Note", NOTE, "", cx).flex_none())
            .child(
                wrap()
                    .child(
                        button("save memory", "Save", MAIN)
                            .on_click(Self::act(cx, Self::save_open_memory)),
                    )
                    .child(
                        button("from here", "Take what is set now", false)
                            .on_click(Self::act(cx, Self::fill_from_here)),
                    )
                    .child(step("memory up", "Up", -1, cx))
                    .child(step("memory down", "Down", 1, cx))
                    .child(copy)
                    .child(remove),
            )
    }

    fn mark_lines(&self, cx: &mut Context<Self>) -> Div {
        let all = self.quick_marks();
        let here = self.tuned_place(false).map(|p| p.0);
        let lines: Vec<_> = all
            .iter()
            .enumerate()
            .map(|(i, (hz, mode))| {
                row()
                    .id(("mark", i))
                    .w_full()
                    .min_h(px(tap(28.0)))
                    .gap(px(8.0))
                    .px(px(6.0))
                    .border_t_1()
                    .border_color(rgb(hue().line))
                    .cursor_pointer()
                    .when(here.is_some_and(|h| (h - hz).abs() < 1.0), |d| {
                        d.bg(rgb(hue().row_selected)).pressed(true)
                    })
                    .child(
                        div()
                            .flex_1()
                            .child(format!("{} {}", mhz(*hz), mode.label())),
                    )
                    .child(
                        row()
                            .id(("delete mark", i))
                            .flex_none()
                            .justify_center()
                            .size(px(tap(26.0)))
                            .child(icon("trash", 15.0, hue().text_soft))
                            .named(format!("Delete, {}", mhz(*hz)))
                            .on_click(Self::act(cx, move |s| s.remove_mark(i))),
                    )
                    .on_click(Self::act(cx, move |s| {
                        s.go_to_mark(i, false);
                        s.close_sheet();
                    }))
            })
            .collect();
        let several = !all.is_empty();
        column()
            .w_full()
            .gap(px(6.0))
            .child(self.label(MARKS, MARKS, cx))
            .when(!several, |d| {
                d.child(
                    div()
                        .text_color(rgb(hue().text_soft))
                        .child("Mark keeps a frequency here without a name."),
                )
            })
            .child(column().w_full().children(lines))
            .when(several, |d| {
                d.child(
                    row()
                        .flex_wrap()
                        .gap(px(5.0))
                        .child(
                            button("mark before", "Before", false)
                                .on_click(Self::act(cx, |s| s.next_saved(-1, false))),
                        )
                        .child(
                            button("next mark", "Next", false)
                                .on_click(Self::act(cx, |s| s.next_saved(1, false))),
                        )
                        .child(
                            button("delete marks", "Delete all", false)
                                .on_click(Self::act(cx, Self::clear_marks)),
                        ),
                )
            })
    }

    /// A button with a memory in the ribbon.
    pub fn memory_button(&self, i: usize, m: &Memory, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = self.receiver();
        let on = on.is_some_and(|r| (r.frequency - self.at_radio(m.frequency)).abs() < 500.0);
        let top = bold(format!("{}", m.frequency / 1e6))
            .text_size(px(15.0))
            .line_height(px(21.0))
            .into_any_element();
        let id = m.id.clone();
        let name = format!("{}, {} MHz", m.name, m.frequency / 1e6);
        let take = self.does(cx, name, "", crate::search::Kind::Do, move |s| {
            let result = s.take_memory(&id);
            s.or_say(result);
        });
        self.large(format!("slot {i}"), top, raw(&m.name), on)
            .on_click(take)
    }
}
