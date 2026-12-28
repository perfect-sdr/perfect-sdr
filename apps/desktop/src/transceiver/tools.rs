// SPDX-License-Identifier: MPL-2.0

//! What one does with a radio now and then: tuning up, looking over a band, messages, D-STAR, what stands beside the
//! radio, and the files that describe radios.
//!
//! Each tool has a file of its own in `tools/`. The page is `tablet/rig/tools.rs`. All of them keep their state in
//! [`Tools`], which outlives the connection to the radio, so that something that was changed for a moment is put back even
//! if the radio was gone in between.

pub mod devices;
pub mod dstar;
pub mod files;
pub mod help;
pub mod if_output;
pub mod roam;
pub mod scan;
pub mod sweep;
pub mod tune;
pub mod voice;
pub mod web;

pub use help::HELP;
use serde_json::{Value, json};

use super::*;

#[derive(Default)]
pub struct Tools {
    pub tune: tune::Tune,
    pub roam: roam::Roam,
    pub sweep: sweep::Picture,
    pub scan: scan::Scan,
    pub voice: voice::Messages,
    pub dstar: dstar::Dstar,
    pub devices: devices::Devices,
    pub if_output: if_output::IfOutput,
    pub files: files::Editor,
    pub web: web::Web,
}

pub const OPTIONS: [(&str, &str); 15] = [
    (tune::POWER, "10 %"),
    (tune::TIME, "10 s"),
    (tune::MODE, tune::MODES[0]),
    (sweep::RANGE, sweep::OWN),
    (sweep::STEP, "5 kHz"),
    (sweep::DWELL, sweep::DWELLS[0]),
    (sweep::PASSES, sweep::ONCE),
    (scan::WHERE, scan::PLACES[0]),
    (scan::THRESHOLD, "S7"),
    (scan::GO_ON, scan::GO_ONS[0]),
    (voice::REPEAT, voice::REPEATS[0]),
    (voice::ENDS, voice::BY_HAND),
    (devices::SLOTS[0].model, devices::NONE),
    (devices::SLOTS[1].model, devices::NONE),
    (devices::SLOTS[2].model, devices::NONE),
];

/// The fields and what they have at first.
pub const TEXTS: [(&str, &str); 21] = [
    (tune::BEFORE, ""),
    (sweep::FROM, "14.0"),
    (sweep::TO, "14.35"),
    (scan::SKIPPED, ""),
    (voice::NAMES, ""),
    (voice::NAME, ""),
    (dstar::FIELDS[0], ""),
    (dstar::FIELDS[1], "CQCQCQ"),
    (dstar::FIELDS[2], ""),
    (dstar::FIELDS[3], ""),
    (dstar::FIELDS[4], ""),
    (dstar::REPEATERS, ""),
    (dstar::REPEATER, ""),
    (devices::SLOTS[0].address, ""),
    (devices::SLOTS[1].address, ""),
    (devices::SLOTS[2].address, ""),
    (devices::ANTENNAS, ""),
    (if_output::MIDDLE, "73.095"),
    (if_output::OFFSETS, ""),
    (files::NAME, ""),
    (files::LINE, ""),
];
/// Kept, but nobody types it.
pub const NOTED: (&str, &str) = (web::TAKEN, "");
/// Fields for something that is only typed once.
pub const TYPED: [&str; 4] = [voice::NAME, dstar::REPEATER, files::NAME, files::LINE];

/// All of them are off at first.
pub const SWITCHES: [&str; 8] = [
    tune::WITH_DEVICE,
    dstar::LISTEN,
    devices::SWITCH,
    devices::TELLS,
    devices::CHOOSES,
    if_output::SWITCH,
    if_output::TURNED,
    web::BY_ITSELF,
];

/// What can be chosen for an option of the tools.
pub fn entries(name: &str) -> Option<Vec<&'static str>> {
    if let Some(slot) = devices::SLOTS.iter().find(|s| s.model == name) {
        return Some(devices::models(slot));
    }
    Some(match name {
        tune::POWER => tune::POWERS.to_vec(),
        tune::TIME => tune::TIMES.to_vec(),
        tune::MODE => tune::MODES.to_vec(),
        sweep::RANGE => sweep::ranges(),
        sweep::STEP => sweep::STEPS.to_vec(),
        sweep::DWELL => sweep::DWELLS.to_vec(),
        sweep::PASSES => sweep::PASS.to_vec(),
        scan::WHERE => scan::PLACES.to_vec(),
        scan::THRESHOLD => scan::THRESHOLDS.to_vec(),
        scan::GO_ON => scan::GO_ONS.to_vec(),
        voice::REPEAT => voice::REPEATS.to_vec(),
        voice::ENDS => voice::ENDINGS.to_vec(),
        _ => return None,
    })
}

/// What a program asks the tool `transceiver_tools` for.
#[derive(Default)]
pub struct Wish {
    pub action: Option<String>,
    pub number: Option<usize>,
    pub name: Option<String>,
    pub text: Option<String>,
    pub choice: Option<String>,
    pub hz: Option<f64>,
}

/// The actions of that tool, with what they need.
pub const ACTIONS: &str = "state (default), tune (sends a carrier), sweep, search (looks for signals), search_on (leaves \
    this one), leave_out and take_back (frequency_hz), mark (frequency_hz, or the strongest without it), go_to (frequency_hz), voice_take (number, text: \
    path of a WAV file), voice_play (number), voice_name (number, name), voice_delete (number), dstar_read, dstar_write \
    (sets the radio as the fields D-STAR own callsign, D-STAR to and so on say), repeater_save, repeater_use and \
    repeater_delete (name), log_heard (name: callsign), device (number 1 to 3, name of the action, choice), file_open (name), \
    file_text (text: the whole file), file_save, file_delete, file_try (name of an item), files_from_web, stop (ends \
    everything that these tools do)";

impl Station {
    /// Runs all the time, after [`Self::follow_transceiver`].
    pub fn follow_tools(&mut self) {
        self.follow_tuning_up();
        self.follow_roaming();
        self.follow_voice_message();
        self.follow_dstar();
        self.follow_devices();
        self.follow_if_output();
        self.follow_files();
        self.follow_web();
    }

    /// Ends everything that sends or moves the radio.
    pub fn stop_tools(&mut self) {
        self.stop_tuning_up();
        self.stop_roaming(true);
        self.stop_voice();
    }

    /// What Ctrl+K finds: a name, the key of its explanation, and what it does.
    #[allow(clippy::type_complexity)]
    pub fn tool_functions(&self) -> Vec<(String, &'static str, Box<dyn Fn(&mut Self)>)> {
        let mut all: Vec<(String, &'static str, Box<dyn Fn(&mut Self)>)> = Vec::new();
        let mut add = |name: &str, help, run: fn(&mut Self)| {
            all.push((name.to_string(), help, Box::new(run)));
        };
        add("Tune with a carrier", help::TUNE, Self::toggle_tuning_up);
        add("Sweep with the S meter", help::SWEEP, Self::toggle_sweep);
        add("Mark the strongest signal", help::SWEEP, |s| {
            let done = s.mark_strongest();
            s.or_say(done);
        });
        add(
            "Search with the transceiver",
            help::SCAN,
            Self::toggle_search,
        );
        add("Search on", help::SCAN, Self::search_on);
        add("Leave out this frequency", help::SCAN, Self::leave_out_here);
        add("Stop the voice message", help::VOICE, Self::stop_voice);
        add("Read D-STAR callsigns", help::DSTAR, |s| {
            let done = s.read_dstar();
            s.or_say(done);
        });
        add("Set D-STAR callsigns", help::DSTAR, |s| {
            let done = s.write_dstar();
            s.or_say(done);
        });
        add("Open the file of the chosen radio", help::FILES, |s| {
            let done = s.open_model_file();
            s.or_say(done);
        });
        add("Look for radio files now", help::WEB, |s| {
            let done = s.look_for_radio_files();
            s.or_say(done);
        });
        for number in (1..=voice::COUNT).filter(|n| self.voice_length(*n).is_some()) {
            let run = move |s: &mut Self| {
                let done = s.play_voice(number);
                s.or_say(done);
            };
            let name = format!("Send voice message {number}");
            all.push((name, help::VOICE, Box::new(run)));
        }
        for slot in 0..devices::SLOTS.len() {
            let Some((device, _)) = self.device_beside(slot) else {
                continue;
            };
            let deeds = device.actions.iter().filter(|a| !a.is_told());
            for action in deeds.filter(|a| a.choices.is_empty()) {
                let name = action.name.clone();
                let run = move |s: &mut Self| {
                    let done = s.act_beside(slot, &name, None);
                    s.or_say(done);
                };
                let label = format!("{}: {}", device.name, action.label);
                all.push((label, help::DEVICES, Box::new(run)));
            }
        }
        all
    }

    pub fn tools_state(&self) -> Value {
        json!({
            "tune": self.tune_state(),
            "sweep": self.sweep_state(),
            "search": self.scan_tool_state(),
            "voice": self.voice_state(),
            "dstar": self.dstar_state(),
            "devices": self.devices_state(),
            "if_output": self.if_state(),
            "files": self.files_state(),
            "files_from_web": self.web_words(),
        })
    }

    /// The tool `transceiver_tools`.
    pub fn tools_command(&mut self, wish: Wish) -> Result<Value, String> {
        let number = || wish.number.ok_or("number is missing");
        let name = || wish.name.as_deref().ok_or("name is missing");
        let text = || wish.text.as_deref().ok_or("text is missing");
        let hz = || {
            let hz = wish.hz.ok_or("frequency_hz is missing")?;
            match (1e3..=1e12).contains(&hz) {
                true => Ok(hz),
                false => Err("frequency_hz is not possible"),
            }
        };
        match wish.action.as_deref() {
            None | Some("state") => {}
            Some("tune") => self.start_tuning_up()?,
            Some("sweep") => self.start_sweep()?,
            Some("search") => self.start_search()?,
            Some("search_on") => self.search_on(),
            Some("leave_out") => self.leave_out_of_search(hz()?, true),
            Some("take_back") => self.leave_out_of_search(hz()?, false),
            Some("mark") => match wish.hz {
                Some(_) => self.mark_in_sweep(hz()?),
                None => self.mark_strongest()?,
            },
            Some("go_to") => self.go_to_found(hz()?),
            Some("voice_take") => self.take_voice(number()?, std::path::Path::new(text()?))?,
            Some("voice_play") => self.play_voice(number()?)?,
            Some("voice_name") => {
                self.texts.insert(voice::NAME, name()?.into());
                self.rename_voice(number()?);
            }
            Some("voice_delete") => self.delete_voice(number()?)?,
            Some("dstar_read") => self.read_dstar()?,
            Some("dstar_write") => self.write_dstar()?,
            Some("repeater_save") => {
                self.texts.insert(dstar::REPEATER, name()?.into());
                self.save_repeater()?;
            }
            Some("repeater_use") => self.use_repeater(name()?)?,
            Some("repeater_delete") => self.delete_repeater(name()?)?,
            Some("log_heard") => {
                let call = name()?.to_uppercase();
                let mut heard = self.tools.dstar.heard.iter();
                if !heard.any(|h| h.call == call) {
                    return Err(format!("{call} was not heard"));
                }
                self.log_dstar(&call);
            }
            Some("device") => {
                let slot = number()?.checked_sub(1).ok_or("number must be 1 to 3")?;
                self.act_beside(slot, name()?, wish.choice.as_deref())?;
            }
            Some("file_open") => self.open_radio_file(name()?)?,
            Some("file_text") => self.set_radio_text(text()?)?,
            Some("file_save") => self.save_radio_file()?,
            Some("file_delete") => self.delete_radio_file()?,
            Some("file_try") => self.try_radio_item(name()?)?,
            Some("files_from_web") => self.look_for_radio_files()?,
            Some("stop") => self.stop_tools(),
            Some(other) => return Err(format!("There is no action \"{other}\"")),
        }
        Ok(self.tools_state())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_option_begins_with_one_of_its_entries() {
        for (name, first) in OPTIONS {
            let all = entries(name).unwrap();
            assert!(all.contains(&first), "{name}: {first}");
        }
    }
}
