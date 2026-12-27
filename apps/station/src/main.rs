// SPDX-License-Identifier: MPL-2.0

//! The program that runs beside the radio.

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use perfect_sdr_engine::{microphones, usb};
use perfect_sdr_station::Station;
use perfect_sdr_station::config::{self, Config};
use perfect_sdr_tailnet::State;

const HELP: &str = "Usage: perfect-sdr-station [options]

Runs beside a radio, so that Perfect SDR can use it from somewhere else. The first start makes
a file with the settings and a password, and says where it is.

  --config FILE   use this file with the settings
  --tailscale     reach the station from everywhere with your own Tailscale account: shows a page to
                  sign in, once
  --sounds        show the sound cards that can hear a transceiver
  --sticks        show the receivers on USB
  --version       show the version
  --help          show this text";

/// Writes what the station has to say, one line each.
struct Lines;

impl log::Log for Lines {
    fn enabled(&self, line: &log::Metadata) -> bool {
        line.level() <= log::Level::Info
    }

    fn log(&self, line: &log::Record) {
        if self.enabled(line.metadata()) {
            println!("{}", line.args());
        }
    }

    fn flush(&self) {}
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
    let mut path: Option<PathBuf> = None;
    let mut tailscale = false;
    let mut arguments = std::env::args_os().skip(1);
    while let Some(argument) = arguments.next() {
        match argument.to_str() {
            Some("--config") => {
                path = Some(arguments.next().ok_or("--config needs a file")?.into());
            }
            Some("--tailscale") => tailscale = true,
            Some("--sounds") => {
                for device in microphones() {
                    println!("{}\n    sound = {:?}", device.name, device.id);
                }
                return Ok(());
            }
            Some("--sticks") => {
                for stick in usb::list() {
                    println!("{}\n    radio = {:?}", stick.name, stick.address);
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
    let _ = log::set_logger(&Lines);
    log::set_max_level(log::LevelFilter::Info);
    let path = path
        .or_else(config::usual_path)
        .ok_or("There is no home folder. Name a file with --config")?;
    let is_new = !path.exists();
    if tailscale {
        config::switch_tailscale_on(&path)?;
    }
    let config = Config::load(&path)?;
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
    // Ctrl+C or the system ends it. The radio and the app notice that their connections are closed.
    let mut told = None;
    loop {
        let Some(tailnet) = station.tailnet() else {
            std::thread::park();
            continue;
        };
        let state = tailnet.state();
        if told.as_ref() != Some(&state) {
            match &state {
                State::Starting(None) => println!("Tailscale: connecting"),
                State::Starting(Some(why)) | State::Failed(why) => println!("Tailscale: {why}"),
                State::SignIn(page) => {
                    println!(
                        "Tailscale: open this page on any device and sign in:\n\n    {page}\n"
                    );
                }
                State::Ready(own) => {
                    println!(
                        "Tailscale: ready. The app finds this station, or takes the address {own}"
                    );
                }
            }
            told = Some(state);
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}
