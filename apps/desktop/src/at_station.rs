// SPDX-License-Identifier: MPL-2.0

//! The app on the computer that is itself the station: a Raspberry Pi or a mini PC that was plugged into a screen.
//!
//! The app is a guest there like any other, so the station goes on recording. It finds the password in the settings of
//! the station, which belong to the same user. Where there is no desktop, the app also switches the computer off.

use std::path::PathBuf;

use perfect_sdr_station::config::{Config, usual_path};
use perfect_sdr_station::power;

use crate::records::Ask;
use crate::station::Station;

pub const SHUT_DOWN: &str = "Shut down";

/// How the app reaches the station of this computer.
pub struct Here {
    pub address: String,
    password: String,
}

impl Here {
    #[cfg(test)]
    pub fn known(address: &str, password: &str) -> Self {
        Self {
            address: address.into(),
            password: password.into(),
        }
    }

    /// The station makes its settings when it starts, so the app does not make any.
    pub fn read(settings: Option<PathBuf>) -> Result<Self, String> {
        let path = settings.or_else(usual_path);
        let path = path.filter(|p| p.exists()).ok_or(
            "This computer is no station yet. Start perfect-sdr-station --install on it first",
        )?;
        let config = Config::load(&path)?;
        // It may listen only on one address of this computer.
        let host = match config.listen.is_unspecified() {
            true => "127.0.0.1".into(),
            false => match config.listen {
                std::net::IpAddr::V4(ip) => ip.to_string(),
                std::net::IpAddr::V6(ip) => format!("[{ip}]"),
            },
        };
        Ok(Self {
            address: format!("station://{host}:{}", config.port),
            password: config.password,
        })
    }
}

impl Station {
    /// Has to come before the station is connected.
    pub fn know_station_here(&mut self, here: Here) {
        self.distant.here = Some(here.address.clone());
        self.distant.passwords.insert(here.address, here.password);
    }

    /// Says it when this computer gets too little power. Runs with every refresh.
    pub fn watch_power(&mut self) {
        if self.distant.here.is_some() && self.ticks.is_multiple_of(40) && power::look() {
            self.say(power::WEAK);
        }
    }

    pub fn ask_shut_down(&mut self) {
        self.ask(Ask::ShutDown);
    }

    /// Switches the computer off, once everything is saved. The station ends its recordings properly.
    pub fn shut_down(&mut self) -> Result<String, String> {
        if !self.whole_screen {
            return Err("Only the app that fills the screen of a station shuts it down".into());
        }
        self.save();
        // The tests stay on.
        if !cfg!(test) {
            let done = std::process::Command::new("systemctl")
                .arg("poweroff")
                .output()
                .map_err(|e| format!("The computer cannot be shut down: {e}"))?;
            if !done.status.success() {
                let said = String::from_utf8_lossy(&done.stderr);
                return Err(format!("The computer cannot be shut down: {}", said.trim()));
            }
        }
        Ok("The computer shuts down".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_station_of_this_computer() {
        let path = std::env::temp_dir().join(format!("psdr-here-{}.toml", std::process::id()));
        assert!(Here::read(Some(path.clone())).is_err());
        assert!(!path.exists());
        std::fs::write(&path, "password = \"long enough\"\nport = 7400\n").unwrap();
        let here = Here::read(Some(path.clone())).unwrap();
        assert_eq!(here.address, "station://127.0.0.1:7400");
        assert_eq!(here.password, "long enough");
        std::fs::remove_file(&path).unwrap();
    }
}
