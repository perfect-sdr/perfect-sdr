// SPDX-License-Identifier: MPL-2.0

//! What the Digital screen reads: several tabs, each with a mode, and up to three places in each. The first place is
//! the one where the own signal goes.

use std::collections::BTreeMap;

use perfect_sdr_engine::{Digital, DigitalReading, DigitalWork};

use super::log::Log;
use super::meters::FOLLOWS;
use super::*;

/// The three places of a tab.
pub const NAMES: [&str; 3] = ["Main", "A", "B"];
pub const TABS: usize = 4;
/// The modes of the tabs in the settings.
pub const KEPT: &str = "Digital tabs";
/// The reader for all signals of the band. Those of the places have higher numbers, and 0 is that of the Listen screen.
pub const WHOLE: u64 = 1;
/// The part around the receiver in which something can be read, to each side.
pub const REACH: f64 = 20_000.0;
/// Ticks between two looks at what was read.
const EVERY: u64 = 4;

#[derive(Default)]
pub struct Channel {
    pub id: u64,
    /// As on the dial. The first place of the open tab has none: it goes along with the dial.
    pub place: Option<f64>,
    pub log: Log,
}

pub struct Tab {
    /// While the tab is open these two are in the settings, where the rest of the app finds them.
    pub mode: &'static str,
    pub reversed: bool,
    pub channels: [Option<Channel>; 3],
}

pub struct Tabs {
    pub all: Vec<Tab>,
    pub open: usize,
    /// The place that a click in the waterfall moves.
    pub active: usize,
    /// The number of the next reader.
    next: u64,
    /// What was read, by the number of the reader.
    pub readings: BTreeMap<u64, DigitalReading>,
    /// The last thing that was being sent, to find the start of the next one.
    was_sending: bool,
}

impl Default for Tabs {
    fn default() -> Self {
        let mut tabs = Self {
            all: Vec::new(),
            open: 0,
            active: 0,
            next: WHOLE + 1,
            readings: BTreeMap::new(),
            was_sending: false,
        };
        let first = tabs.tab("PSK31", false);
        tabs.all.push(first);
        tabs
    }
}

impl Tabs {
    fn channel(&mut self, place: Option<f64>) -> Channel {
        self.next += 1;
        Channel {
            id: self.next - 1,
            place,
            ..Default::default()
        }
    }

    fn tab(&mut self, mode: &'static str, reversed: bool) -> Tab {
        Tab {
            mode,
            reversed,
            channels: [Some(self.channel(None)), None, None],
        }
    }

    pub fn now(&self) -> &Tab {
        &self.all[self.open.min(self.all.len() - 1)]
    }

    pub fn now_mut(&mut self) -> &mut Tab {
        let open = self.open.min(self.all.len() - 1);
        &mut self.all[open]
    }

    /// The place of the open tab that is chosen.
    pub fn chosen(&self) -> &Channel {
        let channels = &self.now().channels;
        let chosen = channels.get(self.active).and_then(Option::as_ref);
        chosen
            .or(channels[0].as_ref())
            .expect("the first is always there")
    }
}

/// `PSK31; -RTTY 45` are two tabs, the second one upside down.
fn read(text: &str) -> Vec<(&'static str, bool)> {
    let one = |part: &str| {
        let part = part.trim();
        let (reversed, name) = match part.strip_prefix('-') {
            Some(name) => (true, name),
            None => (false, part),
        };
        let mode = modes().into_iter().find(|m| *m == name)?;
        Some((mode, reversed))
    };
    text.split(';').filter_map(one).take(TABS).collect()
}

impl Station {
    /// The tabs as they were at the last time the app ran.
    pub fn restore_tabs(&mut self) {
        let kept = read(self.text(KEPT));
        for (mode, reversed) in kept.into_iter().skip(1) {
            let tab = self.digital.tabs.tab(mode, reversed);
            self.digital.tabs.all.push(tab);
        }
    }

    fn keep_tabs(&mut self) {
        let one = |t: &Tab| format!("{}{}", if t.reversed { "-" } else { "" }, t.mode);
        // The open tab is the first after a start, because the settings have its mode.
        let tabs = &self.digital.tabs;
        let open = std::iter::once(tabs.now());
        let others = tabs.all.iter().enumerate().filter(|t| t.0 != tabs.open);
        let all: Vec<_> = open.chain(others.map(|t| t.1)).map(one).collect();
        let text = all.join("; ");
        if self.text(KEPT) != text {
            self.texts.insert(KEPT, text);
        }
    }

    /// Mode and direction of a tab.
    pub fn mode_of_tab(&self, number: usize) -> (&'static str, bool) {
        match number == self.digital.tabs.open {
            true => (self.option(MODE), self.is_on(REVERSED)),
            false => {
                let tab = &self.digital.tabs.all[number];
                (tab.mode, tab.reversed)
            }
        }
    }

    /// Where a place of a tab is, in Hz as on the dial.
    pub fn signal_place(&self, tab: usize, number: usize) -> Option<f64> {
        let channel = self.digital.tabs.all.get(tab)?.channels.get(number)?;
        let channel = channel.as_ref()?;
        match channel.place {
            Some(hz) => Some(hz),
            None => {
                let rx = self.receivers.get(self.selected_on(Screen::Digital))?;
                Some(rx.frequency + self.digital_offset(rx))
            }
        }
    }

    fn leave_tab(&mut self) {
        let open = self.digital.tabs.open;
        let place = self.signal_place(open, 0);
        let (mode, reversed) = self.mode_of_tab(open);
        let tab = self.digital.tabs.now_mut();
        (tab.mode, tab.reversed) = (mode, reversed);
        if let Some(main) = &mut tab.channels[0] {
            main.place = place;
        }
    }

    /// Goes to a tab, and to its frequency.
    pub fn open_digital_tab(&mut self, number: usize) {
        if number >= self.digital.tabs.all.len() || number == self.digital.tabs.open {
            return;
        }
        self.leave_tab();
        self.arrive_at_tab(number);
    }

    fn arrive_at_tab(&mut self, number: usize) {
        let tabs = &mut self.digital.tabs;
        (tabs.open, tabs.active) = (number, 0);
        let tab = tabs.now_mut();
        let (mode, reversed) = (tab.mode, tab.reversed);
        let place = tab.channels[0].as_mut().and_then(|c| c.place.take());
        self.choose_digital(mode, reversed);
        if let Some(hz) = place {
            self.go_to_signal(hz);
        }
        self.keep_tabs();
    }

    pub fn add_digital_tab(&mut self) {
        if self.digital.tabs.all.len() >= TABS {
            return self.say(format!("There can be {TABS} tabs"));
        }
        self.leave_tab();
        let (mode, reversed) = (self.option(MODE), self.is_on(REVERSED));
        let tabs = &mut self.digital.tabs;
        let tab = tabs.tab(mode, reversed);
        tabs.all.push(tab);
        (tabs.open, tabs.active) = (tabs.all.len() - 1, 0);
        self.keep_tabs();
    }

    pub fn close_digital_tab(&mut self, number: usize) {
        let count = self.digital.tabs.all.len();
        if count < 2 || number >= count {
            return;
        }
        let was_open = self.digital.tabs.open == number;
        let gone = self.digital.tabs.all.remove(number);
        for channel in gone.channels.iter().flatten() {
            self.forget_reader(channel.id);
        }
        if was_open {
            self.arrive_at_tab(number.min(count - 2));
        } else if number < self.digital.tabs.open {
            self.digital.tabs.open -= 1;
        }
        self.keep_tabs();
    }

    fn forget_reader(&mut self, id: u64) {
        self.digital.tabs.readings.remove(&id);
        if let Some(engine) = self.digital_engine() {
            engine.clear_digital_of(id);
        }
    }

    /// Sets a place of the open tab to a frequency, as on the dial.
    pub fn set_digital_place(&mut self, number: usize, hz: f64) {
        self.digital.tabs.active = number.min(NAMES.len() - 1);
        if number == 0 {
            return self.go_to_signal(hz);
        }
        let new = self.digital.tabs.channel(Some(hz));
        let channel = &mut self.digital.tabs.now_mut().channels[number.min(NAMES.len() - 1)];
        match channel {
            Some(channel) => channel.place = Some(hz),
            None => *channel = Some(new),
        }
    }

    /// Chooses a place of the open tab. One that is not used yet begins beside the first.
    pub fn choose_digital_place(&mut self, number: usize) {
        let tabs = &mut self.digital.tabs;
        if tabs.now().channels.get(number).is_some_and(Option::is_some) {
            tabs.active = number;
            return;
        }
        let open = tabs.open;
        if let Some(hz) = self.signal_place(open, 0) {
            self.set_digital_place(number, hz + 300.0 * number as f64);
        }
    }

    /// Ends the reading at A or B.
    pub fn end_digital_place(&mut self, number: usize) {
        if number == 0 || number >= NAMES.len() {
            return;
        }
        let gone = self.digital.tabs.now_mut().channels[number].take();
        self.digital.tabs.active = 0;
        if let Some(channel) = gone {
            self.forget_reader(channel.id);
        }
    }

    /// Moves the first place to a signal, and the dial too if it cannot be heard from here.
    pub fn go_to_signal(&mut self, hz: f64) {
        self.at(At::On(Screen::Digital), |s| {
            let Some(rx) = s.digital_receiver() else {
                return;
            };
            let device = rx.device;
            if !matches!(rx.mode, Mode::Usb | Mode::Lsb) {
                return s.tune_radio(device, hz);
            }
            if let Some(dial) = s.pick_digital(device, hz) {
                s.tune_radio(device, dial);
            }
        });
    }

    /// What the radio of the Digital screen is to read. `heard` is where its receiver stands.
    pub fn digital_plans(&self, rx: &Receiver, heard: f64) -> Vec<(u64, Digital)> {
        let shift = rx.received() - rx.frequency - heard;
        let plan = |work, hz: f64, is_reversed| Digital {
            is_reversed,
            follows: self.is_on(FOLLOWS),
            squelch: self.value(Slider::TextSquelch) / 100.0,
            speed: self.fixed_speed(),
            ..Digital::new(work, hz + shift)
        };
        let mut plans = Vec::new();
        for (number, tab) in self.digital.tabs.all.iter().enumerate() {
            let (mode, reversed) = self.mode_of_tab(number);
            for (place, channel) in tab.channels.iter().enumerate() {
                let (Some(channel), Some(hz)) = (channel, self.signal_place(number, place)) else {
                    continue;
                };
                let plan = plan(work(mode, false), hz, reversed);
                if plan.offset.abs() < REACH {
                    plans.push((channel.id, plan));
                }
            }
        }
        if let band @ (DigitalWork::Band(_) | DigitalWork::MorseBand) =
            work(self.option(MODE), true)
            && self.reads_band()
        {
            plans.push((WHOLE, plan(band, rx.frequency, self.is_on(REVERSED))));
        }
        plans
    }

    /// Takes over what was read, and what is sent.
    pub fn follow_texts(&mut self) {
        let ids: Vec<u64> = {
            let tabs = self.digital.tabs.all.iter();
            let places = tabs.flat_map(|t| t.channels.iter().flatten().map(|c| c.id));
            places.chain(self.reads_band().then_some(WHOLE)).collect()
        };
        if self.digital.paused_mode.is_none() && self.ticks.is_multiple_of(EVERY) {
            let read = |id: u64| Some((id, self.digital_engine()?.digital_of(id)));
            let real: BTreeMap<_, _> = ids.iter().filter_map(|id| read(*id)).collect();
            self.digital.tabs.readings = match real.is_empty() {
                true => self.sample_readings(),
                false => real,
            };
        }
        let now = now();
        let sends = self.is_outgoing() && self.digital.on_own_screen;
        let begins = sends && !self.digital.tabs.was_sending;
        let said = sends.then(|| self.outgoing_said().to_string());
        let open = self.digital.tabs.open;
        let Tabs {
            all,
            readings,
            was_sending,
            ..
        } = &mut self.digital.tabs;
        *was_sending = sends;
        for (number, tab) in all.iter_mut().enumerate() {
            for (place, channel) in tab.channels.iter_mut().enumerate() {
                let Some(channel) = channel else { continue };
                if let Some(reading) = readings.get(&channel.id) {
                    channel.log.follow(&reading.text.text, now);
                }
                if let Some(said) = said.as_ref().filter(|_| (number, place) == (open, 0)) {
                    channel.log.send(said, begins, now);
                }
            }
        }
    }

    /// The texts of all readers, for the callsigns in them. `shift` leads from the radio to the frequency on the air.
    pub fn texts_of_tabs(&self, shift: f64, is_live: bool) -> Vec<history::HeardText> {
        let rx = self.receivers.get(self.selected_on(Screen::Digital));
        let dial = rx.map_or(0.0, |r| r.received() - r.frequency);
        let mut all = Vec::new();
        for (number, tab) in self.digital.tabs.all.iter().enumerate() {
            let (mode, _) = self.mode_of_tab(number);
            for (place, channel) in tab.channels.iter().enumerate() {
                let Some(channel) = channel else { continue };
                let reading = self.reading_of(channel.id);
                let (Some(reading), Some(hz)) = (reading, self.signal_place(number, place)) else {
                    continue;
                };
                all.push(history::HeardText {
                    id: (channel.id, 0),
                    text: reading.text.text.clone(),
                    hz: reading.text.found.unwrap_or(hz + dial) + shift,
                    mode: mode.into(),
                    snr: reading.text.snr,
                    is_live,
                });
            }
        }
        let band = self.reading_of(WHOLE).filter(|_| self.reads_band());
        let stations = band.map_or(&[][..], |b| &b.stations);
        all.extend(stations.iter().map(|s| history::HeardText {
            id: (WHOLE, s.number),
            text: s.text.clone(),
            hz: s.hz + shift,
            mode: self.option(MODE).into(),
            snr: s.snr,
            is_live,
        }));
        all
    }

    pub fn reading_of(&self, id: u64) -> Option<&DigitalReading> {
        self.digital.tabs.readings.get(&id)
    }

    /// Throws away the text of the chosen place.
    pub fn clear_digital_text(&mut self) {
        let id = self.digital.tabs.chosen().id;
        if let Some(engine) = self.digital_engine() {
            engine.clear_digital_of(id);
        }
        let active = self.digital.tabs.active;
        if let Some(channel) = &mut self.digital.tabs.now_mut().channels[active] {
            channel.log.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_come_back_from_the_settings() {
        assert_eq!(
            read("PSK31; -RTTY 45"),
            [("PSK31", false), ("RTTY 45", true)]
        );
        assert_eq!(read(""), []);
        assert_eq!(read("nonsense; CW"), [("CW", false)]);
        assert_eq!(read(&"PSK31;".repeat(9)).len(), TABS);
    }

    #[test]
    fn the_first_tab_is_always_there() {
        let mut tabs = Tabs::default();
        assert_eq!(
            tabs.chosen().id,
            tabs.now().channels[0].as_ref().unwrap().id
        );
        tabs.active = 2;
        assert_eq!(
            tabs.chosen().id,
            tabs.now().channels[0].as_ref().unwrap().id
        );
        let second = tabs.tab("CW", false);
        assert_ne!(second.channels[0].as_ref().unwrap().id, tabs.chosen().id);
    }
}
