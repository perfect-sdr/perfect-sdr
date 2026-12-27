// SPDX-License-Identifier: MPL-2.0

//! The program that runs beside the radio.

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

use perfect_sdr_engine::{microphones, speakers, usb};
use perfect_sdr_station::Station;
use perfect_sdr_station::config::{self, Config};
use perfect_sdr_station::import;
use perfect_sdr_station::install::{self, Wishes};
use perfect_sdr_station::journal;
use perfect_sdr_station::update;
use perfect_sdr_tailnet::State;

const HELP: &str = "Usage: perfect-sdr-station [options]

Runs beside a radio, so that Perfect SDR can use it from somewhere else. The first start makes
a file with the settings and a password, and says where it is.

  --config FILE   use this file with the settings
  --tailscale     reach the station from everywhere with your own Tailscale account: shows a page to
                  sign in, once
  --transmitting on|off
                  let those who use the station that runs transmit with its radio, or stop them. It is
                  off again after each start
  --import [PATH] show what can be taken over from WebSDR or OpenWebRX on this computer: PATH is its folder or its
                  settings. With --save it is written into the settings of the station
  --install       start with the computer from now on. On Linux run it with sudo; the app then also opens
                  by itself when a screen is plugged in, unless you add --no-screen
  --uninstall     do not start with the computer any more
  --password      show the password
  --sounds        show the sound cards that can hear a transceiver, and those that lead to one
  --sticks        show the receivers on USB
  --transceivers  show the transceivers that are known, and the serial ports
  --version       show the version
  --help          show this text";

/// Also for the app of the owner.
macro_rules! say {
    ($($words:tt)*) => { journal::say(format!($($words)*)) };
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    // An update moves the file later.
    update::program();
    let mut path: Option<PathBuf> = None;
    let mut tailscale = false;
    let mut transmitting = None;
    let (mut import, mut saves) = (None, false);
    let (mut installs, mut screen, mut shows_password) = (false, true, false);
    let mut arguments = std::env::args_os().skip(1).peekable();
    while let Some(argument) = arguments.next() {
        match argument.to_str() {
            Some("--config") => {
                path = Some(arguments.next().ok_or("--config needs a file")?.into());
            }
            Some("--tailscale") => tailscale = true,
            Some("--import") => {
                let is_path = |a: &std::ffi::OsString| !a.as_encoded_bytes().starts_with(b"--");
                import = Some(arguments.next_if(is_path).map(PathBuf::from));
            }
            Some("--save") => saves = true,
            Some("--install") => installs = true,
            Some("--no-screen") => screen = false,
            Some("--password") => shows_password = true,
            Some("--uninstall") => {
                println!("{}", install::uninstall()?);
                return Ok(());
            }
            // For the service that updates it.
            Some("--update-now") => {
                println!("{} is installed", update::as_administrator()?);
                return Ok(());
            }
            // For the service that shows the app.
            Some("--has-screen") => {
                return match install::has_free_screen() {
                    true => Ok(()),
                    false => Err("There is no screen, or it belongs to a desktop".into()),
                };
            }
            Some("--transmitting") => {
                transmitting = match arguments.next().as_ref().and_then(|a| a.to_str()) {
                    Some("on") => Some(true),
                    Some("off") => Some(false),
                    _ => return Err("--transmitting needs on or off".into()),
                };
            }
            Some("--sounds") => {
                for device in microphones() {
                    println!("{}\n    sound = {:?}", device.name, device.id);
                }
                for device in speakers() {
                    println!("{}\n    send_sound = {:?}", device.name, device.id);
                }
                return Ok(());
            }
            Some("--sticks") => {
                for stick in usb::list() {
                    println!("{}\n    radio = {:?}", stick.name, stick.address);
                }
                return Ok(());
            }
            Some("--transceivers") => {
                let path = path.clone().or_else(config::usual_path);
                for radio in config::models(path.as_deref().and_then(|p| p.parent())) {
                    println!("{}\n    model = {:?}", radio.title(), radio.id);
                }
                for (port, what) in perfect_sdr_rig::serial_ports() {
                    println!("{what}\n    port = {port:?}");
                }
                return Ok(());
            }
            Some("--version" | "-V") => {
                println!("perfect-sdr-station {}", perfect_sdr_station::VERSION);
                return Ok(());
            }
            Some("--help" | "-h") => {
                println!("{HELP}");
                return Ok(());
            }
            _ => {
                return Err(format!(
                    "unknown option {}\n\n{HELP}",
                    argument.to_string_lossy()
                ));
            }
        }
    }
    if installs {
        let wishes = Wishes {
            screen,
            tailscale,
            config: path,
        };
        println!("{}", install::install(&wishes)?);
        return Ok(());
    }
    journal::start();
    let path = path
        .or_else(config::usual_path)
        .ok_or("There is no home folder. Name a file with --config")?;
    if let Some(from) = import {
        let found = import::move_in(&path, from.as_deref(), saves)?;
        println!("{}", import::told(&found, saves));
        return Ok(());
    }
    if let Some(allowed) = transmitting {
        config::permit(&path, allowed)?;
        println!(
            "{}",
            match allowed {
                true =>
                    "Those who use the station that runs now may transmit, until it ends or --transmitting off. You answer for it.",
                false => "Nobody transmits with the station now.",
            }
        );
        return Ok(());
    }
    let is_new = !path.exists();
    if tailscale {
        config::switch_tailscale_on(&path)?;
    }
    let mut config = Config::load(&path)?;
    config.restarts = true;
    if shows_password {
        println!(
            "Password: {}\nSettings: {}",
            config.password,
            path.display()
        );
        return Ok(());
    }
    // Each start begins without the permission.
    config::permit(&path, false)?;
    let station = Station::start(&config)?;
    println!("Settings: {}", path.display());
    if is_new {
        println!("Password: {}", config.password);
    }
    println!(
        "\"{}\" waits for Perfect SDR at port {}",
        config.name,
        station.address().port()
    );
    if let Some(page) = station.page() {
        println!(
            "Everybody can listen at http://localhost:{}/ and, from other devices, at the address of this computer",
            page.port()
        );
    }
    // Ctrl+C or the system ends it. Recordings get a proper end first.
    let ends = Arc::<AtomicBool>::default();
    let told_to_end = ends.clone();
    ctrlc::set_handler(move || told_to_end.store(true, Relaxed)).map_err(|e| e.to_string())?;
    let mut told = None;
    let permission = config::permission(&path);
    while !ends.load(Relaxed) && !station.wants_restart() {
        let allowed = permission.exists();
        if allowed != station.allows_sending() {
            station.allow_sending(allowed);
            say!("Transmitting: {}", if allowed { "allowed" } else { "off" });
        }
        std::thread::sleep(Duration::from_millis(500));
        let Some(tailnet) = station.tailnet() else {
            continue;
        };
        let state = tailnet.state();
        if told.as_ref() != Some(&state) {
            match &state {
                State::Starting(None) => say!("Tailscale: connecting"),
                State::Starting(Some(why)) | State::Failed(why) => say!("Tailscale: {why}"),
                State::SignIn(page) => {
                    say!("Tailscale: open this page on any device and sign in:\n\n    {page}\n");
                }
                State::Ready(own) => {
                    say!(
                        "Tailscale: ready. The app finds this station, or takes the address {own}"
                    );
                }
            }
            told = Some(state);
        }
    }
    let restarts = station.wants_restart() && !ends.load(Relaxed);
    drop(station);
    match restarts {
        true => start_again(),
        false => Ok(()),
    }
}

/// Takes its own place with a new start, so that whoever has started it does not notice.
fn start_again() -> Result<(), String> {
    let mut again = std::process::Command::new(update::program());
    again.args(std::env::args_os().skip(1));
    #[cfg(unix)]
    return Err(std::os::unix::process::CommandExt::exec(&mut again).to_string());
    #[cfg(not(unix))]
    again.spawn().map(|_| ()).map_err(|e| e.to_string())
}
