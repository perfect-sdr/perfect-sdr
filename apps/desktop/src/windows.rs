// SPDX-License-Identifier: MPL-2.0

//! Parts of the app in windows of their own, for example a waterfall that fills a second monitor.
//!
//! A part is either in its screen or in its own window, never in both. Which ones are out, where and how large is
//! kept in the settings. All windows draw the same [`Station`]; a [`PartWindow`] only knows which part it shows.

use std::cell::Cell;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Bounds, Context, DisplayId, Div, Entity, FocusHandle, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Render, Role, SharedString,
    Stateful, TitlebarOptions, Window, WindowBounds, WindowHandle, WindowOptions, div, point, px,
    rgb, size,
};

use crate::borders::Part;
use crate::choice::At;
use crate::cluster::maps;
use crate::config::Config;
use crate::config::Place;
use crate::orbit::SATELLITES;
use crate::reader;
use crate::search::Kind;
use crate::station::*;
use crate::theme::*;
use crate::words::{prelude::*, t};

/// The app icon. Linux asks for it with every window; the others take it from the program file.
pub fn app_icon() -> Option<Arc<image::RgbaImage>> {
    static ICON: LazyLock<Option<Arc<image::RgbaImage>>> = LazyLock::new(|| {
        let png = include_bytes!("../assets/icon/linux/128.png");
        let picture = image::load_from_memory(png).ok()?;
        Some(Arc::new(picture.into_rgba8()))
    });
    ICON.clone()
}

/// Height of the bar at the top of the window.
const BAR: f32 = 32.0;
/// How long the bar stays in full screen after the mouse was moved.
const BAR_TIME: Duration = Duration::from_secs(3);

/// A part of a screen that can have its own window.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Module {
    /// Spectrum and waterfall of this device.
    Radio(usize),
    Controls,
    Receivers,
    Memories,
    Map,
    Frequencies,
    Passes,
    Picture,
    Transmit,
    Card,
    ContactMap,
    PropagationMap,
    Bands,
    Broadcast,
    Magnetic,
    SunChart,
    SolarCycle,
    Beacons,
    Panorama,
    Found,
    ScanControls,
    /// The parts of the QO-100 screen.
    CloseUp,
    Beacon,
    Dish,
    Talk,
    /// Who is on the air, as a list and beside the scale of a band.
    Spots,
    /// The parts of the Digital screen.
    DigitalText,
    DigitalMacros,
    DigitalContact,
    /// The map of the quick contacts.
    DigitalMap,
    /// One of the band maps, counted from 0.
    BandMap(usize),
    /// Which shortwave stations send when.
    Schedule,
    /// What to say and when a contact counts.
    Guide,
    /// One more satellite, by its number. The followed one is in the parts above.
    Satellite(u64),
}

impl Module {
    /// All but the radios and the satellites.
    const BOXES: [Module; 32] = [
        Module::DigitalMap,
        Module::Guide,
        Module::Schedule,
        Module::DigitalText,
        Module::DigitalMacros,
        Module::DigitalContact,
        Module::Spots,
        Module::BandMap(0),
        Module::Controls,
        Module::Receivers,
        Module::Memories,
        Module::Map,
        Module::Frequencies,
        Module::Passes,
        Module::Picture,
        Module::Transmit,
        Module::Card,
        Module::ContactMap,
        Module::PropagationMap,
        Module::Bands,
        Module::Broadcast,
        Module::Magnetic,
        Module::SunChart,
        Module::SolarCycle,
        Module::Beacons,
        Module::Panorama,
        Module::Found,
        Module::ScanControls,
        Module::CloseUp,
        Module::Beacon,
        Module::Dish,
        Module::Talk,
    ];

    /// The parts of the Satellites screen while QO-100 is followed, without the radio.
    const QO100: [Module; 4] = [Module::CloseUp, Module::Beacon, Module::Dish, Module::Talk];

    /// Whether it shows or changes the selected receiver. The list of receivers selects by itself.
    pub fn follows_receiver(self) -> bool {
        matches!(
            self,
            Module::Controls
                | Module::Memories
                | Module::Frequencies
                | Module::Picture
                | Module::Transmit
                | Module::Broadcast
                | Module::Beacons
                | Module::Panorama
                | Module::Found
                | Module::ScanControls
                | Module::CloseUp
                | Module::Beacon
                | Module::Talk
                | Module::DigitalText
                | Module::DigitalContact
        )
    }

    /// The name in the settings file and for MCP.
    pub fn key(self) -> String {
        match self {
            Module::Radio(device) => format!("radio {device}"),
            Module::BandMap(map) if map > 0 => format!("band map {}", map + 1),
            Module::Satellite(number) => format!("satellite {number}"),
            other => other.title().to_lowercase(),
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        let map = key.strip_prefix("band map ").and_then(|n| n.parse().ok());
        if let Some(number) = map.filter(|n| (2..=maps::MOST).contains(n)) {
            return Some(Module::BandMap(number - 1));
        }
        if let Some(number) = key.strip_prefix("satellite ").and_then(|n| n.parse().ok()) {
            return Some(Module::Satellite(number));
        }
        let radio = key.strip_prefix("radio ").and_then(|n| n.parse().ok());
        match radio {
            Some(device) => (device < DEVICES.len()).then_some(Module::Radio(device)),
            None => Self::BOXES.into_iter().find(|m| m.key() == key),
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Module::Radio(_) => "Radio",
            Module::Controls => "Controls",
            Module::Receivers => "Receivers",
            Module::Memories => "Memories",
            Module::Map => "Satellite map",
            Module::Frequencies => "Frequencies",
            Module::Passes => "Passes",
            Module::Picture => "Picture",
            Module::Transmit => "Transmit",
            Module::Card => "Card",
            Module::ContactMap => "Contact map",
            Module::PropagationMap => "Propagation map",
            Module::Bands => "Bands",
            Module::Broadcast => "Shortwave broadcast",
            Module::Magnetic => "Magnetic field",
            Module::SunChart => "Sun, 30 days",
            Module::SolarCycle => "Solar cycle",
            Module::Beacons => "Beacons",
            Module::Panorama => "Whole band",
            Module::Found => "Found signals",
            Module::ScanControls => "Scan controls",
            Module::CloseUp => "Close-up",
            Module::Beacon => "Beacon",
            Module::Dish => "Dish",
            Module::Talk => "Talk",
            Module::Spots => "Spots",
            Module::DigitalText => "Received text",
            Module::DigitalMacros => "Macros",
            Module::DigitalContact => "Contact",
            Module::DigitalMap => "Digital map",
            Module::BandMap(_) => "Band map",
            Module::Satellite(_) => "Satellite",
            Module::Schedule => crate::broadcast::TITLE,
            Module::Guide => crate::contact_guide::TITLE,
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Module::Radio(_) => "spec",
            Module::Controls => "dsp",
            Module::Receivers => "rx",
            Module::Memories => "mem",
            Module::Map | Module::Satellite(_) => "sat",
            Module::Frequencies => "tag",
            Module::Passes => "clock",
            Module::Picture => "sstv",
            Module::Transmit => "radio",
            Module::Card => "qsl",
            Module::ContactMap | Module::PropagationMap | Module::DigitalMap => "map",
            Module::Bands => "spec",
            Module::Broadcast => "listen",
            Module::Magnetic => "dish",
            Module::SunChart | Module::SolarCycle => "spec",
            Module::Beacons => "tx",
            Module::Panorama => "wf",
            Module::Found => "tag",
            Module::ScanControls => "dsp",
            Module::CloseUp => "zoom",
            Module::Beacon => "lock",
            Module::Dish => "dish",
            Module::Talk => "radio",
            Module::Spots => "tag",
            Module::DigitalText => "data",
            Module::DigitalMacros => "key",
            Module::DigitalContact => "log",
            Module::BandMap(_) => "scale",
            Module::Schedule => "listen",
            Module::Guide => "guide",
        }
    }

    /// The parts of a screen, without the radios.
    pub fn of(screen: Screen) -> &'static [Module] {
        match screen {
            Screen::Receive => &[
                Module::Controls,
                Module::Receivers,
                Module::Memories,
                Module::Transmit,
            ],
            Screen::Satellites => &[Module::Map, Module::Frequencies, Module::Passes],
            Screen::Propagation => &[
                Module::PropagationMap,
                Module::Bands,
                Module::Broadcast,
                Module::Magnetic,
                Module::SunChart,
                Module::SolarCycle,
                Module::Beacons,
                Module::Schedule,
            ],
            Screen::Scan => &[Module::Panorama, Module::Found, Module::ScanControls],
            Screen::Sstv => &[Module::Picture],
            Screen::Digital => &[
                Module::DigitalText,
                Module::DigitalMacros,
                Module::DigitalContact,
            ],
            Screen::Ft8 => &[Module::DigitalMap],
            Screen::Weather => &[],
            Screen::Logbook => &[Module::Card, Module::ContactMap],
            Screen::Cards | Screen::Awards | Screen::Online | Screen::Handhelds => &[],
            Screen::Transmit
            | Screen::Rig
            | Screen::Rotator
            | Screen::Calendar
            | Screen::Stations => &[],
            Screen::Guide => &[Module::Guide],
            Screen::Spots => &[Module::Spots, Module::BandMap(0)],
        }
    }

    /// The screen a part belongs to, whose receiver it works with.
    pub fn screen(self) -> Screen {
        if Module::QO100.contains(&self) || matches!(self, Module::Satellite(_)) {
            return Screen::Satellites;
        }
        if matches!(self, Module::BandMap(_)) {
            return Screen::Spots;
        }
        let own = |s: &Screen| Module::of(*s).contains(&self);
        Screen::ALL.into_iter().find(own).unwrap_or(Screen::Receive)
    }

    /// Size of a new window.
    fn usual(self) -> (f32, f32) {
        match self {
            Module::Radio(_) => (1100.0, 640.0),
            Module::Controls => (300.0, 760.0),
            Module::Receivers => (1000.0, 300.0),
            Module::Memories => (380.0, 620.0),
            Module::Map => (1100.0, 580.0),
            Module::Frequencies => (340.0, 460.0),
            Module::Passes => (660.0, 760.0),
            Module::Picture => (560.0, 700.0),
            Module::Transmit => (460.0, 480.0),
            Module::Card => (460.0, 460.0),
            Module::ContactMap => (640.0, 420.0),
            Module::PropagationMap => (1100.0, 600.0),
            Module::Bands => (560.0, 420.0),
            Module::Broadcast => (460.0, 320.0),
            Module::Magnetic => (620.0, 300.0),
            Module::SunChart => (760.0, 620.0),
            Module::SolarCycle => (900.0, 420.0),
            Module::Beacons => (620.0, 300.0),
            Module::Panorama => (1100.0, 640.0),
            Module::Found => (900.0, 420.0),
            Module::ScanControls => (320.0, 760.0),
            Module::CloseUp => (640.0, 420.0),
            Module::Beacon => (320.0, 360.0),
            Module::Dish => (380.0, 340.0),
            Module::Talk => (400.0, 780.0),
            Module::Spots => (980.0, 620.0),
            Module::DigitalText => (820.0, 560.0),
            Module::DigitalMacros => (560.0, 260.0),
            Module::DigitalContact => (400.0, 560.0),
            Module::DigitalMap => (860.0, 560.0),
            Module::BandMap(_) => (300.0, 860.0),
            Module::Satellite(_) => (720.0, 580.0),
            Module::Schedule => (1320.0, 720.0),
            Module::Guide => (1060.0, 860.0),
        }
    }

    /// The part a box of the screen belongs to.
    pub fn at(part: Part) -> Option<Self> {
        Some(match part {
            Part::Controls => Module::Controls,
            Part::Receivers => Module::Receivers,
            Part::Memories => Module::Memories,
            Part::Frequencies => Module::Frequencies,
            Part::Passes => Module::Passes,
            Part::Picture => Module::Picture,
            Part::Transmit => Module::Transmit,
            Part::Card => Module::Card,
            Part::Talk => Module::Talk,
            Part::PassMap
            | Part::Beside
            | Part::Messages
            | Part::Stations
            | Part::Water
            | Part::WorldMap
            | Part::Details => return None,
        })
    }
}

/// The window that is being drawn, if it is not the main one.
#[derive(Clone, Copy)]
pub struct Inside {
    pub module: Module,
    /// Without its head, for full screen.
    pub bare: bool,
}

/// A window that is opening or open.
pub enum Opened {
    Soon,
    Window(WindowHandle<PartWindow>),
}

pub struct PartWindow {
    station: Entity<Station>,
    module: Module,
    focus: FocusHandle,
    /// When the mouse was moved last, and where it was.
    moved: Cell<(Instant, gpui::Point<Pixels>)>,
}

impl PartWindow {
    fn new(
        station: Entity<Station>,
        module: Module,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        cx.observe(&station, |_, _, cx| cx.notify()).detach();
        cx.on_focus_lost(window, |this, window, cx| window.focus(&this.focus, cx))
            .detach();
        let id = window.window_handle().window_id();
        cx.on_release(move |_, _| reader::forget(id)).detach();
        let closing = station.clone();
        window.on_window_should_close(cx, move |_, cx| {
            closing.update(cx, |s, cx| {
                s.put_back(module);
                cx.notify();
            });
            true
        });
        Self {
            station,
            module,
            focus,
            moved: Cell::new((Instant::now(), Default::default())),
        }
    }
}

impl Render for PartWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let position = window.mouse_position();
        if self.moved.get().1 != position {
            self.moved.set((Instant::now(), position));
        }
        let bare = window.is_fullscreen() && self.moved.get().0.elapsed() > BAR_TIME;
        let inside = Inside {
            module: self.module,
            bare,
        };
        if self.station.read(cx).lock.is_on() {
            return crate::lock::covered().into_any_element();
        }
        self.station
            .update(cx, |s, cx| s.part_window(inside, &self.focus, window, cx))
    }
}

/// F11 fills the screen, Escape leaves it again.
pub fn screen_key(event: &KeyDownEvent, window: &Window) -> bool {
    let key = event.keystroke.key.as_str();
    let hit = key == "f11" || (key == "escape" && window.is_fullscreen());
    if hit {
        window.toggle_fullscreen();
    }
    hit
}

/// The displays, in the order of their numbers for MCP.
pub fn monitors(cx: &App) -> Vec<(String, Bounds<Pixels>)> {
    let name = |d: &std::rc::Rc<dyn gpui::PlatformDisplay>| {
        d.uuid().map_or(String::new(), |id| id.to_string())
    };
    cx.displays()
        .iter()
        .map(|d| (name(d), d.bounds()))
        .collect()
}

/// Where a window is now. What the system does not tell stays as it was.
fn place_of(window: &Window, old: Place, cx: &App) -> Place {
    let mut new = old;
    new.full = window.is_fullscreen();
    let monitor = window.display(cx).and_then(|d| d.uuid().ok());
    new.monitor = monitor.map_or(new.monitor, |id| id.to_string());
    let (WindowBounds::Windowed(b) | WindowBounds::Maximized(b) | WindowBounds::Fullscreen(b)) =
        window.window_bounds();
    // X11 tells the size of the screen here, not the one to go back to.
    if !new.full && b.size.width > px(0.0) {
        (new.x, new.y) = (b.origin.x.into(), b.origin.y.into());
        (new.width, new.height) = (b.size.width.into(), b.size.height.into());
    }
    new
}

/// Size of the main window at the first start.
const USUAL: (f32, f32) = (1440.0, 900.0);

/// The switch for a main window that always begins like that.
pub const START_FULL: &str = "Start in full screen";

/// Whether the main window fills the screen at the start: because it did at the end, or because it always shall.
pub fn starts_full(config: &Config) -> bool {
    let always = config.set.get(START_FULL).is_some_and(|on| on == "true");
    always || config.main.as_ref().is_some_and(|p| p.full)
}

/// Where the main window opens: where it was, if that is still on a monitor, or in the middle.
pub fn main_window(config: &Config, cx: &App) -> (WindowBounds, Option<DisplayId>) {
    let middle = |width: f32, height: f32| Bounds::centered(None, size(px(width), px(height)), cx);
    let full = starts_full(config);
    let whole = |bounds| match full {
        true => WindowBounds::Fullscreen(bounds),
        false => WindowBounds::Windowed(bounds),
    };
    let Some(place) = &config.main else {
        return (whole(middle(USUAL.0, USUAL.1)), None);
    };
    let bounds = Bounds {
        origin: point(px(place.x), px(place.y)),
        size: size(px(place.width), px(place.height)),
    };
    // Its title has to be within reach.
    let title = point(bounds.center().x, bounds.origin.y + px(10.0));
    let display = cx
        .displays()
        .into_iter()
        .find(|d| d.bounds().contains(&title));
    let bounds = match display {
        Some(_) => bounds,
        None => middle(place.width, place.height),
    };
    (whole(bounds), display.map(|d| d.id()))
}

impl Station {
    /// Whether the part is missing in its screen because it has a window.
    pub fn is_out(&self, module: Module) -> bool {
        self.config.windows.contains_key(&module.key())
    }

    /// Whether there is anything to show. A radio must be connected.
    pub fn exists(&self, module: Module) -> bool {
        match module {
            Module::Radio(device) => self.radio(device).is_some(),
            Module::BandMap(map) => map < self.band_maps().len(),
            Module::Satellite(number) => SATELLITES.iter().any(|s| s.number == number),
            _ => true,
        }
    }

    pub fn window_title(&self, module: Module) -> String {
        match module {
            Module::Radio(device) => self
                .radio(device)
                .map_or_else(|| module.title().into(), |r| r.name().to_string()),
            Module::BandMap(map) if self.band_maps().len() > 1 => {
                format!("Band map, {}", self.map_title(map))
            }
            Module::Satellite(number) => SATELLITES
                .iter()
                .find(|s| s.number == number)
                .map_or(module.title(), |s| s.name)
                .into(),
            _ => module.title().into(),
        }
    }

    /// Gives the part its own window. It opens a moment later, see [`Station::arrange_windows`].
    pub fn take_out(&mut self, module: Module) {
        if self.is_out(module) {
            return;
        }
        let (width, height) = module.usual();
        // Not exactly above each other.
        let step = 40.0 * (self.config.windows.len() % 8 + 1) as f32;
        let place = Place {
            x: step,
            y: step,
            width,
            height,
            full: false,
            monitor: String::new(),
        };
        self.config.windows.insert(module.key(), place);
        if module == Module::Radio(self.maximized.unwrap_or(usize::MAX)) {
            self.maximized = None;
        }
        self.menu = None;
        self.hint = None;
        self.save();
    }

    pub fn put_back(&mut self, module: Module) {
        self.config.windows.remove(&module.key());
        if self.front == Some(module) {
            self.touched(None);
        }
        self.save();
    }

    /// Opens the window again in another place.
    pub fn place_window(&mut self, module: Module, full: bool, monitor: Option<String>) {
        self.take_out(module);
        if let Some(place) = self.config.windows.get_mut(&module.key()) {
            place.full = full;
            if let Some(monitor) = monitor {
                place.monitor = monitor;
            }
        }
        self.again.insert(module);
        self.save();
    }

    /// Opens and closes windows until they are those in the settings.
    pub fn arrange_windows(&mut self, cx: &mut Context<Self>) {
        // A second window would cover the whole screen of a tablet, without a way back.
        if crate::MOBILE {
            if !self.config.windows.is_empty() {
                self.config.windows.clear();
                self.again.clear();
                self.touched(None);
                self.save();
                self.notice = Some(("There is room for one window only here".into(), self.ticks));
            }
            return;
        }
        let wanted: Vec<Module> = self
            .config
            .windows
            .keys()
            .filter_map(|key| Module::from_key(key))
            .filter(|m| self.exists(*m))
            .collect();
        let again = std::mem::take(&mut self.again);
        let (mut closing, mut kept) = (Vec::new(), std::collections::HashMap::new());
        for (module, opened) in self.windows.drain() {
            match opened {
                Opened::Window(handle) if !wanted.contains(&module) || again.contains(&module) => {
                    closing.push(handle)
                }
                opened => {
                    if matches!(opened, Opened::Soon) && again.contains(&module) {
                        self.again.insert(module);
                    }
                    kept.insert(module, opened);
                }
            }
        }
        self.windows = kept;
        for handle in closing {
            // Fails if the window was closed by hand.
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        }
        for module in wanted {
            if !self.windows.contains_key(&module) {
                self.windows.insert(module, Opened::Soon);
                self.open(module, cx);
            }
        }
    }

    fn open(&self, module: Module, cx: &mut Context<Self>) {
        let place = self.config.windows[&module.key()].clone();
        let bounds = Bounds {
            origin: point(px(place.x), px(place.y)),
            size: size(px(place.width), px(place.height)),
        };
        let display = cx.displays().into_iter().find(|d| {
            d.uuid()
                .is_ok_and(|id| !place.monitor.is_empty() && id.to_string() == place.monitor)
        });
        let options = WindowOptions {
            window_bounds: Some(if place.full {
                WindowBounds::Fullscreen(bounds)
            } else {
                WindowBounds::Windowed(bounds)
            }),
            display_id: display.map(|d| d.id()),
            window_min_size: Some(size(px(240.0), px(160.0))),
            titlebar: Some(TitlebarOptions {
                title: Some(format!("{} - Perfect SDR", t(self.window_title(module))).into()),
                ..Default::default()
            }),
            app_id: Some("perfect-sdr".into()),
            icon: app_icon(),
            ..Default::default()
        };
        let station = cx.entity();
        let opening = cx.open_window(options, move |window, cx| {
            cx.new(|cx| PartWindow::new(station, module, window, cx))
        });
        cx.spawn(async move |this, cx| {
            let result = opening.await;
            let _ = this.update(cx, |s, cx| {
                match result {
                    Ok(handle) => {
                        s.windows.insert(module, Opened::Window(handle));
                    }
                    Err(e) => {
                        s.windows.remove(&module);
                        s.put_back(module);
                        s.complain("app", format!("Cannot open a window: {e}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The window that was clicked last has the menus. Those of another one close.
    pub fn touched(&mut self, module: Option<Module>) {
        self.use_radio_screen();
        self.leave_digit();
        self.lock.touched();
        self.carets.touched();
        if module.is_none() {
            // Somebody uses it the way it is.
            self.opens_full = false;
        }
        if self.front != module {
            self.front = module;
            self.menu = None;
            self.cluster.list.menu = None;
            self.hint = None;
            self.popup = None;
        }
    }

    /// Runs something while sizes are those of another window.
    pub fn within<T>(
        &mut self,
        inside: Inside,
        window: &Window,
        run: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let area = window.viewport_size();
        self.within_area(inside, (f32::from(area.width), f32::from(area.height)), run)
    }

    /// The same for a part that has this much room.
    pub fn within_area<T>(
        &mut self,
        inside: Inside,
        area: (f32, f32),
        run: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let main = std::mem::replace(&mut self.window, area);
        self.inside = Some(inside);
        let result = self.at(At::On(inside.module.screen()), run);
        self.inside = None;
        self.window = main;
        result
    }

    /// Width or height a part has in its own window.
    pub fn extent_inside(&self, part: Part) -> Option<f32> {
        let inside = self.inside.filter(|i| Module::at(part) == Some(i.module))?;
        let (w, h) = self.window;
        let h = if inside.bare { h } else { h - BAR };
        Some(match part {
            Part::Receivers => h,
            // It can be scrolled.
            Part::Picture | Part::Card if phone() && h > w => w,
            // As large as they fit with what is below the picture.
            Part::Picture => ((h - 250.0) / 0.775 + 24.0).clamp(320.0, w.max(320.0)),
            Part::Card => ((h - 170.0) / 0.643 + 24.0).clamp(320.0, w.max(320.0)),
            _ => w,
        })
    }

    /// Notes where the window is, to open it there the next time.
    fn note_window(&mut self, module: Module, window: &Window, cx: &App) {
        // Its place was just changed, and the window is about to go there.
        if self.again.contains(&module) {
            return;
        }
        if let Some(place) = self.config.windows.get_mut(&module.key()) {
            *place = place_of(window, place.clone(), cx);
        }
    }

    /// The same for the main window.
    pub fn note_main_window(&mut self, window: &Window, cx: &App) {
        let old = self.config.main.take().unwrap_or(Place {
            x: 0.0,
            y: 0.0,
            width: USUAL.0,
            height: USUAL.1,
            full: false,
            monitor: String::new(),
        });
        if self.opens_full && !window.is_fullscreen() {
            self.config.main = Some(old);
            return;
        }
        self.opens_full = false;
        self.config.main = Some(place_of(window, old, cx));
    }

    fn part_window(
        &mut self,
        inside: Inside,
        focus: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let module = inside.module;
        let menus = self.front == Some(module);
        let open = [
            (reader::POPUP, self.popup.is_some()),
            (
                reader::MENU,
                self.menu.is_some() || self.cluster.list.menu.is_some(),
            ),
            (reader::HINT, self.hint.is_some()),
            (reader::SEARCH, self.search.is_open()),
        ];
        let open = open.into_iter().filter(|(_, open)| menus && *open);
        let open = open.fold(0, |all, (bit, _)| all | bit);
        reader::begin(window, cx);
        let area = window.viewport_size();
        let area = (f32::from(area.width), f32::from(area.height));
        self.within_area(inside, area, |s| s.follow_focus(focus, open, window, cx));
        let screen = reader::behind(open != 0);
        self.note_window(module, window, cx);
        self.take_picture(Some(module));
        set_phone(false);
        set_tablet(false);
        let (content, choice) = self.within(inside, window, |s| {
            let choice = !inside.bare && module.follows_receiver();
            let choice = choice.then(|| s.receiver_choice(cx));
            (s.part_content(module, cx), choice)
        });
        let bar = (!inside.bare).then(|| self.window_bar(module, window.is_fullscreen(), cx));
        drop(screen);
        let own = focus.clone();
        let below = |this: u8| reader::behind(reader::is_below(this, open));
        let search = self.search_window(menus, window, cx);
        div()
            .id("part window")
            .part(Role::Group, module.title())
            .track_focus(focus)
            .capture_any_mouse_down({
                let focus = focus.clone();
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    window.prevent_default();
                    window.focus(&focus, cx);
                    this.touched(Some(module));
                })
            })
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                this.touched(Some(module));
                if this.within_area(inside, area, |s| s.steer(&own, event, window, cx)) {
                    return;
                }
                let menu = this.menu.is_some() || this.cluster.list.menu.is_some();
                let menu = menu || this.hint.is_some() || this.search.is_open();
                let menu = menu || this.records_key();
                if menu || !screen_key(event, window) {
                    this.at(At::On(module.screen()), |s| s.key(event, cx));
                    this.within_area(inside, area, Self::steered);
                }
            }))
            .capture_key_up(cx.listener(|this, event, _, _| this.key_up(event)))
            .on_modifiers_changed(
                cx.listener(|this, event: &gpui::ModifiersChangedEvent, _, _| {
                    this.modifiers_changed(&event.modifiers)
                }),
            )
            .on_mouse_move(
                cx.listener(move |this, event: &MouseMoveEvent, window, cx| {
                    this.within(inside, window, |s| s.moved(event, cx));
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, _| this.released()),
            )
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(rgb(hue().panel))
            .text_color(rgb(hue().text))
            .font_family(theme().font.clone())
            .text_size(px(normal()))
            .line_height(px(18.0))
            .when(!inside.bare, |d| {
                d.children(bar)
                    .children(choice.map(|c| row().flex_none().h(px(30.0)).child(c)))
            })
            .child(
                row()
                    .items_stretch()
                    .justify_center()
                    .flex_1()
                    .min_h_0()
                    .child(content),
            )
            .children(self.popup.filter(|_| menus).map(|popup| {
                let _below = below(reader::POPUP);
                self.list(popup, window, cx)
            }))
            .children(self.menu.filter(|_| menus).map(|menu| {
                let _below = below(reader::MENU);
                self.context_menu(menu, window, cx)
            }))
            .children(menus.then(|| self.spot_menu(window, cx)).flatten())
            .children(self.hint.filter(|_| menus).map(|hint| {
                let _below = below(reader::HINT);
                self.explanation(hint, window, cx)
            }))
            .children(search)
            .into_any_element()
    }

    pub fn part_content(&mut self, module: Module, cx: &mut Context<Self>) -> AnyElement {
        match module {
            Module::Radio(device) => match self.radio(device) {
                Some(radio) => self.pane(radio, true, cx).into_any_element(),
                None => dim("Not connected").into_any_element(),
            },
            Module::Controls => self.controls(cx).into_any_element(),
            Module::Receivers => self.table(cx).flex_1().into_any_element(),
            Module::Memories => self.memory_list(cx).into_any_element(),
            Module::Map => self.live_map(cx).flex_1().min_w_0().into_any_element(),
            Module::Frequencies => self.frequencies(cx).into_any_element(),
            Module::Passes => self.selected_pass(cx).into_any_element(),
            Module::Picture => self.sstv(cx).into_any_element(),
            Module::Transmit => self.transmit(cx).into_any_element(),
            Module::Card => {
                let width = px(self.extent(Part::Card));
                let card = self.contact_card(cx);
                column().w(width).child(card).into_any_element()
            }
            Module::ContactMap => self.contact_map(cx).flex_1().min_w_0().into_any_element(),
            Module::PropagationMap => self.propagation_map(cx).into_any_element(),
            Module::Bands => self.band_table(cx).flex_1().into_any_element(),
            Module::Broadcast => self.broadcast_bands(cx).into_any_element(),
            Module::Magnetic => self.magnetic_field(cx).flex_1().into_any_element(),
            Module::SunChart => self.month_box(cx).flex_1().into_any_element(),
            Module::SolarCycle => self.cycle_box(cx).flex_1().into_any_element(),
            Module::Beacons => self.beacon_table(cx).into_any_element(),
            Module::Panorama => self.panorama(cx).into_any_element(),
            Module::Found => self.found_table(cx).flex_1().into_any_element(),
            Module::ScanControls => self.scan_controls(cx).flex_1().into_any_element(),
            Module::CloseUp => self.close_up(cx).into_any_element(),
            Module::Beacon => self.beacon_box(cx).into_any_element(),
            Module::Dish => self.dish_box(cx).into_any_element(),
            Module::Talk => self.talk(cx).into_any_element(),
            Module::Spots => self.spot_list(cx).into_any_element(),
            Module::DigitalText => self.digital_text_part(cx).into_any_element(),
            Module::DigitalMacros => self.digital_macros_part(cx).into_any_element(),
            Module::DigitalContact => self.digital_contact_part(cx).flex_1().into_any_element(),
            Module::DigitalMap => self.digital_map_part(cx).into_any_element(),
            Module::BandMap(map) => self.band_map_box(map, cx),
            Module::Satellite(number) => match SATELLITES.iter().position(|s| s.number == number) {
                Some(index) => self.satellite_window(index, cx).into_any_element(),
                None => dim("No orbit data yet").into_any_element(),
            },
            Module::Schedule => self.broadcast_part(cx).into_any_element(),
            Module::Guide => {
                let width = self.window.0;
                self.contact_guide_view(width, cx).into_any_element()
            }
        }
    }

    fn window_bar(&self, module: Module, full: bool, cx: &mut Context<Self>) -> Div {
        row()
            .flex_none()
            .h(px(BAR))
            .gap(px(5.0))
            .px(px(6.0))
            .bg(rgb(hue().header))
            .whitespace_nowrap()
            .overflow_hidden()
            .child(bold(self.window_title(module)).pl(px(4.0)))
            .child(
                div().flex_1().min_w_0().truncate().pl(px(8.0)).children(
                    self.notice
                        .as_ref()
                        .map(|n| SharedString::from(n.0.clone())),
                ),
            )
            .child(
                button(
                    "full",
                    if full {
                        "Leave full screen"
                    } else {
                        "Full screen"
                    },
                    false,
                )
                .h(px(23.0))
                .on_click(|_, window, _| window.toggle_fullscreen()),
            )
            .child(
                // The guide is only left beside the others, it is missing nowhere.
                button(
                    "back",
                    if module == Module::Guide {
                        "Close"
                    } else {
                        "Put back"
                    },
                    false,
                )
                .h(px(23.0))
                .on_click(Self::act(cx, move |s| s.put_back(module))),
            )
    }

    /// The small button on a part that gives it its own window. The window itself has "Put back" instead.
    pub fn out_button(&self, module: Module, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        (self.inside.is_none() && (desk() || !self.tablet.on)).then(|| {
            div()
                .id(SharedString::from(format!("out {}", module.key())))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .w(px(24.0))
                .h(px(20.0))
                .rounded(px(theme().radius))
                .cursor_pointer()
                .when(!desk(), |d| d.bg(rgb(hue().button)))
                .hover(|d| d.bg(rgb(hue().button_hover)))
                .child(icon("own", 14.0, hue().text))
                .named("Own window")
                .on_click(Self::act(cx, move |s| s.take_out(module)))
        })
    }

    /// What is left in a screen when its part is somewhere else.
    pub fn away(&self, modules: Vec<Module>, cx: &mut Context<Self>) -> Div {
        column()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .items_center()
            .justify_center()
            .gap(px(10.0))
            .bg(rgb(hue().panel))
            .child(dim("Shown in another window"))
            .child(
                button("put back", "Put back", false).on_click(Self::act(cx, move |s| {
                    modules.iter().for_each(|m| s.put_back(*m))
                })),
            )
    }

    fn parts(&self) -> &'static [Module] {
        match self.shows_qo100() {
            true => &Module::QO100,
            false => Module::of(self.screen),
        }
    }

    /// The parts that can have a window right now, those of the present screen first.
    pub fn modules(&self) -> Vec<Module> {
        let radios = self.radios.iter().map(|r| Module::Radio(r.device));
        let own = self.parts();
        let others = Module::BOXES.into_iter().filter(|m| !own.contains(m));
        let maps = (1..self.band_maps().len()).map(Module::BandMap);
        let own = own.iter().copied();
        let satellites = self.satellite_windows().into_iter();
        let satellites = satellites.map(|i| Module::Satellite(SATELLITES[i].number));
        radios
            .chain(own)
            .chain(others)
            .chain(maps)
            .chain(satellites)
            .collect()
    }

    /// The tab "Windows": a button for each part of the screen.
    pub fn put_all_back(&mut self) {
        let out: Vec<_> = self
            .modules()
            .into_iter()
            .filter(|m| self.is_out(*m))
            .collect();
        if out.is_empty() {
            self.say("Everything is in the main window already");
        }
        out.into_iter().for_each(|m| self.put_back(m));
    }

    pub fn windows_ribbon(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let own = self.parts();
        let buttons: Vec<_> = self
            .modules()
            .into_iter()
            .filter(|m| {
                let another = matches!(m, Module::BandMap(_)) && self.screen == Screen::Spots;
                own.contains(m) || matches!(m, Module::Radio(_)) || another
            })
            .map(|m| {
                let color = match m {
                    Module::Radio(device) => self.radio(device).map_or(hue().text, |r| r.color()),
                    _ => hue().text,
                };
                let out = self.is_out(m);
                let name = match out {
                    true => format!("Put back {}", self.window_title(m)),
                    false => format!("{} in its own window", self.window_title(m)),
                };
                self.large(
                    m.key(),
                    icon(m.icon(), 21.0, color).into_any_element(),
                    self.window_title(m),
                    out,
                )
                .on_click(self.does(
                    cx,
                    name,
                    "In its own window",
                    Kind::Do,
                    move |s| {
                        if out { s.put_back(m) } else { s.take_out(m) }
                    },
                ))
            })
            .collect();
        let line =
            |buttons: Vec<Stateful<Div>>| row().items_stretch().gap(px(2.0)).children(buttons);
        let buttons = self.group("In its own window", line(buttons), cx);
        let all = self.large(
            "all back",
            icon("grid", 21.0, hue().text).into_any_element(),
            "Put all back",
            false,
        );
        let all = all.on_click(self.does(cx, "Put all back", "", Kind::Do, Self::put_all_back));
        let all = self.group("All windows", line(vec![all]), cx);
        let full = self.large(
            "main full",
            icon("full", 21.0, hue().text).into_any_element(),
            "Full screen",
            false,
        );
        let full = full.on_click(self.does(cx, "Full screen", "", Kind::Do, |s| {
            s.search.full_screen = true
        }));
        vec![
            buttons,
            all,
            self.group("This window, F11", line(vec![full]), cx),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_found_again() {
        let radios = (0..DEVICES.len()).map(Module::Radio);
        let more = (1..maps::MOST).map(Module::BandMap);
        let more = radios.chain(more).chain([Module::Satellite(25544)]);
        for module in Module::BOXES.into_iter().chain(more) {
            assert_eq!(Module::from_key(&module.key()), Some(module));
        }
        assert_eq!(Module::from_key("radio 99"), None);
        assert_eq!(Module::from_key("radio"), None);
        assert_eq!(Module::from_key("band map"), Some(Module::BandMap(0)));
        assert_eq!(Module::from_key("band map 11"), None);
        let all = Screen::ALL.into_iter().flat_map(Module::of);
        let all = all.chain(&Module::QO100);
        assert_eq!(all.count(), Module::BOXES.len());
    }
}
