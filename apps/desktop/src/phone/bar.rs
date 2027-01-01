// SPDX-License-Identifier: MPL-2.0

//! The bar at the lower edge of a phone. All is always at its left and opens a page with every module. What stands
//! beside it is chosen by whoever uses the phone, because everybody needs something else within reach.

use gpui::{AnyElement, Context, Div, IntoElement, div, px, relative, rgb};

use super::kit::*;
use super::{Page, Sheet};
use crate::digital::jobs::Job;
use crate::ft8::PROTOCOL;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;

/// The modules in the bar, by their names, with a semicolon between them.
pub const BAR: &str = "Phone bar";
pub const FIRST: &str = "Listen; FT8; Logbook; Satellites";

/// So many have room beside All.
pub const ROOM: usize = 4;

/// Something with a page of its own.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Module {
    Listen,
    Scan,
    Memories,
    Recordings,
    Transceiver,
    Stations,
    Handhelds,
    Antenna,
    Test,
    Spots,
    Propagation,
    Calendar,
    Satellites,
    Weather,
    Ft8,
    Ft4,
    Wspr,
    Chat,
    Morse,
    Aprs,
    Sstv,
    Logbook,
    Cards,
    Awards,
    Online,
    Guide,
    App,
}

/// The modules in the order of the page with all of them, each group under its name.
pub const GROUPS: [(&str, &[Module]); 6] = [
    (
        "Radio",
        &[
            Module::Listen,
            Module::Scan,
            Module::Memories,
            Module::Recordings,
            Module::Transceiver,
            Module::Stations,
            Module::Handhelds,
            Module::Antenna,
            Module::Test,
        ],
    ),
    (
        "On air",
        &[Module::Spots, Module::Propagation, Module::Calendar],
    ),
    ("Space", &[Module::Satellites, Module::Weather]),
    (
        "Digital",
        &[
            Module::Ft8,
            Module::Ft4,
            Module::Wspr,
            Module::Chat,
            Module::Morse,
            Module::Aprs,
            Module::Sstv,
        ],
    ),
    (
        "Logbook",
        &[
            Module::Logbook,
            Module::Cards,
            Module::Awards,
            Module::Online,
            Module::Guide,
        ],
    ),
    ("App", &[Module::App]),
];

impl Module {
    pub fn all() -> impl Iterator<Item = Module> {
        GROUPS
            .iter()
            .flat_map(|(_, modules)| modules.iter().copied())
    }

    pub fn name(self) -> &'static str {
        match self {
            Module::Listen => "Listen",
            Module::Scan => "Scan",
            Module::Memories => "Memories",
            Module::Recordings => "Recordings",
            Module::Transceiver => "Transceiver",
            Module::Stations => "My stations",
            Module::Handhelds => "Handhelds",
            Module::Antenna => "Antenna",
            Module::Test => "Test transmitter",
            Module::Spots => "DX spots",
            Module::Propagation => "Propagation",
            Module::Calendar => "Calendar",
            Module::Satellites => "Satellites",
            Module::Weather => "Weather pictures",
            Module::Ft8 => "FT8",
            Module::Ft4 => "FT4",
            Module::Wspr => "WSPR",
            Module::Chat => "Typed chat",
            Module::Morse => "Morse code",
            Module::Aprs => "APRS",
            Module::Sstv => "SSTV",
            Module::Logbook => "Logbook",
            Module::Cards => "QSL cards",
            Module::Awards => "Awards",
            Module::Online => "Online logs",
            Module::Guide => "Contact guide",
            Module::App => "You and the app",
        }
    }

    /// The short name below its picture, where the whole one has no room.
    pub fn short(self) -> &'static str {
        match self {
            Module::Stations => "Stations",
            Module::Test => "Test",
            Module::Weather => "Weather",
            Module::Chat => "Chat",
            Module::Morse => "Morse",
            Module::Cards => "QSL",
            Module::Online => "Online",
            Module::Guide => "Guide",
            Module::App => "App",
            other => other.name(),
        }
    }

    pub fn picture(self) -> &'static str {
        match self {
            Module::Listen => "listen",
            Module::Scan => "scale",
            Module::Memories => "mem",
            Module::Recordings => "rec",
            Module::Transceiver => "radio",
            Module::Stations => "station",
            Module::Handhelds => "handheld",
            Module::Antenna => "dish",
            Module::Test => "tx",
            Module::Spots => "tag",
            Module::Propagation => "globe",
            Module::Calendar => "cal",
            Module::Satellites => "sat",
            Module::Weather => "weather",
            Module::Ft8 | Module::Ft4 => "ft8",
            Module::Wspr => "quick-contacts",
            Module::Chat => "typed-chat",
            Module::Morse => "morse-code",
            Module::Aprs => "positions",
            Module::Sstv => "sstv",
            Module::Logbook => "log",
            Module::Cards => "qsl",
            Module::Awards => "award",
            Module::Online => "cloud",
            Module::Guide => "guide",
            Module::App => "dsp",
        }
    }

    /// The screen it is drawn on. Whoever left that out of the menu does not see the module either.
    pub fn screen(self) -> Screen {
        match self {
            Module::Listen | Module::Memories | Module::Recordings | Module::App => Screen::Receive,
            Module::Scan => Screen::Scan,
            Module::Transceiver => Screen::Rig,
            Module::Stations => Screen::Stations,
            Module::Handhelds => Screen::Handhelds,
            Module::Antenna => Screen::Rotator,
            Module::Test => Screen::Transmit,
            Module::Spots => Screen::Spots,
            Module::Propagation => Screen::Propagation,
            Module::Calendar => Screen::Calendar,
            Module::Satellites => Screen::Satellites,
            Module::Weather => Screen::Weather,
            Module::Ft8 | Module::Ft4 | Module::Wspr => Screen::Ft8,
            Module::Chat | Module::Morse | Module::Aprs => Screen::Digital,
            Module::Sstv => Screen::Sstv,
            Module::Logbook => Screen::Logbook,
            Module::Cards => Screen::Cards,
            Module::Awards => Screen::Awards,
            Module::Online => Screen::Online,
            Module::Guide => Screen::Guide,
        }
    }

    fn named(name: &str) -> Option<Module> {
        Module::all().find(|m| m.name() == name.trim())
    }

    /// What of Digital it is, if it is one of its jobs.
    fn job(self) -> Option<Job> {
        Some(match self {
            Module::Ft8 | Module::Ft4 | Module::Wspr => Job::Quick,
            Module::Chat => Job::Chat,
            Module::Morse => Job::Morse,
            Module::Aprs => Job::Places,
            _ => return None,
        })
    }
}

/// The bar as it is written down: what is known, each once, and no more than there is room for.
pub fn read(text: &str) -> Vec<Module> {
    let mut all = Vec::new();
    for module in text.split(';').filter_map(Module::named) {
        if !all.contains(&module) && all.len() < ROOM {
            all.push(module);
        }
    }
    all
}

impl Station {
    /// The modules beside All.
    pub fn bar_modules(&self) -> Vec<Module> {
        read(self.text(BAR))
    }

    fn write_bar(&mut self, modules: &[Module]) {
        let names: Vec<_> = modules.iter().map(|m| m.name()).collect();
        self.texts.insert(BAR, names.join("; "));
        self.unsaved = true;
    }

    /// Puts a module into the bar or takes it out. Returns whether that was possible.
    pub fn toggle_in_bar(&mut self, module: Module) -> bool {
        let mut all = self.bar_modules();
        match all.iter().position(|m| *m == module) {
            Some(place) => _ = all.remove(place),
            None if all.len() < ROOM => all.push(module),
            None => return false,
        }
        self.write_bar(&all);
        true
    }

    /// Moves a module of the bar one place to the left or to the right.
    pub fn move_in_bar(&mut self, module: Module, right: bool) {
        let mut all = self.bar_modules();
        let Some(place) = all.iter().position(|m| *m == module) else {
            return;
        };
        let other = match right {
            true => place + 1,
            false => place.wrapping_sub(1),
        };
        if other < all.len() {
            all.swap(place, other);
            self.write_bar(&all);
        }
    }

    pub fn has_phone_module(&self, module: Module) -> bool {
        matches!(module, Module::Listen | Module::App) || self.has_module(module.screen())
    }

    /// Whether this module is what the phone shows now.
    pub fn is_module_open(&self, module: Module) -> bool {
        let page = self.phone.page;
        let over = |wanted: Page| page == wanted || self.phone.back.contains(&wanted);
        if matches!(page, Page::All | Page::EditBar) {
            return false;
        }
        if over(Page::Settings) {
            return module == Module::App;
        }
        if over(Page::Recordings) || page == Page::Plan {
            return module == Module::Recordings;
        }
        if self.screen != module.screen() {
            return false;
        }
        match module {
            Module::Listen => self.phone.sheet != Some(Sheet::Saved),
            Module::Memories => self.phone.sheet == Some(Sheet::Saved),
            Module::Recordings | Module::App => false,
            Module::Ft8 | Module::Ft4 | Module::Wspr => self.option(PROTOCOL) == module.name(),
            Module::Chat | Module::Morse | Module::Aprs => Some(self.job()) == module.job(),
            _ => true,
        }
    }

    /// Opens a module with its first page.
    pub fn open_module(&mut self, module: Module) {
        match module {
            Module::Memories => {
                self.show(Screen::Receive);
                self.open_sheet(Sheet::Saved);
            }
            Module::Recordings => {
                self.show(Screen::Receive);
                self.phone.page = Page::Recordings;
            }
            Module::App => {
                self.leave_page();
                self.phone.page = Page::Settings;
            }
            Module::Ft8 | Module::Ft4 | Module::Wspr => {
                self.choose_job(Job::Quick);
                self.set_ft8_protocol(module.name());
                self.leave_page();
            }
            Module::Chat | Module::Morse | Module::Aprs => {
                // Whoever is there already keeps the mode that was chosen.
                if Some(self.job()) != module.job() || self.screen != Screen::Digital {
                    self.choose_job(module.job().unwrap_or(Job::Chat));
                }
                self.leave_page();
            }
            Module::Logbook => {
                self.show(Screen::Logbook);
                self.phone.page = Page::LogHub;
            }
            other => self.show(other.screen()),
        }
    }

    /// The page with every module.
    pub fn open_all(&mut self) {
        self.close_over();
        self.phone.back.clear();
        self.phone.page = Page::All;
        self.scroll_up(Page::All.list());
    }

    pub(super) fn bar(&self, lies: bool, cx: &mut Context<Self>) -> Div {
        let item = |id: &'static str, picture: &'static str, name: &'static str, on: bool| {
            let color = match on {
                true => hue().text_strong,
                false => hue().text_dim,
            };
            column()
                .id(id)
                .flex_1()
                .min_w_0()
                .items_center()
                .justify_center()
                .gap(px(4.0))
                .text_size(px(12.0))
                .line_height(px(14.0))
                .text_color(rgb(color))
                .when(on, |d| d.font_weight(MEDIUM))
                .cursor_pointer()
                .child(icon(picture, 23.0, color))
                .child(name)
                .pressed(on)
        };
        let all = matches!(self.phone.page, Page::All | Page::EditBar);
        let first = item("all modules", "grid", "All", all)
            .flex_none()
            .when(lies, |d| d.h(px(64.0)).border_b_1())
            .when(!lies, |d| d.w(px(74.0)).border_r_1())
            .border_color(rgb(hue().line))
            .on_click(Self::act(cx, Self::open_all));
        let shown = self.bar_modules().into_iter();
        let shown = shown.filter(|m| self.has_phone_module(*m));
        let modules = shown.map(|module| {
            item(
                module.name(),
                module.picture(),
                module.short(),
                self.is_module_open(module),
            )
            .named(module.name())
            .on_click(Self::act(cx, move |s| s.open_module(module)))
        });
        let modules: Vec<_> = modules.collect();
        div()
            .relative()
            .flex()
            .flex_none()
            .bg(rgb(hue().background))
            .border_color(rgb(hue().line))
            .when(lies, |d| d.flex_col().w(px(super::SIDE)).border_r_1())
            .when(!lies, |d| d.h(px(super::BAR)).border_t_1())
            .child(Self::stays(cx))
            .child(first)
            .children(modules)
    }

    /// Every module as a tile. A mark shows what is in the bar.
    pub(super) fn all_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let search = chip_icon("search", "zoom", false)
            .w(px(HIGH))
            .on_click(cx.listener(|this, _: &gpui::ClickEvent, _, cx| {
                this.open_search(cx);
                cx.notify();
            }));
        let edit = chip("edit bar", "Edit bar", false)
            .on_click(Self::act(cx, |s| s.open_page(Page::EditBar)));
        let title = self.large_title("All modules", [search, edit], cx);
        let in_bar = self.bar_modules();
        let mut content = Vec::new();
        for (group, modules) in GROUPS {
            let shown: Vec<_> = modules
                .iter()
                .copied()
                .filter(|m| self.has_phone_module(*m))
                .collect();
            if shown.is_empty() {
                continue;
            }
            content.push(caption(group).into_any_element());
            let tiles = shown.into_iter().map(|module| {
                let mark = in_bar.contains(&module).then(|| {
                    div()
                        .absolute()
                        .top(px(9.0))
                        .right(px(9.0))
                        .size(px(7.0))
                        .rounded(px(3.5))
                        .bg(rgb(hue().text_soft))
                });
                chip(module.name(), "", false)
                    .relative()
                    .flex_col()
                    .w(relative(0.31))
                    .h(px(84.0))
                    .px(px(2.0))
                    .gap(px(8.0))
                    .rounded(px(14.0))
                    // The empty label of the button takes no place.
                    .line_height(px(0.0))
                    .child(icon(module.picture(), 26.0, hue().text))
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(14.0))
                            .line_height(px(17.0))
                            .child(module.name()),
                    )
                    .children(mark)
                    .named(module.name())
                    .on_click(Self::act(cx, move |s| s.open_module(module)))
            });
            content.push(
                row()
                    .id(group)
                    .flex_none()
                    .flex_wrap()
                    .justify_between()
                    .gap_y(px(10.0))
                    .px(px(12.0))
                    .children(tiles)
                    // Keeps the last line at the left.
                    .child(div().w(relative(0.31)))
                    .child(div().w(relative(0.31)))
                    .into_any_element(),
            );
        }
        self.rolls(Page::All.list(), title, content, cx)
    }

    /// What is in the bar, in its order, and everything that can be added.
    pub(super) fn edit_bar_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Edit bar", None, cx);
        let in_bar = self.bar_modules();
        let round = |id: (&'static str, usize), picture: &'static str, name: &'static str| {
            chip(id, "", false)
                .px(px(0.0))
                .w(px(40.0))
                .h(px(40.0))
                .rounded(px(20.0))
                .child(icon(picture, 17.0, hue().text))
                .named(name)
        };
        let line = |module: Module| {
            entry(module.name())
                .min_h(px(60.0))
                .child(icon(module.picture(), 22.0, hue().text))
                .child(div().flex_1().min_w_0().truncate().child(module.name()))
        };
        let mut content = vec![caption("In the bar").into_any_element()];
        let last = in_bar.len().saturating_sub(1);
        for (place, module) in in_bar.iter().copied().enumerate() {
            let number = module as usize;
            let left = round(("bar left", number), "before", "Move left")
                .when(place == 0, |d| d.opacity(0.35))
                .on_click(Self::act(cx, move |s| s.move_in_bar(module, false)));
            let right = round(("bar right", number), "after", "Move right")
                .when(place == last, |d| d.opacity(0.35))
                .on_click(Self::act(cx, move |s| s.move_in_bar(module, true)));
            let out = round(("bar out", number), "close", "Remove from the bar")
                .on_click(Self::act(cx, move |s| _ = s.toggle_in_bar(module)));
            content.push(
                line(module)
                    .cursor_default()
                    .child(left)
                    .child(right)
                    .child(out)
                    .into_any_element(),
            );
        }
        let full = in_bar.len() >= ROOM;
        let words = match full {
            true => "All stays at the left. The bar is full: remove one to add another.",
            false => "All stays at the left. Four more fit beside it.",
        };
        content.push(remark(words).into_any_element());
        content.push(caption("Add to the bar").into_any_element());
        let others = Module::all().filter(|m| !in_bar.contains(m) && self.has_phone_module(*m));
        for module in others.collect::<Vec<_>>() {
            let add = round(("bar in", module as usize), "plus", "Add to the bar")
                .when(full, |d| d.opacity(0.35))
                .on_click(Self::act(cx, move |s| _ = s.toggle_in_bar(module)));
            content.push(line(module).cursor_default().child(add).into_any_element());
        }
        self.rolls(Page::EditBar.list(), title, content, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_keeps_what_is_known_once_and_what_has_room() {
        assert_eq!(
            read(FIRST),
            [
                Module::Listen,
                Module::Ft8,
                Module::Logbook,
                Module::Satellites
            ]
        );
        assert_eq!(read("FT4; Nothing; FT4"), [Module::Ft4]);
        let many = "Scan; FT8; FT4; WSPR; APRS; SSTV";
        assert_eq!(read(many).len(), ROOM);
        assert!(read("").is_empty());
    }

    #[test]
    fn every_module_has_its_own_name() {
        let names: Vec<_> = Module::all().map(Module::name).collect();
        for name in &names {
            assert_eq!(names.iter().filter(|n| *n == name).count(), 1, "{name}");
            assert_eq!(Module::named(name).map(Module::name), Some(*name));
        }
    }
}
