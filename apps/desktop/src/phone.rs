// SPDX-License-Identifier: MPL-2.0

//! The layout for a phone: five places at the bottom, and what belongs to them opens over them, one step at a time.
//!
//! Pages say what one wants to know first and have large lines and buttons. What is changed while listening opens from
//! below, so that the spectrum stays in sight. Whether the window is that of a phone follows from its size. A larger
//! window never shows anything from here.

use gpui::{
    AnyElement, Context, Div, Edges, MouseButton, MouseDownEvent, Pixels, Size, Stateful, div, px,
    relative, rgb, rgba,
};

use crate::catalog::Only;
use crate::choice::At;
use crate::digital::jobs;
use crate::orbit::SATELLITES;
use crate::reader;
use crate::station::*;
use crate::tablet;
use crate::theme::*;
use crate::windows::{Inside, Module};
use crate::words::prelude::*;

mod air;
mod air_beacons;
mod air_broadcast;
mod air_forecast;
mod air_sun;
mod awards;
mod calendar;
mod contact_guide;
mod countries;
mod digital;
mod ft8;
pub mod globe;
mod handhelds;
pub mod kit;
mod listen;
pub mod log;
mod online;
mod own_awards;
mod person;
pub mod places;
mod qsl;
mod radios;
mod rig;
mod rotator;
mod scan;
mod settings;
mod signal;
mod sky;
mod spot_alarms;
mod spot_list;
mod spot_maps;
mod spots;
mod stations;
pub mod tape;
pub mod tools;
mod weather;

use globe::Globe;
pub use radios::{KINDS, NEW, PORT, shown_address};

/// The shorter side of a phone is shorter than this, that of an iPad or a window on a computer is not.
const WIDEST: f32 = 500.0;
/// Height of the bar with the pages, and its width when the phone lies on its side.
const BAR: f32 = 58.0;
const SIDE: f32 = 78.0;

#[derive(Default)]
pub struct Phone {
    pub on: bool,
    page: Page,
    /// The pages one goes back through, the last one first to come.
    back: Vec<Page>,
    /// What lies over the lower part of the page to listen.
    sheet: Option<Sheet>,
    /// Whether every pass is listed, and not only the next ones.
    all_passes: bool,
    /// Which of all satellites are listed.
    only: Only,
    /// Which of the saved frequencies are listed.
    saved: usize,
    /// The test transmitter shows Morse code and not the voice.
    morse: bool,
    /// The recordings can be deleted.
    edits: bool,
    /// The line of a plan whose choices are open.
    picker: Option<&'static str>,
    /// The radio that was asked for last, until it answers.
    pub connecting: Option<usize>,
    /// The address of the radio whose address is being changed.
    changing: Option<String>,
    /// How the sample signals stood that made room for it. They come back if it does not answer.
    instead_of_samples: Option<Layout>,
    /// The contact that has a page now. Its place in the list may change.
    pub contact: Option<String>,
    satellite_globe: Globe,
    contact_globe: Globe,
    spots_globe: Globe,
    air_globe: Globe,
    award_globe: Globe,
    /// The page of the shortwave stations shows its filters and not the list.
    broadcast_filters: bool,
    /// The keys for a frequency lie over the page.
    keys: bool,
    /// The keyboard leaves so little of a phone on its side that only the field and what is around it have room.
    cramped: bool,
    /// Which of the screens of On air was open last.
    air: Option<Screen>,
}

impl Phone {
    pub fn is_at(&self, page: Page) -> bool {
        self.page == page
    }
}

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub enum Page {
    /// What the screen begins with.
    #[default]
    Home,
    Satellite,
    SatelliteMap,
    /// The later passes of the satellite.
    Passes,
    SkyOptions,
    /// Alarms before a pass, and what is said aloud.
    SkyAlarms,
    /// Every satellite that sends something.
    SkyAll,
    /// One of the views with tables and charts.
    SkyView,
    /// The parts of QO-100.
    Dish,
    Beacon,
    Talk,
    /// To write a contact.
    Edit,
    Contact,
    ContactMap,
    LogOptions,
    /// To rename and delete saved frequencies.
    Memories,
    /// What else there is for listening.
    Tools,
    /// Digital asks what one wants to do.
    Ask,
    /// The transceiver, the stations and the handhelds.
    OtherRadios,
    /// The other bands and the channels of a scan.
    ScanBand,
    ScanHeard,
    /// What a scan has found.
    ScanRun,
    ScanOptions,
    /// Sources and filters of the DX spots, and the band map.
    SpotOptions,
    SpotMap,
    /// One spot, the own filters and what else there is around the list.
    Spot,
    SpotFilters,
    SpotColumns,
    EarlierSpots,
    ParkSpot,
    SendSpot,
    /// The alarms for spots and one of them, the nodes of the cluster and one of them.
    SpotAlarms,
    SpotAlarm,
    SpotNodes,
    SpotNode,
    /// One handheld radio, what is written about it, its channels for satellites, one channel, its backups, and the rest.
    Handheld,
    HandheldDetails,
    HandheldSky,
    HandheldChannel,
    HandheldBackups,
    HandheldOptions,
    /// All kinds of them, and what one looks at outside while a satellite comes by.
    HandheldModels,
    HandheldGuide,
    PictureTune,
    PictureMode,
    /// The spectrum of the radio this screen works with.
    Signal,
    AirBand,
    AirMap,
    AirOptions,
    AirForecast,
    AirBeacons,
    AirBroadcast,
    AirSpace,
    AirWeb,
    Recordings,
    /// To plan a recording.
    Plan,
    /// One award, the bands and modes that count, and who is behind a callsign.
    Award,
    AwardOptions,
    AwardRows,
    AwardFiles,
    AwardCredits,
    OwnAward,
    OwnForm,
    /// All countries, one of them, the callsigns that the person knows better, and the lists of users and members.
    Countries,
    Country,
    SpecialCalls,
    SpecialCall,
    Members,
    Person,
    /// One online logbook with its lists, and a card from eQSL.
    OnlineLog,
    OnlineCard,
    /// The transceiver, with everything that is in the ribbon on a larger screen.
    Settings,
}

impl Page {
    /// The name of the list that a page is, if that shows something else each time.
    fn list(self) -> &'static str {
        match self {
            Page::Satellite => "satellite",
            Page::Passes => "passes",
            Page::Contact => "contact",
            Page::Edit => "edit contact",
            Page::ScanBand => "scan band",
            Page::ScanRun => "scan found",
            Page::SpotOptions => "spot options",
            Page::Spot => "spot",
            Page::SpotFilters => "own filters",
            Page::EarlierSpots => "earlier spots",
            Page::SpotAlarm => "spot alarm",
            Page::SpotNode => "spot node",
            Page::Handheld => "handheld",
            Page::HandheldDetails => "handheld details",
            Page::HandheldSky => "handheld sky",
            Page::HandheldChannel => "handheld channel",
            Page::HandheldOptions => "handheld options",
            Page::HandheldModels => "handheld models",
            Page::PictureTune => "picture tune",
            Page::AirBand => "propagation band",
            Page::Recordings => "recordings",
            Page::Plan => "plan",
            Page::Award => "award totals",
            Page::OwnAward => "own award",
            Page::OwnForm => "award form",
            Page::Countries => "country lines",
            Page::Country => "country",
            Page::SpecialCalls => "special callsigns",
            Page::SpecialCall => "special callsign",
            Page::Members => "members",
            Page::Person => "person",
            Page::OnlineLog => "online log",
            _ => "",
        }
    }
}

/// What opens from below while one listens.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Sheet {
    /// Mode, filter, squelch, gain, volume and step together.
    Controls,
    Radios,
    Saved,
    Mode,
    Filter,
    Squelch,
    Gain,
    Step,
    View,
    Rewind,
}

/// Whether a window of this size is that of a phone.
pub fn is_phone(size: Size<Pixels>) -> bool {
    // Two apps beside each other on an iPad leave as little room as a phone has.
    let shared = size.width < px(crate::tablet::narrowest());
    size.width.min(size.height) < px(WIDEST) || shared
}

/// The key that takes the last digit back.
pub const ERASE: char = '\u{232b}';

/// The bar at the bottom: five places.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tab {
    Listen,
    OnAir,
    Satellites,
    Digital,
    Logbook,
}

impl Tab {
    const ALL: [(Tab, &'static str, &'static str); 5] = [
        (Tab::Listen, "Listen", "listen"),
        (Tab::OnAir, "On air", "tag"),
        (Tab::Satellites, "Satellites", "sat"),
        (Tab::Digital, "Digital", "data"),
        (Tab::Logbook, "Logbook", "log"),
    ];

    /// The screens of a place, the one it begins with first.
    pub fn screens(self) -> &'static [Screen] {
        match self {
            Tab::Listen => &[
                Screen::Receive,
                Screen::Scan,
                Screen::Transmit,
                Screen::Rotator,
                Screen::Rig,
                Screen::Stations,
                Screen::Handhelds,
            ],
            Tab::OnAir => &[Screen::Spots, Screen::Propagation, Screen::Calendar],
            Tab::Satellites => &[Screen::Satellites],
            Tab::Digital => &[Screen::Digital, Screen::Ft8, Screen::Sstv, Screen::Weather],
            Tab::Logbook => &[
                Screen::Logbook,
                Screen::Online,
                Screen::Cards,
                Screen::Awards,
                Screen::Guide,
            ],
        }
    }

    pub fn name(self) -> &'static str {
        let found = Self::ALL.iter().find(|(tab, ..)| *tab == self);
        found.map_or("", |(_, name, _)| name)
    }

    /// The place a screen belongs to.
    pub fn with(screen: Screen) -> Self {
        let all = [Tab::OnAir, Tab::Satellites, Tab::Digital, Tab::Logbook];
        let found = all.into_iter().find(|t| t.screens().contains(&screen));
        found.unwrap_or(Tab::Listen)
    }

    /// Where a page belongs that was opened on this screen.
    fn of(screen: Screen, page: Page, back: &[Page]) -> Self {
        let over = |wanted: Page| page == wanted || back.contains(&wanted);
        if over(Page::Settings) || over(Page::Tools) || over(Page::OtherRadios) {
            return Tab::Listen;
        }
        match page {
            Page::Recordings | Page::Plan => Tab::Listen,
            Page::Ask => Tab::Digital,
            _ => Tab::with(screen),
        }
    }
}

impl Station {
    /// Another screen was opened: it begins with its first page.
    /// Whether a page lies over the screen.
    pub fn is_on_phone_page(&self) -> bool {
        self.phone.page != Page::Home
    }

    pub fn leave_page(&mut self) {
        self.phone.page = Page::Home;
        self.phone.back.clear();
        self.close_over();
    }

    /// What lay over the page closes, because something was tuned.
    pub fn close_over(&mut self) {
        self.phone.sheet = None;
        self.close_keys();
        self.tablet.leave();
    }

    pub fn open_page(&mut self, page: Page) {
        self.close_over();
        (self.menu, self.hint) = (None, None);
        // Going in circles must not make the way back longer.
        if let Some(place) = self.phone.back.iter().position(|p| *p == page) {
            self.phone.back.truncate(place);
        } else if self.phone.page != page {
            self.phone.back.push(self.phone.page);
            // What is new begins at its top. On the way back everything is where it was.
            self.scroll_up(page.list());
        }
        self.phone.page = page;
    }

    pub fn go_back(&mut self) {
        self.close_over();
        if let Some(page) = self.digital_page_before() {
            self.digital.page = page;
            return;
        }
        self.phone.page = match self.phone.back.pop() {
            Some(page) => page,
            // A screen that was opened from somewhere else: its place begins again.
            None if self.phone.page == Page::Home => {
                return self.open_tab(Tab::with(self.screen));
            }
            // These lie over Listen, whichever screen was left for them.
            None if matches!(
                self.phone.page,
                Page::Tools | Page::OtherRadios | Page::Settings
            ) =>
            {
                return self.show(Screen::Receive);
            }
            None => Page::Home,
        };
    }

    /// The Digital screen has pages of its own.
    fn digital_page_before(&self) -> Option<crate::digital::parts::Page> {
        let is_open = self.phone.page == Page::Home && jobs::is_digital(self.screen);
        is_open.then(|| self.digital.page.before()).flatten()
    }

    /// The name of the page one goes back to.
    fn page_before(&self) -> &'static str {
        let home = match self.screen {
            Screen::Receive => "Listen",
            Screen::Sstv => "Pictures",
            Screen::Ft8 | Screen::Digital => "Digital",
            Screen::Transmit => "Test",
            screen => screen.label(),
        };
        match self.digital_page_before() {
            Some(crate::digital::parts::Page::List) => return "List",
            Some(_) => return "Contact",
            None => {}
        }
        match self.phone.back.last() {
            Some(Page::Home) => home,
            Some(Page::Satellite) => SATELLITES[self.tracked].name,
            Some(Page::SatelliteMap | Page::ContactMap) => "Map",
            Some(Page::SkyAll) => "All",
            Some(Page::Tools) => "More",
            Some(Page::LogOptions) => "More",
            Some(Page::Ask) => "Digital",
            Some(Page::OtherRadios) => "Radios",
            Some(Page::Settings) => "Settings",
            Some(Page::Recordings) => "Recordings",
            Some(Page::AirMap) => "Map",
            Some(Page::SpotAlarms) => "Alarms",
            Some(Page::SpotNodes) => "Nodes",
            Some(Page::ScanRun) => "Scan",
            None if self.phone.page == Page::Home => Tab::with(self.screen).name(),
            None => home,
            _ => "Back",
        }
    }

    pub fn open_tab(&mut self, tab: Tab) {
        match tab {
            Tab::Listen => self.show(Screen::Receive),
            Tab::OnAir => {
                let last = self.phone.air.filter(|s| self.has_module(*s));
                let first = tab.screens().iter().find(|s| self.has_module(**s));
                self.show(last.or(first.copied()).unwrap_or(Screen::Spots));
            }
            Tab::Satellites => self.show(Screen::Satellites),
            // Digital asks first what is wanted.
            Tab::Digital => {
                self.show_last_digital();
                self.phone.page = Page::Ask;
            }
            Tab::Logbook => self.show(Screen::Logbook),
        }
    }

    /// Whether a place has anything left in the menu.
    fn has_tab(&self, tab: Tab) -> bool {
        tab == Tab::Listen || tab.screens().iter().any(|s| self.has_module(*s))
    }

    /// Opens the keys to type a frequency for this receiver.
    pub fn open_keys(&mut self, index: usize) {
        if index != self.selected() && index < self.receivers.len() {
            self.select(index);
        }
        self.entry.clear();
        if self.tablet.on {
            return self.tablet.open(tablet::Sheet::Tune);
        }
        self.phone.keys = true;
    }

    fn close_keys(&mut self) {
        self.phone.keys = false;
        self.entry.clear();
    }

    pub fn type_digit(&mut self, key: char) {
        match key {
            ERASE => {
                self.entry.pop();
            }
            _ if self.entry.len() >= 10 => {}
            '.' if self.entry.contains('.') => {}
            '.' if self.entry.is_empty() => self.entry.push_str("0."),
            _ => self.entry.push(key),
        }
    }

    /// Tunes to what was typed, in this unit.
    pub fn tune_typed(&mut self, unit: f64) {
        if let Ok(number) = self.entry.parse::<f64>() {
            self.close_keys();
            self.jump(number * unit);
        }
    }

    /// Before a field is typed into: opens the page it is on.
    pub fn show_field(&mut self, field: &str) {
        if self.phone.on && self.screen == Screen::Logbook && crate::log_form::belongs(field) {
            self.open_page(Page::Edit);
        }
    }

    /// Whether a page beside Listen has a waterfall, so that View can be opened there.
    fn shows_waterfall(&self) -> bool {
        self.phone.page == Page::Signal
            || self.phone.page == Page::Home && jobs::is_digital(self.screen)
    }

    /// Opens what belongs to the spectrum from below.
    pub fn open_view(&mut self) {
        self.open_sheet(Sheet::View);
    }

    fn open_sheet(&mut self, sheet: Sheet) {
        self.phone.sheet = Some(sheet);
        self.scroll_up("sheet content");
    }

    /// The list of saved frequencies.
    pub fn show_memories(&mut self) {
        self.open_part("Memories");
    }

    /// Switches that show a part of the window on a larger screen open it here. Returns whether it was one.
    pub fn open_part(&mut self, name: &str) -> bool {
        if self.tablet.on && name == "Memories" {
            self.show(Screen::Receive);
            self.tablet.open(tablet::Sheet::Saved);
            return true;
        }
        if !self.phone.on {
            return false;
        }
        match name {
            "Memories" => self.open_sheet(Sheet::Saved),
            "Controls" => self.open_sheet(Sheet::Filter),
            "Receivers" => self.open_sheet(Sheet::Radios),
            "Card" => self.open_contact(self.contact),
            "Contact map" => self.open_page(Page::ContactMap),
            "Sky plot" => self.open_page(Page::Satellite),
            _ => return false,
        }
        true
    }

    /// Whether something from below lies over the page.
    pub fn has_phone_sheet(&self) -> bool {
        let listens = self.phone.page == Page::Home
            && matches!(self.screen, Screen::Receive | Screen::Digital);
        self.phone.keys && self.receiver().is_some()
            || listens && self.phone.sheet.is_some()
            || self.shows_waterfall() && self.phone.sheet == Some(Sheet::View)
    }

    /// Everything between the edges of the screen that are left free by `insets`.
    pub fn phone_screen(
        &mut self,
        insets: Edges<Pixels>,
        typing: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (width, height) = self.window;
        let lies = width > height;
        self.phone.cramped = typing && lies;
        // The keyboard needs the place, and whoever types stays here.
        let below = reader::behind(self.has_phone_sheet());
        let bar = (!typing).then(|| self.tab_bar(lies, cx));
        let taken = match (typing, lies) {
            (true, _) => 0.0,
            (_, true) => SIDE,
            _ => BAR,
        };
        let area = match lies {
            true => (width - taken, height),
            false => (width, height - taken),
        };
        // The settings lie over everything and have their own.
        let open = self.dialog != Some(Dialog::Settings);
        let caution = open.then(|| self.caution(cx)).flatten();
        let room = if open { self.caution_room() } else { 0.0 };
        let area = (area.0, area.1 - room);
        let page = self.page_content(area, cx);
        // On the page to listen the message lies over the waterfall, not over the buttons.
        let listens = self.phone.page == Page::Home
            && matches!(self.screen, Screen::Receive | Screen::Digital);
        let views = self.shows_waterfall() && self.phone.sheet == Some(Sheet::View);
        let content = column()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .children(caution)
            .child(page)
            .children((!listens).then(|| self.message(cx)).flatten());
        drop(below);
        let over = match (self.phone.keys, self.phone.sheet) {
            (true, _) if self.receiver().is_some() => Some(self.key_sheet(insets, lies, cx)),
            (_, Some(sheet)) if listens || views => Some(self.listen_sheet(sheet, insets, cx)),
            _ => None,
        };
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .bg(rgb(hue().background))
            .when(!lies, |d| d.flex_col())
            .pl(insets.left)
            .pr(insets.right)
            .map(|d| match lies {
                true => d.children(bar).child(content),
                false => d.child(content).children(bar),
            })
            .children(over)
            .into_any_element()
    }

    fn page_content(&mut self, area: (f32, f32), cx: &mut Context<Self>) -> AnyElement {
        match self.phone.page {
            Page::Home => match self.screen {
                Screen::Receive => self.listen_page(area, cx),
                Screen::Satellites => self.sky_page(cx),
                Screen::Logbook => self.log_page(cx),
                Screen::Cards => self.cards_page(cx),
                Screen::Awards => self.award_list(cx),
                Screen::Online => self.online_phone(cx),
                Screen::Scan => self.scan_page(cx),
                Screen::Spots => self.spots_page(cx),
                Screen::Handhelds => self.handhelds_page(cx),
                Screen::Sstv => self.pictures_page(area, cx),
                Screen::Ft8 | Screen::Digital => self.digital_phone(area, cx),
                Screen::Weather => self.weather_phone(area, cx),
                Screen::Transmit => self.test_page(cx),
                Screen::Propagation => self.air_page(cx),
                Screen::Rig => self.rig_phone(cx),
                Screen::Rotator => self.rotator_phone(area, cx),
                Screen::Calendar => self.calendar_phone(cx),
                Screen::Guide => self.contact_guide_phone(area, cx),
                Screen::Stations => self.stations_phone(cx),
            },
            Page::Satellite => self.satellite_page(area, cx),
            Page::SatelliteMap => self.satellite_map(cx),
            Page::Passes => self.passes_page(cx),
            Page::SkyOptions => self.sky_options(cx),
            Page::SkyAlarms => self.sky_alarms(cx),
            Page::SkyAll => self.sky_all(cx),
            Page::SkyView => self.sky_view(cx),
            Page::Dish => self.qo100_part("Dish", Module::Dish, area, cx),
            Page::Beacon => self.qo100_part("Beacon", Module::Beacon, area, cx),
            Page::Talk => self.qo100_part("Talk", Module::Talk, area, cx),
            Page::Edit => self.edit_page(cx),
            Page::Contact => self.contact_page(area, cx),
            Page::ContactMap => self.log_map(cx),
            Page::LogOptions => self.log_options(cx),
            Page::Memories => self.memories_page(area, cx),
            Page::Tools => self.tools_page(cx),
            Page::Ask => self.ask_page(cx),
            Page::OtherRadios => self.other_radios_page(cx),
            Page::Award => self.award_page(cx),
            Page::AwardOptions => self.award_options(cx),
            Page::AwardRows => self.award_rows_page(cx),
            Page::AwardFiles => self.award_files_page(cx),
            Page::AwardCredits => self.award_credits_page(cx),
            Page::OwnAward => self.own_award_page(cx),
            Page::OwnForm => self.own_award_form(cx),
            Page::Countries => self.countries_page(cx),
            Page::Country => self.country_page(cx),
            Page::SpecialCalls => self.special_page(cx),
            Page::SpecialCall => self.special_form(cx),
            Page::Members => self.members_page(cx),
            Page::Person => self.person_page(cx),
            Page::OnlineLog => self.online_log_page(cx),
            Page::OnlineCard => self.online_card_page(cx),
            Page::ScanBand => self.scan_band(cx),
            Page::ScanHeard => self.scan_heard(cx),
            Page::ScanRun => self.scan_run(area, cx),
            Page::ScanOptions => self.scan_options(cx),
            Page::SpotOptions => self.spot_options(cx),
            Page::SpotMap => self.spot_map(cx),
            Page::Spot => self.spot_page(cx),
            Page::SpotFilters => self.spot_filters_page(cx),
            Page::SpotColumns => self.spot_columns_page(cx),
            Page::EarlierSpots => self.earlier_page(cx),
            Page::ParkSpot => self.park_page(cx),
            Page::SendSpot => self.send_spot_page(cx),
            Page::SpotAlarms => self.spot_alarms_page(cx),
            Page::SpotAlarm => self.spot_alarm_page(cx),
            Page::SpotNodes => self.spot_nodes_page(cx),
            Page::SpotNode => self.spot_node_page(cx),
            Page::Handheld => self.handheld_page(cx),
            Page::HandheldDetails => self.handheld_details_page(cx),
            Page::HandheldSky => self.handheld_sky_page(cx),
            Page::HandheldChannel => self.handheld_channel_page(cx),
            Page::HandheldBackups => self.handheld_backups_page(cx),
            Page::HandheldOptions => self.handheld_options_page(cx),
            Page::HandheldModels => self.handheld_models_page(cx),
            Page::HandheldGuide => self.handheld_guide_page(cx),
            Page::PictureTune => self.picture_tune(cx),
            Page::PictureMode => self.picture_mode_page(cx),
            Page::Signal => self.spectrum_page(area, cx),
            Page::AirBand => self.air_band(cx),
            Page::AirMap => self.air_map(cx),
            Page::AirOptions => self.air_options(cx),
            Page::AirForecast => self.air_forecast(cx),
            Page::AirBeacons => self.air_beacons(cx),
            Page::AirBroadcast => self.air_broadcast(cx),
            Page::AirSpace => self.air_space(area, cx),
            Page::AirWeb => self.air_web(cx),
            Page::Recordings => self.recordings_page(cx),
            Page::Plan => self.plan_page(cx),
            Page::Settings => self.settings_page(cx),
        }
    }

    fn tab_bar(&self, lies: bool, cx: &mut Context<Self>) -> Div {
        let open = Tab::of(self.screen, self.phone.page, &self.phone.back);
        // What was left out is there while it is open.
        let shown = Tab::ALL
            .into_iter()
            .filter(|(tab, ..)| *tab == open || self.has_tab(*tab));
        let tabs = shown.map(|(tab, name, picture)| {
            let color = match tab == open {
                true => hue().text_strong,
                false => hue().text_dim,
            };
            column()
                .id(name)
                .flex_1()
                .items_center()
                .justify_center()
                .gap(px(4.0))
                .text_size(px(12.0))
                .line_height(px(14.0))
                .text_color(rgb(color))
                .when(tab == open, |d| d.font_weight(MEDIUM))
                .cursor_pointer()
                .child(icon(picture, 23.0, color))
                .child(name)
                .pressed(tab == open)
                .on_click(Self::act(cx, move |s| s.open_tab(tab)))
        });
        let tabs: Vec<_> = tabs.collect();
        div()
            .relative()
            .flex()
            .flex_none()
            .bg(rgb(hue().background))
            .border_color(rgb(hue().line))
            .when(lies, |d| d.flex_col().w(px(SIDE)).border_r_1())
            .when(!lies, |d| d.h(px(BAR)).border_t_1())
            .child(Self::stays(cx))
            .children(tabs)
    }

    /// Height of the large buttons at the lower end of the open page.
    fn foot(&self) -> f32 {
        let small = self.editing.is_some();
        match (self.phone.page, self.screen) {
            _ if small => 0.0,
            (Page::ScanRun, _)
            | (Page::Home, Screen::Scan | Screen::Sstv | Screen::Weather | Screen::Rotator) => 66.0,
            (Page::Home, Screen::Ft8) if self.digital.page.before().is_none() => 66.0,
            (Page::Home, Screen::Transmit) if self.phone.morse => 66.0,
            (Page::Home, Screen::Transmit) => 84.0,
            (Page::Recordings, _) if self.tape().is_some() => 166.0,
            (Page::AirMap | Page::SatelliteMap | Page::ContactMap, _) => 84.0,
            _ => 0.0,
        }
    }

    /// What was just done or went wrong. The status bar says it on a larger screen.
    pub fn message(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let text = self.notice.as_ref().map(|n| crate::files::short(&n.0));
        let text = text.or_else(|| self.audio_error.clone());
        let problem = || Some(self.current()?.problem()?.to_string());
        let text = text.or_else(|| problem().filter(|_| self.screen == Screen::Receive))?;
        Some(
            div()
                .id("notice")
                .cursor_pointer()
                .on_click(Self::act(cx, Self::press_notice))
                .announced(text.clone())
                .absolute()
                .bottom(px(8.0 + self.foot()))
                .left(px(8.0))
                .right(px(8.0))
                .px(px(12.0))
                .py(px(9.0))
                .bg(rgb(hue().popup))
                .border_1()
                .border_color(rgb(hue().edge))
                .silent(text),
        )
    }

    /// A part as in a window of its own, of this size.
    fn part_page(
        &mut self,
        module: Module,
        area: (f32, f32),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let inside = Inside { module, bare: true };
        let content = self.within_area(inside, area, |s| s.part_content(module, cx));
        row()
            .items_stretch()
            .flex_1()
            .min_h_0()
            .bg(rgb(hue().panel))
            .child(content)
            .into_any_element()
    }

    /// Spectrum and waterfall of the radio this screen works with.
    fn signal_page(&mut self, area: (f32, f32), cx: &mut Context<Self>) -> AnyElement {
        let Some(device) = self.current().map(|r| r.device) else {
            let page = self.start_page(cx).into_any_element();
            return column().flex_1().min_h_0().child(page).into_any_element();
        };
        let inside = Inside {
            module: Module::Radio(device),
            bare: true,
        };
        // The page to listen has all of this in its sheets.
        let head = (self.screen != Screen::Receive).then(|| self.signal_head(device, cx));
        // Not the screen of the part, which is always Receive.
        let screen = self.screen;
        let pane = self.within_area(inside, area, |s| {
            s.at(At::On(screen), |s| {
                let radio = s.radio(device)?;
                Some(s.pane(radio, true, cx).into_any_element())
            })
        });
        column()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .children(head.flatten())
            .children(pane)
            .into_any_element()
    }

    /// Above the spectrum: what the radio does, how much of the band is shown, and the switch of the radio.
    fn signal_head(&self, device: usize, cx: &mut Context<Self>) -> Option<Div> {
        let radio = self.radio(device)?;
        let info = match self.recorded(device) {
            Some(text) => text.to_string(),
            // The message over the picture says why.
            None if radio.problem().is_some() => "Not connected".into(),
            None => radio.info(),
        };
        let running = radio.running;
        Some(
            row()
                .flex_none()
                .h(px(tap(26.0)))
                .pl(px(12.0))
                .bg(rgb(hue().header))
                .whitespace_nowrap()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(rgb(hue().text_soft))
                        .child(info),
                )
                .children(self.past_label(radio, cx))
                .child(
                    flat("wider", "\u{2212}")
                        .named("Zoom out")
                        .min_w(px(44.0))
                        .justify_center()
                        .on_click(Self::act(cx, move |s| s.zoom(device, 1))),
                )
                .child(
                    row()
                        .justify_center()
                        .min_w(px(66.0))
                        .child(crate::screen::khz(radio.span)),
                )
                .child(
                    flat("narrower", "+")
                        .named("Zoom in")
                        .min_w(px(44.0))
                        .justify_center()
                        .on_click(Self::act(cx, move |s| s.zoom(device, -1))),
                )
                .child(
                    flat("run", if running { "Stop" } else { "Start" })
                        .on_click(Self::act(cx, move |s| s.set_running(device, !running))),
                ),
        )
    }

    /// Large keys for a frequency, and the saved ones.
    fn key_sheet(
        &self,
        insets: Edges<Pixels>,
        lies: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let high = if lies { 44.0 } else { 54.0 };
        let typed = self.entry.parse::<f64>().is_ok_and(|n| n > 0.0);
        let key = |key: char, cx: &mut Context<Self>| {
            button(("key", key as usize), key.to_string(), false)
                .flex_1()
                .h(px(high))
                .text_size(px(22.0))
                .on_click(Self::act(cx, move |s| s.type_digit(key)))
        };
        let unit = |label: &'static str, hz: f64, on: bool, cx: &mut Context<Self>| {
            button(label, label, on)
                .flex_1()
                .h(px(high))
                .on_click(Self::act(cx, move |s| s.tune_typed(hz)))
        };
        let line = || row().gap(px(5.0));
        let shown = match self.entry.is_empty() {
            true => dim("Type it, then touch MHz or kHz").text_size(px(16.0)),
            false => div()
                .text_size(px(30.0))
                .text_color(rgb(hue().text_strong))
                .child(self.entry.clone()),
        };
        let keys = column()
            .flex_none()
            .map(|d| if lies { d.w(relative(0.5)) } else { d.w_full() })
            .px(px(8.0))
            .pb(px(8.0))
            .gap(px(5.0))
            .child(row().flex_none().h(px(high)).px(px(8.0)).child(shown))
            .child(line().children(['1', '2', '3', ERASE].map(|k| key(k, cx))))
            .child(
                line()
                    .children(['4', '5', '6'].map(|k| key(k, cx)))
                    .child(unit("GHz", 1e9, false, cx)),
            )
            .child(
                line()
                    .children(['7', '8', '9'].map(|k| key(k, cx)))
                    .child(unit("kHz", 1e3, false, cx)),
            )
            .child(
                line()
                    .children(['.', '0'].map(|k| key(k, cx)))
                    // As wide as two keys and the space between them.
                    .child(unit("MHz", 1e6, typed, cx).flex_grow(2.0).ml(px(0.0))),
            );
        let saved = column()
            .id("saved frequencies")
            .flex_1()
            .min_h_0()
            .min_w_0()
            .p(px(10.0))
            .overflow_y_scroll()
            .child(self.saved_list(cx));
        let sheet = column()
            .id("key sheet")
            .occlude()
            .w_full()
            .h(relative(if lies { 0.94 } else { 0.86 }))
            .pb(insets.bottom)
            .pl(insets.left)
            .pr(insets.right)
            .bg(rgb(hue().panel))
            .on_mouse_down(MouseButton::Left, |_: &MouseDownEvent, _, cx| {
                cx.stop_propagation()
            })
            .child(
                row()
                    .flex_none()
                    .h(px(46.0))
                    .pl(px(12.0))
                    .bg(rgb(hue().header))
                    .child(bold(format!("Frequency of receiver {}", self.selected() + 1)).flex_1())
                    .child(flat("cancel", "Cancel").on_click(Self::act(cx, Self::close_keys))),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .when(!lies, |d| d.flex_col())
                    .child(keys)
                    .child(self.scrolls("saved frequencies", saved, cx)),
            );
        Self::cover("key cover", "Frequency", cx, Self::close_keys)
            .flex()
            .flex_col()
            .justify_end()
            .bg(rgba(0x00000080))
            .child(sheet)
    }

    fn memories_page(&mut self, area: (f32, f32), cx: &mut Context<Self>) -> AnyElement {
        let above = !self.phone.cramped;
        let title = above.then(|| self.small_title("Saved frequencies", None, cx));
        let area = (area.0, area.1 - if above { 50.0 } else { 0.0 });
        let list = self.part_page(Module::Memories, area, cx);
        column()
            .flex_1()
            .min_h_0()
            .children(title)
            .child(list)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test::{Device, Running};
    use gpui::size;

    #[test]
    fn only_a_phone_gets_this_layout() {
        for (width, height, phone) in [
            (428.0, 926.0, true),
            (926.0, 428.0, true),
            (1366.0, 1024.0, false),
            (744.0, 1133.0, false),
            (1280.0, 720.0, false),
        ] {
            assert_eq!(is_phone(size(px(width), px(height))), phone, "{width}");
        }
    }

    #[test]
    fn a_page_belongs_to_the_tab_it_was_opened_from() {
        let of = |screen, page, back: &[Page]| Tab::of(screen, page, back);
        assert_eq!(of(Screen::Receive, Page::Home, &[]), Tab::Listen);
        assert_eq!(of(Screen::Scan, Page::Home, &[Page::Tools]), Tab::Listen);
        assert_eq!(of(Screen::Logbook, Page::Tools, &[]), Tab::Listen);
        let recordings = of(Screen::Receive, Page::Recordings, &[Page::Home]);
        assert_eq!(recordings, Tab::Listen);
        assert_eq!(of(Screen::Propagation, Page::AirMap, &[]), Tab::OnAir);
        assert_eq!(of(Screen::Sstv, Page::Home, &[Page::Ask]), Tab::Digital);
        assert_eq!(of(Screen::Ft8, Page::Ask, &[]), Tab::Digital);
        assert_eq!(of(Screen::Awards, Page::Award, &[]), Tab::Logbook);
        assert_eq!(of(Screen::Rig, Page::Home, &[]), Tab::Listen);
        assert_eq!(of(Screen::Rig, Page::Settings, &[]), Tab::Listen);
        assert_eq!(
            of(
                Screen::Satellites,
                Page::Dish,
                &[Page::Home, Page::Satellite]
            ),
            Tab::Satellites
        );
    }

    #[gpui::test]
    fn every_page_and_sheet_can_be_pressed(cx: &mut gpui::TestAppContext) {
        use Page::*;
        let sky = [
            Satellite,
            SatelliteMap,
            Passes,
            SkyOptions,
            SkyAlarms,
            SkyView,
            Dish,
            Beacon,
            Talk,
        ];
        let log = [Edit, Contact, ContactMap, LogOptions];
        let scan = [ScanBand, ScanHeard, ScanRun, ScanOptions];
        let spots = [
            SpotOptions,
            SpotMap,
            Spot,
            SpotFilters,
            SpotColumns,
            EarlierSpots,
            ParkSpot,
            SendSpot,
        ];
        let air = [
            AirBand,
            AirMap,
            AirOptions,
            AirForecast,
            AirBeacons,
            AirBroadcast,
            AirSpace,
            AirWeb,
        ];
        let rest = [
            Memories,
            Tools,
            Signal,
            Recordings,
            Plan,
            Settings,
            Ask,
            OtherRadios,
        ];
        let pages = [
            (Screen::Satellites, &sky[..]),
            (Screen::Logbook, &log),
            (Screen::Scan, &scan),
            (Screen::Spots, &spots),
            (
                Screen::Handhelds,
                &[
                    Handheld,
                    HandheldDetails,
                    HandheldSky,
                    HandheldChannel,
                    HandheldBackups,
                    HandheldOptions,
                    HandheldModels,
                    HandheldGuide,
                ],
            ),
            (Screen::Sstv, &[PictureTune, PictureMode]),
            (Screen::Propagation, &air),
            (Screen::Receive, &rest),
            (
                Screen::Awards,
                &[
                    Award,
                    AwardOptions,
                    AwardRows,
                    AwardFiles,
                    AwardCredits,
                    OwnAward,
                    OwnForm,
                    Person,
                ],
            ),
            (Screen::Online, &[OnlineLog, OnlineCard]),
        ];
        let mut app = Running::start(cx, Device::Iphone);
        app.fill();
        for (screen, pages) in pages {
            for page in pages {
                app.press(80, |s| {
                    s.show(screen);
                    s.dialog = None;
                    s.phone.contact = s.contacts.first().map(|c| c.id.clone());
                    (s.phone.page, s.phone.sheet) = (*page, None);
                });
            }
        }
        for sheet in [
            Sheet::Controls,
            Sheet::Radios,
            Sheet::Saved,
            Sheet::Mode,
            Sheet::Filter,
            Sheet::Squelch,
            Sheet::Gain,
            Sheet::Step,
            Sheet::View,
            Sheet::Rewind,
        ] {
            app.press(80, |s| {
                s.show(Screen::Receive);
                s.dialog = None;
                (s.phone.page, s.phone.sheet) = (Home, Some(sheet));
            });
        }
        app.press(80, |s| {
            s.show(Screen::Ft8);
            s.dialog = None;
            s.phone.sheet = Some(Sheet::View);
        });
    }
}
