// SPDX-License-Identifier: MPL-2.0

//! A station that several devices use at the same time, and that may have several radios.
//!
//! Everybody has a frequency of their own inside of the band that a radio receives. One device moves the band, and another
//! one can take that over. What is only here: the radios below their station, who moves the band, and the message about it.

use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};

use gpui::{Context, Div, Stateful, px, rgb};
use perfect_sdr_engine::{RadioName, Share, StationInfo, full_address, is_remote, usb, with_radio};
use serde_json::{Value, json};

use crate::phone::kit::two_lines;
use crate::remote::station_of;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;

/// The deed in the search.
pub const TAKE: &str = "Take over the band";
/// What a station says instead of a device while its public page has the band. Nobody is asked before taking it over.
const PAGE: &str = "The public page";
const FROM_PAGE: &str =
    "This device moves the band now. It goes back to the public page when you disconnect";
const ONLY_INSIDE: &str = "You may tune only inside the band that this station receives";

#[derive(Default)]
pub struct Together {
    /// The radios of the stations that were in use since the start.
    radios: BTreeMap<String, Vec<RadioName>>,
    /// What each radio said last about who moves its band.
    known: HashMap<usize, Share>,
    /// Since when each radio is in use.
    joined: HashMap<usize, Instant>,
    /// The welcome text of each radio that was shown.
    welcomed: HashMap<usize, String>,
    /// The message that takes over the band of this radio when it is pressed.
    offer: Option<(String, usize)>,
    wish: Option<Refused>,
    /// Where a receiver goes as soon as this device moves the band.
    back: Option<Back>,
}

/// The station did not do what a receiver wanted.
struct Refused {
    device: usize,
    /// Where the receiver was before the station turned it back.
    place: Option<Place>,
    /// Whether the station has yet to turn it back. That can come later than the refusal.
    is_open: bool,
}

struct Back {
    device: usize,
    place: Place,
    since: Instant,
    /// The receiver was sent there. What the station has said before may still turn it away again.
    is_done: bool,
}

/// What a radio of a station is, in words, and where it is. Stations before 0.77.0 give a busy receiver only its address for a name.
pub fn told_radio(radio: &RadioName) -> (String, String) {
    let name = radio.name.trim();
    if usb::is_address(name) {
        let which = name.trim_start_matches("usb").trim_start_matches(':');
        let place = match which.is_empty() {
            true => "USB".into(),
            false => format!("USB, {which}"),
        };
        return (crate::words::t(usb::describe(name).0).to_string(), place);
    }
    // The transceiver is no address, and neither is what a receiver says of itself.
    if name.contains("://")
        || perfect_sdr_remote::radio_name(name) == radio.id && name.contains(':')
    {
        return (crate::words::t("Network receiver").to_string(), name.into());
    }
    let place = match radio.id.strip_prefix("usb") {
        Some(which) => format!("USB, {}", which.trim_start_matches('-')),
        None => String::new(),
    };
    // These are words of ours, the others are what a receiver says of itself.
    let is_ours = ["RTL-SDR stick", "SoapySDR radio", "Transceiver"].contains(&name);
    let name = match is_ours {
        true => crate::words::t(name).to_string(),
        false => name.into(),
    };
    (name, place.trim_end_matches(", ").into())
}

/// So long after connecting the app may still ask for the frequency it had before, which nobody has tuned to.
const SETTLES: Duration = Duration::from_secs(3);

/// So long a station may need to give the band to this device.
const PATIENCE: Duration = Duration::from_secs(60);

/// A receiver with its frequency, mode and width.
type Place = (u64, f64, Mode, f64);

impl Station {
    fn station_info(&self, device: usize) -> Option<&StationInfo> {
        match &self.radio(device)?.source {
            Source::Live { status, .. } if is_remote(self.address(device)) => {
                status.station.as_ref()
            }
            _ => None,
        }
    }

    fn shared_band(&self, device: usize) -> Option<&Share> {
        self.station_info(device)?.share.as_ref()
    }

    /// How well the line to the station carries.
    pub fn carries_words(&self, device: usize) -> Option<String> {
        let carries = self.station_info(device)?.carries;
        let delay = carries.delay?.as_millis();
        let kilobytes = (carries.heard + carries.said) / 1e3;
        Some(format!(
            "{delay} ms there and back, {kilobytes:.0} kB in a second"
        ))
    }

    /// The radios of a station that is or was in use, or that its owner has asked how it is.
    pub fn radios_of(&self, station: &str) -> Vec<RadioName> {
        if let Some(radios) = self.distant.together.radios.get(station) {
            return radios.clone();
        }
        let told = self.told_by(station).and_then(|t| t["radios"].as_array());
        let word = |radio: &Value, key: &str| radio[key].as_str().unwrap_or_default().to_string();
        let radios = told.into_iter().flatten().map(|r| RadioName {
            id: word(r, "id"),
            name: word(r, "name"),
        });
        radios.collect()
    }

    /// Whether the page lists the radios of this station one by one.
    pub fn has_more_radios(&self, station: &str) -> bool {
        self.radios_of(station).len() > 1
    }

    /// Notes what the stations say, and tells if somebody else moves the band. Runs with every refresh.
    pub fn follow_together(&mut self) {
        let mut offer = None;
        let devices: Vec<usize> = self.radios.iter().map(|r| r.device).collect();
        self.distant
            .together
            .known
            .retain(|device, _| devices.contains(device));
        let together = &mut self.distant.together;
        let known = &together.known;
        together
            .joined
            .retain(|device, _| known.contains_key(device));
        for device in devices {
            let Some(info) = self.station_info(device) else {
                continue;
            };
            let (share, radios) = (info.share.clone(), info.radios.clone());
            let (rights, welcome) = (info.rights, info.welcome.clone());
            let said = format!("{}: {welcome}", info.name);
            let shown = self.distant.together.welcomed.insert(device, said.clone());
            if !welcome.is_empty() && shown.is_none_or(|s| s != said) {
                self.say(crate::words::raw(&said).to_string());
            }
            let together = &mut self.distant.together;
            if !radios.is_empty() {
                let station = station_of(&self.texts[ADDRESSES[device]]);
                together.radios.insert(station, radios);
            }
            let Some(share) = share else { continue };
            let holder = share.holder.clone().unwrap_or_default();
            let last = together.known.insert(device, share.clone());
            together.joined.entry(device).or_insert_with(Instant::now);
            let was_refused = share.refused > last.as_ref().map_or(0, |l| l.refused);
            let was_taken = last.is_some_and(|l| l.holds) && !share.holds;
            if !rights.tunes {
                if was_refused {
                    self.say(ONLY_INSIDE);
                }
            } else if !share.holds && !holder.is_empty() && (was_refused || was_taken) {
                offer = Some((device, holder));
                // Something else that is refused afterwards does not change where the person wanted to be.
                let place = together.wish.take().filter(|w| w.device == device);
                together.wish = was_refused.then(|| Refused {
                    device,
                    place: place.and_then(|w| w.place),
                    is_open: true,
                });
            }
        }
        if let Some((device, holder)) = offer {
            // The radio belongs to whoever may move the band, not to the visitors.
            let joined = self.distant.together.joined.get(&device);
            let is_settled = joined.is_some_and(|since| since.elapsed() > SETTLES);
            if holder == PAGE && is_settled {
                if self.distant.together.wish.is_some() {
                    self.take_and_go(device);
                    self.say(FROM_PAGE);
                }
                return;
            }
            if holder == PAGE {
                // The next refusal must not lead back to where the app was before it connected.
                self.distant.together.wish = None;
            }
            let words =
                format!("{holder} moves the band of this radio. Press here to take it over");
            self.say(words.clone());
            self.distant.together.offer = Some((words, device));
        }
    }

    /// The message was pressed. That closes it, and does what it offers.
    pub fn press_notice(&mut self) {
        let notice = self.notice.take();
        self.audio_error = None;
        if let Some((words, device)) = self.distant.together.offer.take()
            && notice.is_some_and(|n| n.0 == words)
        {
            self.take_and_go(device);
        }
    }

    /// Takes the band over, and goes to where the station did not let the receiver go.
    fn take_and_go(&mut self, device: usize) {
        let wish = self.distant.together.wish.take();
        let taken = self.take_band(device).is_ok();
        // Back to what was refused, which the station has turned away meanwhile or will do.
        if let Some(wish) = wish.filter(|w| taken && w.device == device) {
            let place = wish.place.or_else(|| self.place_on(device));
            self.distant.together.back = place.map(|place| Back {
                device,
                place,
                since: Instant::now(),
                is_done: false,
            });
        }
    }

    /// Where the receiver is that is heard with this radio.
    fn place_on(&self, device: usize) -> Option<Place> {
        let rx = self.audible(device)?;
        Some((rx.id, rx.frequency, rx.mode, rx.width))
    }

    /// The station is about to turn the receiver of this radio.
    pub fn before_turning(&mut self, device: usize) {
        let place = self.place_on(device);
        let wish = self.distant.together.wish.as_mut();
        if let Some(wish) = wish.filter(|w| w.device == device && w.is_open) {
            (wish.place, wish.is_open) = (place, false);
        }
    }

    /// Brings a receiver to where it was wanted, once the band belongs to this device. `turned` are the radios whose stations have
    /// just turned a receiver.
    pub fn go_where_wanted(&mut self, turned: &[usize]) {
        let Some(mut back) = self.distant.together.back.take() else {
            return;
        };
        let holds = self.shared_band(back.device).is_some_and(|s| s.holds);
        if holds && (!back.is_done || turned.contains(&back.device)) {
            // The engine leaves out what it hears twice, so it has to know first where the station has turned the receiver.
            self.sync();
            let (id, frequency, mode, width) = back.place;
            let Some(rx) = self.receivers.iter_mut().find(|r| r.id == id) else {
                return;
            };
            (rx.frequency, rx.mode, rx.width) = (frequency, mode, width);
            back.is_done = true;
            self.sync();
        } else if holds && self.arrived(&back) {
            return;
        }
        if back.since.elapsed() < PATIENCE {
            self.distant.together.back = Some(back);
        }
    }

    /// Whether the station is where the receiver was wanted, or the person has gone elsewhere.
    fn arrived(&self, back: &Back) -> bool {
        let Some(rx) = self.audible(back.device) else {
            return true;
        };
        let is_there = (rx.id, rx.frequency, rx.mode) == (back.place.0, back.place.1, back.place.2);
        let wanted = rx.frequency + rx.shift;
        !is_there
            || self.radio(back.device).is_some_and(|r| match &r.source {
                Source::Live { status, .. } => {
                    let settings = &status.settings;
                    (settings.frequency - wanted).abs() < 1.0
                        && settings.mode == rx.mode.demodulation()
                }
                Source::Sample { .. } => true,
            })
    }

    /// From now on this device moves the band of the radio, and nobody else.
    pub fn take_band(&mut self, device: usize) -> Result<(), &'static str> {
        let share = self.shared_band(device);
        let share = share.ok_or("Only the band of a remote station can be taken over")?;
        if self.station_info(device).is_some_and(|i| !i.rights.tunes) {
            return Err(ONLY_INSIDE);
        }
        if share.holds {
            return Err("This device already moves the band");
        }
        if let Some(Source::Live { engine, .. }) = self.radio(device).map(|r| &r.source) {
            engine.take_band();
        }
        Ok(())
    }

    /// The same for the receiver in use.
    pub fn take_band_here(&mut self) {
        let Some(device) = self.current().map(|r| r.device) else {
            return;
        };
        if let Err(why) = self.take_band(device) {
            self.say(why);
        }
    }

    /// The radio in use that is this one of a station.
    pub fn device_of_radio(&self, station: &str, radio: &str) -> Option<usize> {
        let wanted = with_radio(station, radio);
        let is_it = |r: &&Radio| {
            let address = full_address(self.address(r.device));
            // Without a name in the address the station has chosen one.
            address == wanted
                || address == station
                    && self
                        .station_info(r.device)
                        .is_some_and(|i| i.radio == radio)
        };
        self.radios.iter().find(is_it).map(|r| r.device)
    }

    /// What stands below a station: its radios, and who moves the band if it is shared.
    pub fn station_radios(
        &self,
        i: usize,
        station: &str,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let line = |place: usize| {
            row()
                .id(gpui::SharedString::from(format!("station {i} {place}")))
                .w_full()
                .min_h(px(tap(46.0)))
                .pl(px(34.0))
                .pr(px(12.0))
                .gap(px(12.0))
                .rounded(px(9.0))
                .bg(rgb(hue().button))
        };
        let deed = |place: usize, label: &'static str| {
            let id = gpui::SharedString::from(format!("station deed {i} {place}"));
            let is_main = label == "Connect";
            button(id, label, if is_main { MAIN } else { Lit::No })
                .flex_none()
                .when(!is_main, |b| b.bg(rgb(hue().panel)))
        };
        let mut lines = Vec::new();
        let has_more = self.has_more_radios(station);
        for (place, radio) in self.radios_of(station).iter().enumerate() {
            let device = self.device_of_radio(station, &radio.id);
            let about = match device.and_then(|d| self.radio(d)) {
                Some(radio) => match radio.problem() {
                    Some(problem) => problem,
                    None if radio.is_connected() => "In use",
                    None => "Connecting",
                },
                None => "Not in use",
            };
            let address = with_radio(station, &radio.id);
            let label = match device {
                Some(_) => "Disconnect",
                None => "Connect",
            };
            let (name, whereabouts) = told_radio(radio);
            let name = crate::words::raw(&name);
            let about = match whereabouts.is_empty() {
                true => crate::words::t(about).to_string(),
                false => format!("{}, {whereabouts}", crate::words::t(about)),
            };
            // The only radio of a station is connected with the button of the station itself.
            let deed = has_more.then(|| {
                let deed = deed(place, label).named(format!("{label}, {name}"));
                deed.on_click(Self::act(cx, move |s| match device {
                    Some(device) => s.disconnect(device),
                    None => s.use_station(&address),
                }))
            });
            lines.push(
                line(place)
                    .child(two_lines(name, crate::words::raw(&about)))
                    .children(deed),
            );
        }
        for radio in &self.radios {
            let device = radio.device;
            if station_of(self.address(device)) != station {
                continue;
            }
            if self.has_station_rig(device) {
                let open = deed(200 + device, "Open").on_click(Self::act(cx, |s| {
                    s.open_transceiver();
                }));
                lines.push(
                    line(200 + device)
                        .child(two_lines(
                            "Controls of the transceiver",
                            "Buttons, meters, second frequency and commands",
                        ))
                        .child(open),
                );
            }
            let Some(share) = self.shared_band(device) else {
                continue;
            };
            // Who uses it alone has nobody to ask, unless the public page has the band.
            if share.guests < 2 && (share.holds || share.holder.is_none()) {
                continue;
            }
            let words = match (&share.holder, share.holds) {
                (Some(holder), false) => format!("{holder} moves the band"),
                (None, false) => "Nobody moves the band".into(),
                _ => "This device moves the band".into(),
            };
            let about = match share.guests {
                0 | 1 => "Taking it over lets you tune everywhere".to_string(),
                guests => format!("{guests} devices use {}", radio.name()),
            };
            let may = self.station_info(device).is_some_and(|i| i.rights.tunes);
            let deed = (!share.holds && may).then(|| {
                deed(100 + device, TAKE).on_click(Self::act(cx, move |s| {
                    let _ = s.take_band(device);
                }))
            });
            lines.push(
                line(100 + device)
                    .child(two_lines(words, about))
                    .children(deed),
            );
        }
        lines
    }

    /// The stations in use, for `remote_stations`.
    pub fn together_json(&self) -> Vec<Value> {
        let devices = self.radios.iter().map(|r| r.device);
        let told = devices.filter_map(|device| {
            let info = self.station_info(device)?;
            let station = station_of(self.address(device));
            let radios: Vec<Value> = (info.radios.iter())
                .map(|r| json!({"name": told_radio(r).0, "address": with_radio(&station, &r.id), "in_use": self.device_of_radio(&station, &r.id).is_some()}))
                .collect();
            let share = info.share.clone().unwrap_or_default();
            Some(json!({
                "radio": device,
                "devices_that_ask_to_be_let_in": self.knocks_json(device),
                "station": info.name,
                "version": info.version,
                "radios": radios,
                "devices": share.guests,
                "this_one_moves_the_band": share.holds,
                "band_moved_by": share.holder,
                "band_is_fixed_because": share.fixed,
                "delay_ms": info.carries.delay.map(|d| d.as_millis() as u64),
                "bytes_in_per_second": info.carries.heard.round(),
                "bytes_out_per_second": info.carries.said.round(),
                "left_out": info.carries.dropped,
                "controls_a_transceiver": self.has_station_rig(device),
            }))
        });
        told.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_radio_has_a_name_also_at_an_old_station() {
        let told = |id: &str, name: &str| {
            told_radio(&RadioName {
                id: id.into(),
                name: name.into(),
            })
        };
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(
            told("usb-00000001", "usb:00000001"),
            pair("RTL-SDR stick", "USB, 00000001")
        );
        assert_eq!(told("usb", "usb"), pair("RTL-SDR stick", "USB"));
        assert_eq!(told("usb-airspy-7", "usb:airspy/7").0, "Airspy");
        assert_eq!(
            told("usb-00000001", "Blog V3"),
            pair("Blog V3", "USB, 00000001")
        );
        assert_eq!(
            told("sdr---10.0.0.2-5555", "sdr://10.0.0.2:5555"),
            pair("Network receiver", "sdr://10.0.0.2:5555")
        );
        assert_eq!(told("10.0.0.2-1234", "10.0.0.2:1234").0, "Network receiver");
        assert_eq!(told("transceiver", "Transceiver"), pair("Transceiver", ""));
    }
}
