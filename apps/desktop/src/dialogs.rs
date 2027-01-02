// SPDX-License-Identifier: MPL-2.0

//! What lies above the main screen: the Radios and Settings windows, the menu of the spectrum and the explanations.

use gpui::{
    Context, Div, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    SharedString, Stateful, Window, div, px, relative, rgb, rgba,
};

use perfect_sdr_engine::usb;

use crate::card;
use crate::cards;
use crate::clock_check;
use crate::correct;
use crate::digital;
use crate::help;
use crate::journal;
use crate::mcp;
use crate::modules;
use crate::online_logs;
use crate::orbit;
use crate::own;
use crate::passes;
use crate::qo100;
use crate::records::FileWish;
use crate::rewind;
use crate::rotor;
use crate::schedule;
use crate::scope::Palette;
use crate::screen::mhz;
use crate::search;
use crate::solar_layers;
use crate::sound;
use crate::sound_card;
use crate::space_weather;
use crate::station::*;
use crate::sync;
use crate::theme::*;
use crate::themes;
use crate::transceiver;
use crate::transmit;
use crate::waterfall;
use crate::words::{self, prelude::*};
use perfect_sdr_propagation::reports::BANDS;

pub enum Item {
    /// The name of what follows, on a page with several kinds of settings.
    Heading,
    Text(&'static str),
    Check,
    Options,
    Info(&'static str),
    /// A sentence below its name, nothing to touch.
    Fact(&'static str),
    Slide(Slider),
    /// The speakers or microphones, see `sound.rs`.
    Devices,
    /// The serial ports, see `transceiver/setup.rs`. With an example.
    Ports(&'static str),
    /// The own callsigns, see `own.rs`.
    Callsigns,
    /// The remote stations, the ways to them, and the steps of the chosen way, see `remote_page.rs`.
    Stations,
    Ways,
    Steps,
    /// How far off each radio is, see `correct.rs`.
    Corrections,
    /// Lamps and buttons of the keyer, see `transceiver/keyer.rs`.
    Keyer,
    /// The editor for the colors of the waterfall, see `waterfall.rs`.
    Ramp,
    /// How loud something is at the moment.
    Level(fn(&Station) -> Div),
    /// Where callsigns are looked up, and a test of it, see `lookup/table.rs`.
    Callbooks,
    CallbookTest,
    /// The band layouts and the editor for them, see `bands.rs`.
    Bands,
    /// Something larger that a page has only once.
    Part(fn(&Station, &mut Context<Station>) -> Div),
    /// Something that is said by the app, and what can be done about it.
    State(fn(&Station) -> String, fn(&Station) -> Option<Deed>),
    /// A list with buttons that a part of the app draws itself.
    Own(fn(&Station, &mut Context<Station>) -> Div),
}

/// Label of a button and what it does.
pub type Deed = (&'static str, fn(&mut Station));

pub const PAGES: [&str; 31] = [
    "Station",
    words::CHOICE,
    modules::PAGE,
    "Radios",
    crate::remote::PAGE,
    "Transceiver",
    transceiver::keyer::PAGE,
    crate::bands::PAGE,
    rotor::PAGE,
    crate::lookup::PAGE,
    "Audio",
    "Display",
    waterfall::PAGE,
    clock_check::PAGE,
    "Satellites",
    crate::sat::sources::PAGE,
    "Propagation",
    "Recording",
    crate::cluster::ways::PAGE,
    "Transmit",
    digital::PAGE,
    "Sync",
    online_logs::PAGE,
    "Keyboard",
    crate::knobs::PAGE,
    crate::lock::PAGE,
    "Control",
    journal::PAGE,
    "Help",
    crate::tried::PAGE,
    "About",
];

/// What the app was built for.
fn system() -> String {
    let name = match std::env::consts::OS {
        "linux" => "Linux",
        "macos" => "macOS",
        "windows" => "Windows",
        other => other,
    };
    format!("{name}, {}", std::env::consts::ARCH)
}

/// `way` is the choice that decides what else there is to set, on the pages that have one.
pub fn items(page: &str, way: &str) -> Vec<(&'static str, Item)> {
    let mut all = all_items(page, way);
    let updates = ["Update", crate::update::BY_ITSELF];
    all.retain(|(name, _)| crate::update::asks() || !updates.contains(name));
    // A window of a phone always fills the screen.
    all.retain(|(name, _)| !crate::MOBILE || *name != crate::windows::START_FULL);
    all
}

fn all_items(page: &str, way: &str) -> Vec<(&'static str, Item)> {
    use Item::*;
    match page {
        "Station" => {
            let mut items = vec![
                ("Callsign", Text("YOURCALL")),
                ("Grid locator", Text("")),
                (crate::sat::maps::PLACE, Text("Such as 50.45, 9.10")),
                ("Height, m", Text("Such as 120 or 400 ft")),
                ("Position", State(Station::position_words, |_| None)),
                (cards::OWN[1].0, Text(cards::OWN[1].2)),
                (cards::OWN[2].0, Text(cards::OWN[2].2)),
                (cards::OWN[3].0, Text(cards::OWN[3].2)),
            ];
            match way {
                own::SEVERAL => {
                    items.splice(0..0, [(own::LIST, Callsigns), ("The one in use", Heading)]);
                }
                _ => items.push((own::LIST, Callsigns)),
            }
            items
        }
        "Radios" => vec![
            ("Reconnect by itself", Check),
            ("Start with the program", Check),
            ("Correction", Corrections),
            (correct::KNOWN, Text("145.800")),
            (
                correct::CALIBRATE,
                State(Station::calibrate_words, Station::calibrate_deed),
            ),
        ],
        crate::remote::PAGE => crate::remote_page::items(way),
        "Transceiver" => transceiver::setup::items(way),
        transceiver::keyer::PAGE => transceiver::keyer::items(way),
        crate::bands::PAGE => crate::bands::settings(),
        rotor::PAGE => rotor::settings(way),
        crate::lookup::PAGE => {
            let mut items = crate::lookup::settings();
            items.extend([
                ("Countries and awards", Heading),
                (
                    "Country file",
                    State(Station::country_file_words, |_| {
                        Some(("Load the newest", Station::renew_countries))
                    }),
                ),
                (crate::country_data::RENEW, Options),
                (
                    "Own awards",
                    State(Station::own_awards_words, |_| {
                        Some(("Read again", |s| {
                            let words = s.renew_awards();
                            s.say(words);
                        }))
                    }),
                ),
            ]);
            items
        }
        modules::PAGE => modules::settings(),
        crate::lock::PAGE => crate::lock::settings(),
        digital::PAGE => digital::settings(),
        waterfall::PAGE => waterfall::settings(),
        clock_check::PAGE => clock_check::settings(),
        "Audio" => vec![
            (sound::SPEAKER, Devices),
            (
                "Sound output",
                State(Station::output_words, |_| {
                    Some(("Test", Station::test_sound))
                }),
            ),
            ("Output level", Level(Station::output_meter)),
            (sound::MAIN, Slide(Slider::Main)),
            (sound::LOW_CUT, Options),
            (sound::HIGH_CUT, Options),
            (sound::MONO, Check),
            (sound::SWAPPED, Check),
            ("Delay", Options),
            ("Gaps in the sound", State(Station::gap_words, |_| None)),
            ("Sounds of the app", Heading),
            (crate::sounds::ALARM, Options),
            (crate::sounds::MESSAGE, Options),
            (crate::sounds::OVER, Options),
            (crate::sounds::ERROR, Options),
            (crate::sounds::VOLUME, Slide(Slider::Sounds)),
        ],
        words::CHOICE => vec![(words::LIST, Own(Station::language_list))],
        "Display" => {
            let mut all = vec![
                ("Look", Heading),
                ("Theme", Options),
                (crate::windows::START_FULL, Check),
                (crate::units::DISTANCES, Options),
                ("Spectrum", Heading),
                ("Signal display", Options),
                ("Smoothing", Options),
                ("Level range", Options),
                ("Peak hold", Check),
                ("Persistence", Check),
                ("Signal names", Check),
                ("Band plan", Check),
                ("Level scale", Check),
                (crate::favorites::ON_SCOPE, Check),
                (crate::favorites::SIZE, Options),
                ("Navigator", Check),
                ("Waterfall", Heading),
                ("Waterfall colors", Options),
                ("Speed", Options),
                ("3D view", Check),
                ("Received band", Heading),
                ("Bandwidth", Options),
                ("Resolution", Options),
                ("Window", Options),
                ("Radio Screen", Heading),
                (crate::radio_screen::AFTER, Options),
                (crate::radio_screen::FULL_AFTER, Options),
            ];
            // The clock is a part of how the app looks.
            all.push((clock_check::PAGE, Heading));
            all.extend(clock_check::settings());
            all
        }
        "Satellites" => [
            ("Passes", Heading),
            ("Satellites shown", Options),
            ("Hours ahead", Options),
            ("Lowest pass", Options),
            (passes::REMIND, Options),
            ("Radio follows", Heading),
            ("Doppler", Check),
            ("Follow receive", Check),
            ("Follow send", Check),
            ("Data", Heading),
            ("List of amateur satellites", Check),
            (orbit::CUBESATS, Check),
            ("List of weather satellites", Check),
            ("List of space stations", Check),
            (orbit::BODIES, Check),
            (qo100::LNB, Text(qo100::USUAL_LNB)),
        ]
        .into_iter()
        .chain(crate::sat::settings())
        .collect(),
        crate::sat::sources::PAGE => crate::sat::sources::items(),
        "Propagation" => vec![
            ("Propagation data", Options),
            (
                "Last loaded",
                State(Station::propagation_words, |_| {
                    Some(("Load now", Station::update_propagation))
                }),
            ),
            (space_weather::LINE, Check),
            ("Tell me when", Heading),
            (space_weather::OPENS, Check),
            (space_weather::BAND, Options),
            (space_weather::STORM, Check),
            (space_weather::BLACKOUT, Check),
            (space_weather::AURORA, Check),
            (crate::broadcast::ON_SCOPE, Check),
            ("Map", Heading),
            (crate::world::FACE, Options),
            (
                crate::chart::PICTURE,
                State(Station::map_picture_words, Station::map_picture_deed),
            ),
            (crate::chart::NIGHT, Check),
            (crate::chart::GREY, Check),
            (crate::chart::LIGHT, Options),
            (crate::chart::DARK, Options),
            (crate::chart::SUN, Check),
            (crate::chart::SQUARES, Check),
            ("Map band", Options),
            ("Heard paths", Check),
            ("Beacons", Check),
            ("Names", Check),
            (solar_layers::AURORA, Check),
            (solar_layers::ABSORPTION, Check),
            (crate::forecast_layers::MUF, Check),
            (crate::forecast_layers::ABOVE, Check),
            (crate::forecast_layers::COVERAGE, Check),
            ("Forecast", Heading),
            (crate::forecast::POWER, Options),
            (crate::forecast::MODE, Options),
            (crate::forecast::ANTENNA, Options),
            (crate::forecast::NOISE, Options),
            (crate::forecast::WAY, Options),
            ("Beacons and WSPR", Heading),
            (crate::beacon_watch::NOTICE, Check),
            (crate::wspr_own::ASK, Check),
        ],
        "Recording" => {
            vec![
                ("Folder", Text("")),
                (
                    "Find the folder",
                    State(
                        |_| String::new(),
                        |_| {
                            let choose: Deed = ("Choose", |s| {
                                s.choose_tape_folder(crate::tapes::Way::Record)
                            });
                            // There all recordings are where the app Files shows them.
                            (!cfg!(target_os = "ios")).then_some(choose)
                        },
                    ),
                ),
                (crate::recorder::FORMAT, Options),
                (crate::recorder::BITS, Options),
                (crate::recorder::WIDTH, Options),
                (crate::recorder::MINUTES, Options),
                (crate::recorder::SIZE, Options),
                (crate::recorder::ONLY_OPEN, Check),
                (crate::recorder::REMARK, Text("")),
                (rewind::LEAD, Options),
                (rewind::KEEP, Options),
                (passes::EVERY, Check),
                (passes::RECORD_AS, Options),
                (
                    "Schedule",
                    State(Station::schedule_words, |_| {
                        Some(("Open", Station::show_schedule))
                    }),
                ),
            ]
        }
        "Transmit" => vec![
            (sound::MICROPHONE, Devices),
            ("Microphone level", Slide(Slider::Microphone)),
            ("Lower sound while sending", Check),
            ("Longest transmission", Options),
            ("Morse speed", Slide(Slider::Morse)),
            (transmit::ON_AIR, Check),
            (transmit::POWER, Slide(Slider::Power)),
            (transmit::TRIM, Text("0")),
        ],
        "Sync" => {
            let mut items = vec![("Keep data in", Options)];
            match way {
                sync::FOLDER => {
                    items.push(("Sync folder", Text("/home/me/Dropbox")));
                    items.push((
                        "Find the folder",
                        State(
                            |_| String::new(),
                            |_| Some(("Choose", |s| s.file_wish = Some(FileWish::SyncFolder))),
                        ),
                    ));
                }
                sync::SERVER => items.extend([
                    ("Server address", Text("")),
                    ("Server user", Text("")),
                    (sync::PASSWORD, Text("")),
                ]),
                sync::GOOGLE => items.push((
                    "Google account",
                    State(
                        |s| {
                            let words = match (s.shared.is_signed_in(), s.shared.is_waiting()) {
                                (_, true) => "Waiting for your browser",
                                (true, _) => "Signed in",
                                _ => "Not signed in",
                            };
                            words.into()
                        },
                        |s| {
                            Some(if s.shared.is_signed_in() {
                                ("Sign out", |s| s.sign_out())
                            } else {
                                ("Sign in", |s| {
                                    if let Err(e) = s.sign_in() {
                                        s.say(e);
                                    }
                                })
                            })
                        },
                    ),
                )),
                sync::HERE => items.push((
                    "Backup",
                    State(
                        |s| match s.contacts.len() {
                            1 => "1 contact".into(),
                            n => format!("{n} contacts"),
                        },
                        |_| Some(("Back up the logbook", Station::save_backup)),
                    ),
                )),
                _ => {}
            }
            if way != sync::HERE {
                items.extend([
                    ("Sync logbook", Check),
                    ("Sync settings", Check),
                    (
                        "Sync state",
                        State(Station::sync_words, |_| {
                            Some(("Sync now", |s| {
                                if let Err(e) = s.sync_now() {
                                    s.say(e);
                                }
                            }))
                        }),
                    ),
                ]);
            }
            items
        }
        crate::keys::page::PAGE => crate::keys::page::items(),
        crate::knobs::PAGE => crate::knobs::page::items(),
        "Control" => vec![
            ("Control through MCP", Check),
            (
                "Address for MCP",
                State(Station::mcp_words, |s| {
                    s.serves().then_some(("Copy", Station::copy_address))
                }),
            ),
            (mcp::PASSWORD, Text("None")),
            (
                "New password",
                State(
                    |_| "Made up and copied".into(),
                    |_| Some(("Make one", Station::make_mcp_password)),
                ),
            ),
            (mcp::ALLOWED, Text("Such as 192.168.1.20")),
            (
                "Address for other computers",
                State(Station::far_words, |s| {
                    s.far_address()
                        .map(|_| ("Copy", Station::copy_far_address as fn(&mut Station)))
                }),
            ),
            (
                "Add to Claude Code",
                State(
                    |_| "In a terminal".into(),
                    |s| {
                        s.serves()
                            .then_some(("Copy the command", Station::copy_command))
                    },
                ),
            ),
        ],
        online_logs::PAGE => online_logs::items(way),
        crate::cluster::ways::PAGE => crate::cluster::ways::items(way),
        crate::tried::PAGE => crate::tried::items(),
        journal::PAGE => vec![
            (
                "Errors",
                State(Station::log_words, |_| {
                    Some(("Open the log", |s| s.open_log = true))
                }),
            ),
            (journal::SWITCH, Check),
            (
                "Reports",
                State(Station::report_words, |_| {
                    Some(("Show reports", Station::show_reports))
                }),
            ),
        ],
        "About" => vec![
            (
                "Version",
                State(
                    |_| crate::VERSION.into(),
                    |_| Some(("What is new", |s| s.open_site("/releases"))),
                ),
            ),
            (
                "Update",
                State(
                    |s| s.updates.words(),
                    |s| Some((s.updates.step()?, Station::update_step)),
                ),
            ),
            (crate::update::BY_ITSELF, Check),
            ("System", State(|_| system(), |_| None)),
            ("License", Info("Mozilla Public License 2.0")),
            (
                "Privacy policy",
                State(
                    |_| "Error reports only if you switch them on".into(),
                    |_| Some(("Open", |s| s.open_site("/blob/main/docs/privacy.md"))),
                ),
            ),
            (
                "Source code",
                State(
                    |_| "On GitHub".into(),
                    |_| Some(("Open", |s| s.open_site(""))),
                ),
            ),
            (
                "Report a problem",
                State(
                    |_| String::new(),
                    |_| Some(("Open", |s| s.open_site("/issues/new/choose"))),
                ),
            ),
        ],
        _ => vec![
            ("Show info buttons", Check),
            ("Search for a function", Info(search::KEYS)),
            (
                "First steps",
                State(
                    |_| String::new(),
                    |_| Some(("Open", |s| s.open_site("#readme"))),
                ),
            ),
            (
                "Keys",
                State(
                    |_| String::new(),
                    |_| Some(("Show", |s| s.open_settings("Keyboard"))),
                ),
            ),
            (
                "Report a problem",
                State(
                    |_| String::new(),
                    |_| Some(("Open", |s| s.open_site("/issues/new/choose"))),
                ),
            ),
        ],
    }
}

/// Width of a control in the settings, all there is on a phone.
fn wide(width: f32) -> gpui::DefiniteLength {
    match phone() {
        true => relative(1.0),
        false => px(width).into(),
    }
}

impl Station {
    /// Where the grid locator is, so that a wrong letter is noticed.
    pub fn position_words(&self) -> String {
        let typed = self.text(crate::sat::maps::PLACE).trim();
        if !typed.is_empty() && perfect_sdr_orbit::Location::read(typed).is_none() {
            return "This is no latitude and longitude, such as 50.45, 9.10".into();
        }
        match self.location() {
            Some(place) => {
                let part = |value: f64, names: [&str; 2]| {
                    format!("{:.2}° {}", value.abs(), names[usize::from(value < 0.0)])
                };
                format!(
                    "{}, {}",
                    part(place.latitude, ["north", "south"]),
                    part(place.longitude, ["east", "west"])
                )
            }
            None if self.text("Grid locator").trim().is_empty() => {
                "Type a grid locator, such as JO40".into()
            }
            None => "This is not a grid locator".into(),
        }
    }

    /// Opens a page of the project in the browser.
    pub fn open_site(&mut self, page: &str) {
        self.shared.open = Some(format!("https://github.com/perfect-sdr/perfect-sdr{page}"));
    }

    /// Covers the screen; a click beside the window on top closes it.
    pub fn cover(
        id: &'static str,
        name: impl Into<SharedString>,
        cx: &mut Context<Self>,
        dismiss: fn(&mut Self),
    ) -> Stateful<Div> {
        let press =
            move |this: &mut Self, _: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>| {
                dismiss(this);
                cx.notify();
            };
        div()
            .id(id)
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| this.moved(event, cx)))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, _| this.released()),
            )
            .on_mouse_down(MouseButton::Left, cx.listener(press))
            .on_mouse_down(MouseButton::Right, cx.listener(press))
            .child(Self::stays(cx))
            .in_front(name)
    }

    pub fn dialog_window(&self, dialog: Dialog, cx: &mut Context<Self>) -> Stateful<Div> {
        let (title, height, content) = match dialog {
            Dialog::Radios if phone() => {
                let adds = self.adding.is_some() || self.radios.is_empty();
                let title = if adds { "Add a radio" } else { "Radios" };
                (title, Some(px(0.0)), self.radio_page(cx))
            }
            Dialog::Settings if phone() => ("Settings", Some(px(0.0)), self.setting_page(cx)),
            Dialog::Radios => ("Radios", None, self.radio_list(cx).flex_none()),
            Dialog::Settings => (
                "Settings",
                Some(px(600.0)),
                self.settings(cx).flex_1().min_h_0(),
            ),
            Dialog::Recordings => (
                "Recordings",
                Some(px(520.0)),
                self.recording_list(cx).flex_1().min_h_0(),
            ),
            Dialog::Schedule => ("Schedule", None, self.schedule_list(cx).flex_none()),
            Dialog::Layouts => ("Layouts", None, self.layout_list(cx).flex_none()),
            Dialog::Question => ("Please confirm", None, self.question_box(cx).flex_none()),
            Dialog::Reports => (
                "Error reports",
                Some(px(600.0)),
                self.report_list(cx).flex_none(),
            ),
            Dialog::Log => (
                match self.log.tab {
                    0 => "Statistics",
                    crate::log_tools::IMPORT if self.log.alone => "Files",
                    tab if self.log.alone => {
                        crate::log_tools::TABS.get(tab).unwrap_or(&"Logbook tools")
                    }
                    _ => "Logbook tools",
                },
                Some(px(if self.log.tab == 0 {
                    (self.window.1 - 60.).clamp(360., 880.)
                } else {
                    620.0
                })),
                self.log_window(cx).flex_none(),
            ),
            Dialog::Macros => (
                crate::macros::PAGE,
                Some(px(660.0)),
                self.macro_window(cx).flex_none(),
            ),
            Dialog::ReportsOff => (
                "Error reports are off",
                None,
                self.reports_off(cx).flex_none(),
            ),
        };
        // Short messages stay a small window. Everything else fills a phone.
        let fills = phone() && !matches!(dialog, Dialog::Question | Dialog::ReportsOff);
        let title = match fills && dialog == Dialog::Settings {
            true => self.setting_title(),
            false => title,
        };
        let leave = match fills && dialog == Dialog::Settings {
            true => Self::leave_setting,
            false => Self::close_dialog,
        };
        // The others scroll by themselves or are short.
        let scrolls = fills && height.is_none()
            || matches!(dialog, Dialog::Reports | Dialog::Log | Dialog::Macros);
        let content = match scrolls {
            true => column().flex_1().min_h_0().child(
                self.scrolls(
                    title,
                    div()
                        .id("dialog content")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(content),
                    cx,
                ),
            ),
            false => content,
        };
        let window = column()
            .id("dialog")
            .occlude()
            // The window below does not notice the mouse here, but sliders and bars have to follow it.
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| this.moved(event, cx)))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, _| this.released()),
            )
            .map(|d| match (fills, phone()) {
                (true, _) => d.size_full(),
                (_, true) => d.w(relative(0.92)),
                // As high as its rows, unless the content changes while it is open.
                _ => d
                    .w(px(if dialog == Dialog::Log && self.log.tab == 0 {
                        (self.window.0 - 40.).min(1020.)
                    } else {
                        700.
                    }))
                    .max_h_full()
                    .when_some(height, |d, h| d.h(h)),
            })
            .bg(rgb(if fills { hue().background } else { hue().panel }))
            .when(!fills, |d| {
                d.border_1().border_color(rgb(hue().edge)).shadow_lg()
            })
            .child(match fills {
                // As above every page of a phone.
                true => row()
                    .flex_none()
                    .relative()
                    .h(px(50.0))
                    .child(Self::stays(cx))
                    .child(
                        row()
                            .id("close dialog")
                            .flex_1()
                            .h_full()
                            .pl(px(12.0))
                            .gap(px(5.0))
                            .cursor_pointer()
                            .child(icon("before", 17.0, hue().text))
                            .child("Back")
                            .on_click(Self::act(cx, leave)),
                    )
                    .child(self.title(title, title, cx).flex_none().text_size(px(17.0)))
                    .child(div().flex_1()),
                false => row()
                    .flex_none()
                    .justify_between()
                    .h(px(either(48.0, 32.0)))
                    .pl(px(14.0))
                    .pr(px(4.0))
                    .bg(rgb(hue().header))
                    .child(self.title(title, title, cx))
                    .child(close("close dialog").on_click(Self::act(cx, Self::close_dialog))),
            })
            .child(content)
            // The status bar is dark behind the cover, and what was just pressed is here.
            .children(self.notice.as_ref().map(|n| {
                div()
                    .flex_none()
                    .px(px(14.0))
                    .py(px(7.0))
                    .bg(rgb(hue().header))
                    .child(n.0.clone())
            }))
            // A click inside must not reach the cover.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation());
        Self::cover("dialog cover", title, cx, |s| {
            s.close_dialog();
            s.editing = None;
        })
        .flex()
        .items_center()
        .justify_center()
        .map(|d| match fills {
            // Also behind the clock and the mark at the bottom.
            true => d.bg(rgb(hue().background)),
            false => d.bg(rgba(0x0000008c)),
        })
        .child(window)
    }

    fn question_box(&self, cx: &mut Context<Self>) -> Div {
        let (text, yes) = self.question_text();
        let no = match self.question {
            Some(crate::records::Ask::LetIn(..)) => "Do not allow",
            _ => "Cancel",
        };
        let answer = cx.listener(|this, _: &gpui::ClickEvent, _, cx| {
            this.answer_yes(cx);
            cx.notify();
        });
        column()
            .px(px(14.0))
            .py(px(14.0))
            .gap(px(16.0))
            .child(text)
            .child(
                row()
                    .justify_end()
                    .gap(px(6.0))
                    .child(button("no", no, false).on_click(Self::act(cx, Self::answer_no)))
                    .child(button("yes", yes, MAIN).on_click(answer)),
            )
    }

    fn radio_list(&self, cx: &mut Context<Self>) -> Div {
        let line = |color: Option<u32>, cells: [Div; 5]| {
            let [name, connection, range, can, action] = cells;
            row()
                .w_full()
                .whitespace_nowrap()
                .child(
                    row()
                        .w(px(26.0))
                        .flex_none()
                        .children(color.map(|c| square(c, 10.0))),
                )
                .child(name.w(px(134.0)))
                .child(connection.w(px(176.0)))
                .child(range.w(px(124.0)))
                .child(can.flex_1())
                .child(action.w(px(96.0)))
        };
        // On a phone the columns stand in two lines.
        let line = |color: Option<u32>, cells: [Div; 5]| {
            if !phone() {
                return line(color, cells);
            }
            let [name, connection, range, _, action] = cells;
            row()
                .w_full()
                .gap(px(12.0))
                .child(row().flex_none().children(color.map(|c| square(c, 12.0))))
                .child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .gap(px(3.0))
                        .child(name)
                        .child(connection)
                        .child(range.text_color(rgb(hue().text_dim))),
                )
                .child(action.flex_none().w(px(112.0)))
        };
        let text = |t: &'static str| div().child(t);
        let head = line(
            None,
            [
                text("Radio"),
                text("Connection"),
                text("Range"),
                text("Can"),
                div(),
            ],
        );
        let button = |id: (&'static str, usize), on: bool| {
            button(id, if on { "Disconnect" } else { "Connect" }, on).w_full()
        };
        let bordered = |line: Div| {
            let line = match phone() {
                true => line.py(px(10.0)),
                false => line.h(px(38.0)),
            };
            line.border_t_1().border_color(rgb(hue().line))
        };

        let is_usb = |i: usize| usb::is_address(self.address(i));
        let used =
            |stick: &usb::Stick| (0..ADDRESSES.len()).any(|i| self.address(i) == stick.address);
        let new_sticks = self.sticks.iter().filter(|s| !used(s)).enumerate();
        let mut rows: Vec<Div> = new_sticks
            .map(|(i, stick)| {
                let address = stick.address.clone();
                let action = button(("stick", i), false)
                    .on_click(Self::act(cx, move |s| s.connect_address(&address)));
                bordered(line(
                    Some(hue().mark),
                    [
                        div()
                            .truncate()
                            .child(stick.name.clone())
                            .font_weight(MEDIUM),
                        text("USB"),
                        text(usb::describe(&stick.address).1),
                        text(DEVICES[0].can),
                        div().child(action),
                    ],
                ))
            })
            .collect();

        let mut order: Vec<usize> = (0..DEVICES.len())
            .filter(|i| self.samples || DEVICES[*i].sample.is_none())
            // Recordings have a window of their own.
            .filter(|i| *i != PLAYED)
            // Of the network radios without an address, only the first is offered.
            .filter(|i| {
                let empty = |d: usize| self.radio(d).is_none() && self.address(d).is_empty();
                *i >= ADDRESSES.len() || !empty(*i) || (0..*i).all(|d| !empty(d))
            })
            .collect();
        order.sort_by_key(|i| !is_usb(*i));
        if self.offers_sound_card() {
            let action = button(("sound card", 0), false)
                .named(sound_card::USE)
                .on_click(Self::act(cx, Self::press_sound_card));
            rows.push(bordered(line(
                Some(hue().mark),
                [
                    div()
                        .truncate()
                        .child(sound_card::LABEL)
                        .font_weight(MEDIUM),
                    text("Sound card"),
                    text(sound_card::REACH),
                    text(DEVICES[0].can),
                    div().child(action),
                ],
            )));
        }
        rows.extend(order.into_iter().map(|i| {
            let sound = sound_card::name_of(self.address(i));
            let (device, radio) = (&DEVICES[i], self.radio(i));
            let stick = self.sticks.iter().find(|s| s.address == self.address(i));
            let name = match (is_usb(i), radio) {
                (true, Some(radio)) => radio.name(),
                (true, None) => {
                    stick.map_or(usb::describe(self.address(i)).0.into(), |s| s.name.clone())
                }
                _ => sound.map_or(device.name, |s| s.0).into(),
            };
            let connection = match (device.sample, radio) {
                _ if let Some((_, kind)) = sound => text(kind),
                (Some(_), _) => text("Sample signals"),
                _ if is_usb(i) && stick.is_some() => text("USB"),
                _ if is_usb(i) => text("USB, not plugged in"),
                (None, Some(_)) => div().truncate().child(self.address(i).to_string()),
                (None, None) => div().pr(px(12.0)).child(self.field(
                    ADDRESSES[i],
                    either("e.g. 192.168.1.20", "host:port"),
                    cx,
                )),
            };
            let on = radio.is_some();
            let action = button(("connect", i), on).on_click(Self::act(cx, move |s| {
                if on { s.disconnect(i) } else { s.connect(i) }
            }));
            let usual = match is_usb(i) {
                true => usb::describe(self.address(i)).1,
                false if sound.is_some() => sound_card::REACH,
                false => device.range,
            };
            let range = radio
                .and_then(Radio::range)
                .map_or(usual.to_string(), |(lowest, highest)| {
                    format!("{} to {} MHz", lowest / 1e6, highest / 1e6)
                });
            let problem = radio.and_then(Radio::problem).filter(|_| phone());
            bordered(line(
                Some(radio.map_or(hue().mark, |r| r.color())),
                [
                    div().truncate().child(name).font_weight(MEDIUM),
                    connection,
                    div().child(problem.map_or(range, String::from)),
                    text(device.can),
                    div().child(action),
                ],
            ))
        }));
        column()
            .px(px(14.0))
            .py(px(12.0))
            .gap(px(12.0))
            .child(
                column()
                    .when(!phone(), |d| {
                        d.child(head.h(px(26.0)).text_color(rgb(hue().text_dim)))
                    })
                    .children(rows),
            )
            .children(phone().then(|| {
dim(crate::phone::KINDS)
            }))
            .child(dim(
                "Connect up to four radios. Each one gets its own spectrum, and any receiver can listen on any of them. \
                 Radios that are connected when the app is closed are there again at the next start.",
            ))
    }

    /// The choice that decides what else there is to set on this page, see [`items`].
    pub fn way(&self, page: &str) -> &'static str {
        if page == "Station" {
            return if self.has_several_callsigns() {
                own::SEVERAL
            } else {
                ""
            };
        }
        if page == transceiver::keyer::PAGE {
            return self.keyer_page();
        }
        self.option(match page {
            "Transceiver" => transceiver::WAY,
            rotor::PAGE => rotor::TYPE,
            crate::remote::PAGE => crate::remote_page::WAY,
            online_logs::PAGE => online_logs::WHICH,
            crate::lookup::PAGE => crate::lookup::OPEN,
            crate::cluster::ways::PAGE => crate::cluster::mail::PROVIDER,
            _ => sync::PLACE,
        })
    }

    /// What is said below the open page of the settings.
    pub fn setting_note(&self) -> &'static str {
        let way = self.way(self.page);
        match (self.page, way) {
            (modules::PAGE, _) => {
                "What is switched off leaves the menu and loses nothing. The search still finds it, and here it comes back."
            }
            ("Help", _) => {
                "With info buttons, a small i beside every control explains what it does."
            }
            ("Display" | words::CHOICE | "Keyboard" | waterfall::PAGE | clock_check::PAGE, _) => "",
            (crate::knobs::PAGE, _) => crate::knobs::NOTE,
            (crate::lock::PAGE, _) => {
                "The lock keeps others from using the window. It does not protect the files on this device."
            }
            ("About", _) => self.updates.by_hand(),
            ("Control", _) => {
                "Lets Claude and other assistants use everything in the app. Only you can switch the microphone on. Without \
                 a password any program on this computer can connect. Other computers need the password, and their address \
                 has to be above. What they send is not encrypted, so allow them only in a network you trust."
            }
            (journal::PAGE, _) => {
                "The log and the reports stay on this device. With Send error reports on, the reports go to the developer: the \
                 error, the version of the app and the system, without callsign, place, names, files and addresses."
            }
            (crate::tried::PAGE, _) => crate::tried::NOTE,
            (online_logs::PAGE, way) => online_logs::note(way),
            (crate::cluster::ways::PAGE, _) => crate::cluster::ways::NOTE,
            ("Sync", sync::HERE) => "Everything stays on this device.",
            ("Sync", sync::ICLOUD) => {
                "Keeps the files in the folder Perfect SDR in your iCloud Drive."
            }
            ("Sync", sync::FOLDER) => {
                "For any program that copies a folder to your devices: Dropbox, Syncthing, OneDrive, Nextcloud, or Google Drive \
                 and iCloud Drive where they have one."
            }
            ("Sync", sync::SERVER) => {
                "Any server with WebDAV, such as Nextcloud or a NAS. Works offline and catches up later."
            }
            ("Sync", _) => {
                "The app can only see its own files in your Drive. Works offline and catches up later."
            }
            (crate::lookup::PAGE, _) => crate::lookup::NOTE,
            (transceiver::keyer::PAGE, _) => transceiver::keyer::NOTE,
            ("Transceiver", way) => transceiver::setup::note(way),
            (rotor::PAGE, way) => rotor::note(way),
            (crate::remote::PAGE, _) => crate::remote::ABOUT,
            (digital::PAGE, _) => digital::NOTE,
            ("Station", _) => {
                "The place is used for satellites and distances. The callsign and the place are written into new contacts, and \
                 stay on this device until you switch on sync or share a logbook."
            }
            ("Propagation", _) => {
                "By itself loads a few KB of numbers from NOAA every half hour, and the rest from there and from wspr.live while \
                 something shows it or an alarm needs it. Your location is not sent. Only \"Who heard my WSPR\" tells wspr.live \
                 your callsign, and it is off until you switch it on."
            }
            (crate::sat::sources::PAGE, _) => {
                "Of each satellite the newest elements count, wherever they come from. CelesTrak and AMSAT give their data to \
                 everybody and ask not to load it more often than it changes, which the app sees to. Nothing about you is sent."
            }
            ("Satellites", _) => {
                "Reminds you of the satellite you follow and of all passes that will be recorded, also on the desktop."
            }
            ("Recording", _) => {
                "The past is kept in memory, up to 5 MB per second and radio, so a minute takes about 290 MB. \
                 A recorded spectrum takes about 10 MB per second."
            }
            ("Audio", _) => {
                "For the sound of all radios together. Volume, filter, noise reduction and the ear of a single receiver are in its \
                 controls where you listen. Recordings are not changed by any of this."
            }
            ("Radios", _) => {
                "To find the correction, tune to a steady signal whose frequency you know, such as a beacon or a broadcast \
                 station, type its frequency and press Calibrate. Sticks drift until they are warm, so wait a few minutes first."
            }
            _ => {
                "What you send becomes a recording to listen to. With a radio that can transmit, such as a Pluto, it goes on the air \
                 after you switch that on, which has to be done anew after every start. Send only where your license allows it."
            }
        }
    }

    fn settings(&self, cx: &mut Context<Self>) -> Div {
        let pages = PAGES.map(|page| {
            row()
                .id(page)
                .h(px(either(48.0, 30.0)))
                .when(phone(), |d| d.border_b_1().border_color(rgb(hue().line)))
                .px(px(11.0))
                .rounded(px(theme().radius))
                .cursor_pointer()
                .when(page == self.page, |d| d.bg(rgb(hue().button_lit)))
                .when(page != self.page, |d| d.hover(|d| d.bg(rgb(hue().button))))
                .child(page)
                .flex_none()
                .on_click(Self::act(cx, move |s| s.page = page))
        });
        let way = self.way(self.page);
        let rows: Vec<_> = items(self.page, way)
            .into_iter()
            .map(|(name, item)| {
                // Too wide to stand beside its name on a phone.
                let below = phone() && !matches!(item, Item::Heading | Item::Check);
                let control = match item {
                    Item::Heading => {
                        return row()
                            .id(SharedString::from(format!("heading {name}")))
                            .flex_none()
                            .h(px(34.0))
                            .pt(px(10.0))
                            .font_weight(MEDIUM)
                            .child(name);
                    }
                    Item::Text(empty) => div().w(wide(230.0)).child(self.field(name, empty, cx)),
                    Item::Check => div().child(
                        checkbox(name, self.is_on(name))
                            .on_click(Self::act(cx, move |s| s.toggle(name))),
                    ),
                    Item::State(words, deed) => row()
                        .map(|d| match phone() {
                            true => d.w_full().justify_between(),
                            false => d.justify_end().max_w(px(330.0)),
                        })
                        .gap(px(10.0))
                        .child(
                            div()
                                .min_w_0()
                                .text_color(rgb(hue().text_soft))
                                .child(words(self)),
                        )
                        .children(deed(self).map(|(label, run)| {
                            button(SharedString::from(format!("{name} {label}")), label, false)
                                .named(format!("{name}, {label}"))
                                .flex_none()
                                .on_click(Self::act(cx, run))
                        })),
                    Item::Slide(slider) => row()
                        .w(wide(300.0))
                        .gap(px(10.0))
                        .child(self.slider(slider, cx))
                        .child(
                            row()
                                .w(px(40.0))
                                .flex_none()
                                .justify_end()
                                .text_color(rgb(hue().text_soft))
                                .child(self.slider_words(slider)),
                        ),
                    Item::Own(draw) => draw(self, cx),
                    Item::Devices => self.device_list(name, cx),
                    Item::Ports(empty) => self.port_list(name, empty, cx),
                    Item::Callsigns => self.callsign_list(cx),
                    Item::Stations => self.station_list(cx),
                    Item::Ways => self.way_list(cx),
                    Item::Steps => self.way_steps(),
                    Item::Corrections => self.corrections(cx),
                    Item::Keyer => self.keyer_panel(cx),
                    Item::Ramp => self.ramp_editor(cx).w(wide(425.0)),
                    Item::Level(meter) => meter(self),
                    Item::Callbooks => self.callbook_list(cx),
                    Item::CallbookTest => self.callbook_test(cx),
                    Item::Info(text) | Item::Fact(text) => {
                        div().text_color(rgb(hue().text_soft)).child(text)
                    }
                    Item::Bands => self.band_layouts(cx).max_w(px(425.0)),
                    Item::Part(part) => part(self, cx).w(wide(425.0)),
                    Item::Options => {
                        let key = if name == "Waterfall colors" {
                            "Colors"
                        } else {
                            name
                        };
                        let chosen = self.option(key);
                        let buttons: Vec<_> = Self::entries(key)
                            .into_iter()
                            .map(|option| {
                                button(option, option, chosen == option)
                                    .on_click(Self::act(cx, move |s| s.set_option(key, option)))
                            })
                            .collect();
                        row()
                            .flex_wrap()
                            .when(!phone(), |d| d.justify_end().max_w(px(425.0)))
                            .gap(px(5.0))
                            .children(buttons)
                    }
                };
                row()
                    .id(SharedString::from(format!("row {name}")))
                    .flex_none()
                    .min_h(px(either(48.0, 40.0)))
                    .py(px(3.0))
                    .gap(px(12.0))
                    .border_b_1()
                    .border_color(rgb(hue().line))
                    .when(below, |d| {
                        d.flex_col().items_start().py(px(9.0)).gap(px(7.0))
                    })
                    .child(self.label(name, name, cx).when(!below, |d| d.flex_1()))
                    .child(control)
            })
            .collect();
        let note = self.setting_note();
        row()
            .items_stretch()
            .children((!phone()).then(|| {
                let pages = column()
                    .id("settings pages")
                    .flex_none()
                    .w(px(132.0))
                    .p(px(8.0))
                    .gap(px(2.0))
                    .overflow_y_scroll()
                    .border_r_1()
                    .border_color(rgb(hue().line))
                    .children(pages);
                self.scrolls("settings pages", pages, cx)
            }))
            .child(
                self.scrolls(
                    self.page,
                    column()
                        .id("settings page")
                        .flex_1()
                        .min_w_0()
                        .overflow_y_scroll()
                        .px(px(16.0))
                        .py(px(8.0))
                        .children(rows)
                        .when(!note.is_empty(), |d| d.child(dim(note).pt(px(10.0)))),
                    cx,
                ),
            )
    }

    /// Keeps something of this size inside the window.
    pub fn inside(
        position: Point<Pixels>,
        width: f32,
        height: f32,
        window: &Window,
    ) -> (Pixels, Pixels) {
        let area = window.viewport_size();
        let fit =
            |at: Pixels, length: f32, whole: Pixels| at.min(whole - px(length + 8.0)).max(px(8.0));
        (
            fit(position.x, width, area.width),
            fit(position.y, height, area.height),
        )
    }

    pub fn context_menu(
        &self,
        menu: Menu,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let Menu {
            device,
            frequency,
            position,
            time,
        } = menu;
        let entries = if time.is_some() { 6.0 } else { 5.0 } + either(1.0, 0.0);
        let height = 38.0 + entries * tap(24.0);
        let (x, y) = Self::inside(position, 200.0, height, window);
        let entry = |name: &'static str| flat(name, name).w_full();
        let content = column()
            .occlude()
            .absolute()
            .left(x)
            .top(y)
            .w(px(200.0))
            .p(px(3.0))
            .bg(rgb(hue().popup))
            .border_1()
            .border_color(rgb(hue().edge))
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                row()
                    .justify_between()
                    .px(px(7.0))
                    .py(px(4.0))
                    .text_color(rgb(hue().text_soft))
                    .child(format!("{} MHz", mhz(frequency + self.lift())))
                    .children(self.info("Spectrum menu", cx)),
            )
            .child(
                entry("Tune here")
                    .on_click(Self::act(cx, move |s| s.tune_radio(device, frequency))),
            )
            .children(time.map(|time| {
                entry("Listen from here").on_click(Self::act(cx, move |s| {
                    s.listen_from(device, frequency, time)
                }))
            }))
            .child(
                entry("New receiver here")
                    .on_click(Self::act(cx, move |s| s.add_receiver(device, frequency))),
            )
            .child(entry("Save to memories").on_click(Self::act(cx, move |s| {
                s.tune_radio(device, frequency);
                s.show_with_receiver(Screen::Receive);
                s.show_memories();
                s.save_memory(false);
            })))
            .child(
                entry("What is this signal?").on_click(Self::act(cx, move |s| {
                    s.menu = None;
                    s.identify_at(device, position);
                })),
            )
            .child(entry("Log contact").on_click(Self::act(cx, move |s| {
                s.tune_radio(device, frequency);
                s.show_with_receiver(Screen::Logbook);
                s.edit("Call");
            })))
            .children((phone() && self.screen == Screen::Receive).then(|| {
                entry("Spectrum and waterfall").on_click(Self::act(cx, |s| {
                    s.menu = None;
                    s.open_view();
                }))
            }));
        Self::cover("menu cover", "Spectrum menu", cx, |s| s.menu = None).child(content)
    }

    /// The entries of a list, and which one is chosen.
    /// What can be chosen for an option, everywhere in the app.
    pub fn entries(name: &str) -> Vec<&'static str> {
        let choices: &[&str] = match name {
            "Theme" => return themes::names(),
            words::CHOICE => &words::CHOICES,
            crate::units::DISTANCES => &crate::units::UNITS,
            crate::sun_charts::SPAN => &crate::sun_charts::SPANS,
            crate::space_weather::BAND => return BANDS.iter().map(|b| b.name).collect(),
            crate::world::FACE => &crate::world::FACES,
            cards::DESIGN => {
                let name = |d: std::sync::Arc<card::Design>| themes::keep(&d.name);
                return card::Shelf::Cards.designs().into_iter().map(name).collect();
            }
            crate::sstv_templates::TEMPLATE => {
                let designs = card::Shelf::Pictures.designs();
                return designs.iter().map(|d| themes::keep(&d.name)).collect();
            }
            crate::sstv_send::MORSE => crate::sstv_send::MORSES,
            "Delay" => &["Low", "Normal", "Safe"],
            sound::LOW_CUT => &["Off", "100 Hz", "200 Hz", "300 Hz"],
            sound::HIGH_CUT => &["Off", "3 kHz", "5 kHz", "8 kHz"],
            "Orbit data" => &["Daily", "Weekly", "By hand"],
            "Propagation data" => &["By itself", "By hand"],
            crate::propagation::VIEW => &crate::propagation::VIEWS,
            crate::radio_screen::AFTER | crate::radio_screen::FULL_AFTER => {
                &crate::radio_screen::MINUTES
            }
            crate::chart::LIGHT => &crate::chart::LIGHTS,
            crate::chart::DARK => &crate::chart::DARKS,
            crate::forecast::WAY => &crate::forecast::WAYS,
            crate::forecast::POWER => &crate::forecast::POWERS,
            crate::forecast::MODE => &crate::forecast::MODES,
            crate::forecast::ANTENNA => &crate::forecast::ANTENNAS,
            crate::forecast::NOISE => &crate::forecast::NOISES,
            "Map band" => return BANDS.iter().map(|b| b.name).collect(),
            "Lowest pass" => &["0°", "10°", "20°", "40°"],
            _ if let Some(all) =
                crate::recorder::entries(name).or_else(|| crate::tapes::entries(name)) =>
            {
                return all;
            }
            rewind::KEEP => rewind::KEEP_CHOICES,
            rewind::LEAD => rewind::LEAD_CHOICES,
            transmit::LONGEST => &["1 min", "3 min", "10 min"],
            transmit::WAY => &[transmit::SAME, transmit::REPEATER, transmit::OTHER],
            transceiver::send::DATA_KEY => &transceiver::send::DATA_KEYS,
            _ if let Some(all) = crate::outgoing::options::entries(name) => return all,
            sync::PLACE => sync::PLACES,
            online_logs::WHICH => return online_logs::labels(),
            online_logs::lists::LIST => online_logs::lists::ALL,
            crate::lookup::WAY => crate::lookup::WAYS,
            crate::lookup::OPEN | crate::lookup::HOW => {
                return crate::lookup::entries(name).unwrap_or_default();
            }
            crate::awards::SHOWN => crate::awards::SHOWN_CHOICES,
            crate::awards::BAND => return crate::awards::bands(),
            crate::awards::VIEW => crate::awards::VIEWS,
            crate::award_lists::PART => crate::award_lists::PARTS,
            crate::award_overview::LISTED => crate::award_overview::LISTED_CHOICES,
            crate::award_lists::EACH => crate::award_lists::EACH_CHOICES,
            crate::awards::MODE => return crate::awards::modes(),
            transceiver::WAY => return transceiver::setup::ways(),
            transceiver::setup::MODEL => return transceiver::setup::models(),
            transceiver::beside::UPLINK => transceiver::beside::UPLINKS,
            transceiver::setup::SPEED => transceiver::setup::SPEEDS,
            transceiver::setup::KEYING => transceiver::setup::KEYINGS,
            crate::remote::DATA => crate::remote::AMOUNTS,
            crate::remote_page::WAY => crate::remote_page::WAYS,
            transceiver::FOLLOW => transceiver::FOLLOWS,
            sound_card::CHANNEL => sound_card::CHANNELS,
            sound_card::DIAL_MODE => sound_card::DIAL_MODES,
            sound_card::SIDEBAND => sound_card::SIDEBANDS,
            transceiver::PAGE => transceiver::PAGES,
            transceiver::face::CLOCK => transceiver::face::CLOCKS,
            transceiver::face::DATE => transceiver::face::DATES,
            transceiver::serve::TARGET => transceiver::serve::TARGETS,
            transceiver::serve::MODEL => transceiver::serve::MODELS,
            transceiver::serve::SPEED | transceiver::serve::SHARED_SPEED => {
                transceiver::serve::SPEEDS
            }
            transceiver::serve::FORMAT => transceiver::serve::FORMATS,
            transceiver::serve::PROTOCOL => transceiver::serve::PROTOCOLS,
            digital::MODE => return digital::modes(),
            digital::water::SPAN => &digital::water::SPANS,
            digital::text::SIZE => &digital::text::SIZES,
            digital::text::COLORS => &digital::text::COLOR_CHOICES,
            crate::sstv_send::MODE => {
                return perfect_sdr_engine::PictureMode::ALL
                    .map(|m| m.label())
                    .to_vec();
            }
            crate::bands::SOUND => crate::bands::SOUNDS,
            crate::favorites::ORDER => crate::favorites::ORDERS,
            crate::favorites::SIZE => crate::favorites::SIZES,
            _ if let Some(all) = transceiver::tools::entries(name) => return all,
            "AGC" => &["Off", "Fast", "Medium", "Slow"],
            "Hours ahead" => crate::sat::tables::AHEAD,
            "Band" => &["All", "HF", "2 m", "70 cm", "Other"],
            crate::ft8::PROTOCOL => crate::ft8::PROTOCOLS,
            crate::ft8::send::wspr::POWER => crate::ft8::send::wspr::POWERS,
            crate::weather::VIEW => crate::weather::VIEWS,
            crate::ft8::SHOWN => crate::ft8::SHOWN_CHOICES,
            crate::digital::map::SHOWS => crate::digital::map::SHOWS_CHOICES,
            crate::ft8::send::CALL => crate::ft8::send::CALLS,
            crate::ft8::send::TURN => crate::ft8::send::TURNS,
            crate::ft8::send::CONTEST => crate::ft8::send::CONTESTS,
            "Contact mode" => &["All", "FM", "SSB", "CW"],
            own::LOGGED_AS => return own::logged(),
            "Card state" => &["All", "Make card", "Sent", "Received"],
            "Bandwidth" => &["Automatic", "0.96 MHz", "1.92 MHz", "2.4 MHz"],
            "Signal display" => &[
                FROM_THEME, "Line", "Glow", "3D", "Bars", "Filled", "Colored",
            ],
            "Smoothing" => &["Off", "Low", "Medium", "High"],
            "Level range" => &["60 dB", "90 dB", "120 dB"],
            "Colors" => return Palette::names(),
            "Resolution" => &["Low", "Medium", "High"],
            "Window" => &["Hann", "Blackman-Harris", "Flat top"],
            passes::REMIND => &["Off", "2 min", "5 min", "10 min", "30 min"],
            passes::RECORD_AS | schedule::RECORD => passes::RECORD_CHOICES,
            schedule::REPEAT => schedule::REPEATS,
            crate::away::KEPT => crate::away::KEPT_CHOICES,
            schedule::MODE => return Mode::ALL.map(|m| m.label()).to_vec(),
            _ if let Some(all) = rotor::entries(name) => return all,
            _ if let Some(all) = crate::keys::wheel::entries(name) => return all,
            _ if let Some(all) = crate::cluster::entries(name) => return all,
            _ if let Some(all) = crate::digital::pictures::entries(name) => return all,
            _ if let Some(all) = crate::sounds::entries(name) => return all,
            _ if let Some(all) = transceiver::keyer::entries(name) => return all,
            _ if let Some(all) = waterfall::entries(name) => return all,
            _ if let Some(all) = clock_check::entries(name) => return all,
            _ if let Some(all) = crate::sat::entries(name) => return all,
            _ if let Some(all) = crate::country_data::entries(name) => return all,
            _ if let Some(all) = crate::ft8::needed::entries(name) => return all,
            _ if let Some(all) = crate::handheld::entries(name) => return all,
            _ if let Some(all) = crate::broadcast::entries(name) => return all,
            _ if let Some(all) = transceiver::garage::entries(name) => return all,
            _ if let Some(all) = crate::calendar::entries(name) => return all,
            crate::lock::IDLE => crate::lock::TIMES,
            _ => {
                return crate::log_tools::entries(name)
                    .or_else(|| crate::log_table::entries(name))
                    .or_else(|| {
                        (name == crate::log_import::TWICE).then(crate::log_import::twice_entries)
                    })
                    .unwrap_or_else(|| crate::scan::entries(name));
            }
        };
        choices.to_vec()
    }

    pub fn list(&self, popup: Popup, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let name = popup.name;
        let entry = |id: usize, label: SharedString, on: bool| {
            flat(("entry", id), label).w_full().when(on, |d| {
                d.pressed(true)
                    .bg(rgb(hue().selected))
                    .text_color(rgb(hue().selected_text))
            })
        };
        let own = self.digital_menu(name, cx);
        let rows: Vec<_> = if let Some(own) = own {
            own.into_iter().map(|e| e.w_full()).collect()
        } else if name == "History" {
            let tune = |(i, past): (usize, &(f64, Mode, f64))| {
                let past = *past;
                entry(i, format!("{} MHz", mhz(past.0)).into(), false)
                    .on_click(Self::act(cx, move |s| s.go_back_to(past)))
            };
            self.history.iter().enumerate().map(tune).collect()
        } else if name == transceiver::face::LIST {
            let choose = |(i, (label, on, run)): (usize, (SharedString, bool, _))| {
                let run: transceiver::panel::Run = run;
                entry(i, label, on).on_click(Self::act(cx, move |s| run(s)))
            };
            self.rig_list()
                .into_iter()
                .enumerate()
                .map(choose)
                .collect()
        } else if name == own::LIST {
            let all = self.own_callsigns();
            let choose = |(i, own): (usize, &own::Own)| {
                let id = own.id.clone();
                let label = format!("{}  {}", own.call(), own.place());
                entry(i, label.into(), self.is_in_use(own))
                    .on_click(Self::act(cx, move |s| s.use_callsign(&id)))
            };
            let mut rows: Vec<_> = all.iter().enumerate().map(choose).collect();
            let more = entry(rows.len(), "Add or change callsigns".into(), false);
            rows.push(more.on_click(Self::act(cx, |s| s.open_settings("Station"))));
            rows
        } else if let Some(all) = self.macro_list(name) {
            let choose =
                |(i, (label, on, run)): (usize, (SharedString, bool, crate::macros::Deed))| {
                    entry(i, label, on).on_click(Self::act(cx, move |s| run(s)))
                };
            all.into_iter().enumerate().map(choose).collect()
        } else if name == crate::cluster::nodes::LIST {
            let choose = |(i, (label, address)): (usize, (String, String))| {
                entry(i, label.into(), self.is_chosen_node(&address))
                    .on_click(Self::act(cx, move |s| s.use_node(&address)))
            };
            let all = self.node_choices().into_iter().enumerate();
            let mut rows: Vec<_> = all.map(choose).collect();
            let more = entry(rows.len(), "Add or change nodes".into(), false);
            rows.push(more.on_click(Self::act(cx, Self::open_cluster)));
            rows
        } else {
            let chosen = self.option(name);
            let choose = |(i, label): (usize, &'static str)| {
                entry(i, label.into(), label == chosen)
                    .on_click(Self::act(cx, move |s| s.set_option(name, label)))
            };
            let choices = Self::entries(name);
            let mut rows: Vec<_> = choices.into_iter().enumerate().map(choose).collect();
            if name == "Theme" {
                let folder = entry(rows.len(), "Open theme folder".into(), false);
                rows.push(folder.on_click(Self::act(cx, |s| s.open_themes = true)));
            }
            rows
        };
        let rows = if rows.is_empty() {
            vec![entry(0, "Nothing yet".into(), false).on_click(Self::act(cx, |_| {}))]
        } else {
            rows
        };
        // A long list scrolls.
        let room = f32::from(window.viewport_size().height) - 120.0;
        let height = (rows.len() as f32 * tap(24.0) + 8.0).min(room);
        let scrolls = touch() || height == room;
        let (x, y) = Self::inside(popup.position, 150.0, height, window);
        let content = column()
            .id("list")
            .when(scrolls, |d| d.h(px(height)).overflow_y_scroll())
            .when(tablet(), |d| d.rounded(px(tight(14.0))))
            .occlude()
            .absolute()
            .left(x)
            .top(y)
            .min_w(px(150.0))
            .p(px(3.0))
            .bg(rgb(hue().popup))
            .border_1()
            .border_color(rgb(hue().edge))
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .children(rows);
        Self::cover("list cover", popup.name, cx, |s| s.popup = None).child(content)
    }

    pub fn explanation(
        &self,
        (key, position): (&'static str, Point<Pixels>),
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let below = position.y < window.viewport_size().height - px(210.0);
        let (x, _) = Self::inside(
            position - gpui::point(px(28.0), px(0.0)),
            300.0,
            0.0,
            window,
        );
        let card = column()
            .absolute()
            .left(x)
            .w(px(300.0))
            .px(px(13.0))
            .pt(px(11.0))
            .pb(px(13.0))
            .gap(px(4.0))
            .bg(rgb(hue().popup))
            .border_1()
            .border_color(rgb(hue().edge))
            .shadow_lg()
            .child(bold(help::title(key)))
            .child(help::text(key));
        let card = if below {
            card.top(position.y + px(12.0))
        } else {
            card.bottom(window.viewport_size().height - position.y + px(12.0))
        };
        Self::cover("explanation cover", help::title(key), cx, |s| s.hint = None).child(card)
    }
}
