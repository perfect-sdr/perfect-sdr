// SPDX-License-Identifier: MPL-2.0

//! Perfect SDR, the app for computers, iPad, iPhone and Android. Android can only load a library, so everything is here.

mod add_radio;
mod address;
mod anonymous;
mod approve;
mod at_station;
mod atlas;
mod award_grid;
mod award_lists;
mod award_map;
mod award_marks;
mod award_overview;
mod award_reports;
mod awards;
mod away;
mod bands;
mod beacon_watch;
mod books;
mod borders;
mod broadcast;
mod calendar;
mod card;
mod cards;
mod caret;
mod catalog;
mod chart;
mod choice;
mod clock_check;
mod cluster;
mod commands;
mod config;
mod contact_guide;
mod controls;
mod correct;
mod country_data;
mod dialogs;
mod digital;
mod draw;
mod favorites;
mod files;
mod forecast;
mod forecast_layers;
mod forward;
mod ft8;
mod handheld;
mod help;
mod icons;
#[cfg(target_os = "ios")]
mod ios;
mod journal;
mod keep;
mod keys;
mod kml;
mod knobs;
mod layouts;
mod lock;
mod log_detail;
mod log_form;
mod log_import;
mod log_parts;
mod log_setup;
mod log_sound;
mod log_table;
mod log_tools;
mod log_window;
mod logbook;
mod lookup;
mod macros;
mod manage;
mod manage_kit;
mod mcp;
mod measure;
mod members;
mod menus;
mod modules;
mod morse;
mod new_station;
mod online_logs;
mod orbit;
mod orbit_data;
mod outgoing;
mod own;
mod own_awards;
mod pan;
mod panels;
mod passes;
mod phone;
mod picked;
mod playback;
mod print;
mod propagation;
mod propagation_data;
mod public_bands;
mod public_page;
mod public_view;
mod qo100;
mod radio_screen;
mod reader;
mod recap;
mod recorder;
mod records;
mod remote;
mod remote_page;
mod report;
mod rewind;
mod ribbon;
mod rotator_dial;
mod rotator_map;
mod rotor;
mod sample;
mod sat;
mod satellites;
mod scan;
mod schedule;
mod scope;
mod screen;
mod scroll;
mod search;
mod set_up;
mod shared;
mod sharing;
mod solar_layers;
mod sound;
pub mod sound_card;
mod sounds;
mod space_weather;
mod sstv;
mod sstv_send;
mod sstv_templates;
mod start;
mod station;
mod station_inside;
mod stations;
mod stay;
mod streets;
mod sun_charts;
mod sync;
mod tablet;
mod tailscale;
mod talk;
mod tapes;
mod tapes_view;
#[cfg(test)]
mod test;
mod theme;
mod themes;
mod together;
mod touch;
mod transceiver;
mod transmit;
mod tried;
mod turn_to;
mod units;
mod update;
mod waterfall;
mod weather;
mod welcome;
mod which_radio;
mod windows;
mod words;
mod world;
mod wspr_own;

use std::borrow::Cow;

use crate::words::prelude::*;
use gpui::{App, TitlebarOptions, WindowOptions, px, size};
use perfect_sdr_engine::usb;

/// With the commit, unless this is a release. Set by build.rs.
pub const VERSION: &str = env!("PERFECT_SDR_VERSION");

const HELP: &str = "Usage: perfect-sdr [options] [usb | host:port ...]

Receives with RTL-SDR, Airspy, HackRF, SDRplay and SoapySDR radios on this computer
and with radios on the network, up to four at once.
With addresses it connects to those: usb is the first one that is plugged in,
host:port an rtl_tcp server, sdr://host:port a SpyServer, kiwi://host:port a
KiwiSDR, hl2://host a Hermes Lite 2, tci://host:port a program with TCI,
pluto://host a Pluto and station://host:port a remote station whose password is
known.
Without one it connects to the radios that were connected when it was closed.

  --at-station[=FILE]
                 connect to the station that runs on this computer, with the password in its
                 settings
  --screen       the same without a desktop: the app fills the screen and can switch the
                 computer off
  --mute         start without sound
  --samples      show radios with made-up signals, to try the app without a radio
  --mcp[=PORT]   let programs on this computer control the app through MCP
  --version      show the version
  --help         show this text";

/// Every font the app brings along, for the screen and for pictures of cards.
pub const FONTS: [&[u8]; 20] = [
    include_bytes!("../assets/fonts/Roboto-Regular.ttf"),
    include_bytes!("../assets/fonts/Roboto-Medium.ttf"),
    include_bytes!("../assets/fonts/Roboto-Bold.ttf"),
    include_bytes!("../assets/fonts/Saira-Regular.ttf"),
    include_bytes!("../assets/fonts/Saira-Medium.ttf"),
    include_bytes!("../assets/fonts/Saira-Bold.ttf"),
    include_bytes!("../assets/fonts/SairaCondensed-Regular.ttf"),
    include_bytes!("../assets/fonts/SairaCondensed-Medium.ttf"),
    include_bytes!("../assets/fonts/SairaCondensed-Bold.ttf"),
    include_bytes!("../assets/fonts/WorkSans-Regular.ttf"),
    include_bytes!("../assets/fonts/WorkSans-Medium.ttf"),
    include_bytes!("../assets/fonts/WorkSans-Bold.ttf"),
    include_bytes!("../assets/fonts/BowlbyOne-Regular.ttf"),
    include_bytes!("../assets/fonts/Ultra-Regular.ttf"),
    include_bytes!("../assets/fonts/OldStandard-Regular.ttf"),
    include_bytes!("../assets/fonts/OldStandard-Bold.ttf"),
    include_bytes!("../assets/fonts/OldStandard-Italic.ttf"),
    include_bytes!("../assets/fonts/BebasNeue-Regular.ttf"),
    include_bytes!("../assets/fonts/SpecialElite-Regular.ttf"),
    include_bytes!("../assets/fonts/Limelight-Regular.ttf"),
];

/// Whether the app has one window that fills the screen, and is used with fingers.
pub const MOBILE: bool = cfg!(any(target_os = "ios", target_os = "android"));

#[cfg(not(target_os = "android"))]
fn application() -> gpui::Application {
    gpui_platform::application()
}

#[cfg(target_os = "android")]
static ANDROID: std::sync::OnceLock<perfect_sdr_android::AndroidApp> = std::sync::OnceLock::new();

#[cfg(target_os = "android")]
fn application() -> gpui::Application {
    let app = ANDROID.get().expect("android_main has set it");
    perfect_sdr_android::application(app.clone())
}

#[cfg(target_os = "android")]
pub(crate) fn android() -> Option<&'static perfect_sdr_android::AndroidApp> {
    ANDROID.get()
}

/// Android calls this instead of `main`.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: perfect_sdr_android::AndroidApp) {
    perfect_sdr_android::prepare(&app);
    // SAFETY: the pointers are those of the app that runs. The log is not there yet; without the voice the settings say
    // what is missing.
    let _ = unsafe { perfect_sdr_notify::speech::prepare(app.vm_as_ptr(), app.activity_as_ptr()) };
    if ANDROID.set(app).is_ok() {
        run();
    }
    // Android keeps the program for the next start, which has to begin anew.
    std::process::exit(0);
}

pub fn run() {
    let (mut mute, mut samples, mut mcp, mut addresses) = (false, false, None, Vec::new());
    let (mut at_station, mut whole_screen, mut settings) = (false, false, None);
    for argument in std::env::args().skip(1) {
        match argument.as_str() {
            "--mute" => mute = true,
            "--samples" => samples = true,
            "--at-station" => at_station = true,
            a if a.starts_with("--at-station=") => {
                at_station = true;
                settings = Some(a["--at-station=".len()..].into());
            }
            "--screen" => (at_station, whole_screen) = (true, true),
            "--mcp" => mcp = Some(mcp::PORT),
            a if a
                .strip_prefix("--mcp=")
                .is_some_and(|p| p.parse::<u16>().is_ok()) =>
            {
                mcp = a[6..].parse().ok()
            }
            "--help" | "-h" => return println!("{HELP}"),
            "--version" | "-V" => return println!("perfect-sdr {VERSION}"),
            a if a.starts_with('-') => {
                eprintln!("unknown option {a}\n\n{HELP}");
                std::process::exit(2);
            }
            // Remembered under its own address, so that every stick keeps its settings.
            "usb" => match usb::list().into_iter().next() {
                Some(stick) => addresses.push(stick.address),
                None => {
                    eprintln!("no radio is plugged in");
                    std::process::exit(1);
                }
            },
            a => addresses.push(a.to_string()),
        }
    }
    journal::start();
    let here = match at_station.then(|| at_station::Here::read(settings)) {
        Some(Ok(here)) => {
            addresses.push(here.address.clone());
            Some(here)
        }
        // The app is still there for everything else.
        Some(Err(e)) => {
            log::error!(target: "radio", "{e}");
            None
        }
        None => None,
    };
    let mut config = config::load();
    let asked = !addresses.is_empty();
    let connect = if !asked && !samples {
        let wanted = |i: &usize| config.radios[*i].connected;
        (0..config::RADIOS).filter(wanted).collect()
    } else {
        config.place(&addresses)
    };

    application()
        .with_assets(icons::Icons)
        .run(move |cx: &mut App| {
            if let Err(e) = cx.text_system().add_fonts(FONTS.map(Cow::Borrowed).into()) {
                log::error!(target: "app", "The fonts cannot be loaded: {e}");
            }
            #[cfg(target_os = "ios")]
            ios::prepare();
            themes::set_fonts(cx.text_system().all_font_names());
            let (bounds, display) = windows::main_window(&config, cx);
            let options = WindowOptions {
                window_bounds: Some(bounds),
                display_id: display,
                window_min_size: Some(size(px(1280.0), px(720.0))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Perfect SDR".into()),
                    ..Default::default()
                }),
                app_id: Some("perfect-sdr".into()),
                icon: windows::app_icon(),
                ..Default::default()
            };
            let opened = cx.open_window(options, move |window, cx| {
                cx.new(|cx| {
                    station::Station::new(
                        station::Start {
                            config,
                            connect,
                            asked,
                            mute,
                            samples,
                            mcp,
                            here,
                            whole_screen,
                        },
                        window,
                        cx,
                    )
                })
            });
            cx.spawn(async move |cx| match opened.await {
                // The windows of single parts go with the main one.
                Ok(main) => cx.update(|cx| {
                    menus::start(main, cx);
                    let main = main.window_id();
                    cx.on_window_closed(move |cx, id| {
                        if id == main {
                            cx.quit();
                        }
                    })
                    .detach();
                }),
                Err(e) => {
                    log::error!(target: "app", "Cannot open a window: {e}");
                    std::process::exit(1);
                }
            })
            .detach();
            cx.activate(true);
        });
}
