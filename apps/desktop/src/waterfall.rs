// SPDX-License-Identifier: MPL-2.0

//! How the waterfall looks beyond its colors: speed, smoothing, the amplifier for weak signals, the scale with its
//! offset, and the view of the sound against time. One list of controls, [`items`], stands on a page of the settings and
//! below View on every screen with a waterfall.

use std::time::Duration;

use gpui::{Context, Div, MouseButton, SharedString, div, px, rgb};

use crate::dialogs::Item;
use crate::draw::drawing;
use crate::records::FileWish;
use crate::scope::{Palette, ROW_TIME, Scale, Treat, Wave, Writing, ramps};
use crate::station::*;
use crate::theme::*;
use crate::words::{prelude::*, raw};
use crate::{files, themes};

pub const PAGE: &str = "Waterfall";
pub const SPEED: &str = "Speed";
pub const ITSELF: &str = "By itself";
pub const SPEEDS: [&str; 5] = [ITSELF, "Slow", "Normal", "Fast", "Very fast"];
pub const SCALE: &str = "Waterfall scale";
const ROOT: &str = "Square root";
pub const OVER_TIME: &str = "Smooth over time";
pub const OVER_BAND: &str = "Smooth over frequency";
pub const CUT: &str = "Noise cut";
pub const GAIN: &str = "Weak signal gain";
pub const WIDTH: &str = "Weak signal width";
pub const WAVE: &str = "Time view";
pub const GRID: &str = "Grid lines";
pub const SIZE: &str = "Size of the scale";
pub const FONT: &str = "Font of the scale";
pub const COLOR: &str = "Color of the scale";
pub const GROUND: &str = "Background of the scale";
pub const BOLD: &str = "Bold scale";
pub const ITALIC: &str = "Slanted scale";
pub const SHIFT: &str = "Shown frequency offset, Hz";
pub const TRANSVERTER: &str = "Transverter, MHz";
pub const OWN: &str = "Own colors";
pub const NAME: &str = "Name of the colors";

const USUAL: &str = "Normal";
const FROM_THEME: &str = "From theme";
const AMOUNTS: [&str; 4] = ["Off", "Low", "Medium", "High"];

/// Largest offset of the shown frequency, in Hz.
const MOST: f64 = 9_999.0;

pub const OPTIONS: [(&str, &str); 7] = [
    (SCALE, "Logarithmic"),
    (OVER_TIME, "Off"),
    (OVER_BAND, "Off"),
    (SIZE, USUAL),
    (FONT, FROM_THEME),
    (COLOR, FROM_THEME),
    (GROUND, FROM_THEME),
];
pub const TEXTS: [(&str, &str); 4] = [
    (SHIFT, ""),
    (TRANSVERTER, ""),
    (OWN, ramps::FIRST),
    (NAME, ""),
];
/// What the sliders are at the start: nothing is cut or amplified, and signals are compared with 500 Hz around them.
pub const VALUES: [(Slider, f32); 3] = [
    (Slider::NoiseCut, 0.0),
    (Slider::WeakGain, 0.0),
    (Slider::WeakWidth, 44.0),
];

pub const HELP: &[(&str, &str)] = &[
    (
        SCALE,
        "How strength becomes a color. Logarithmic shows every 10 dB as the same step, so weak signals are easy to see. Square root keeps the noise dark and lets strong signals stand out.",
    ),
    (
        CUT,
        "Everything that is not this far above the noise gets the darkest color, and what is left gets all the others. At the left end nothing is cut.",
    ),
    (
        OVER_TIME,
        "Each line of the waterfall is the average of 2, 4 or 8 lines. The noise becomes even and long weak signals are easier to see, but short ones get weaker.",
    ),
    (
        OVER_BAND,
        "Averages 3, 5 or 9 values beside each other, so the noise is less grainy. Narrow signals get wider and weaker.",
    ),
    (
        GAIN,
        "Compares every signal with its neighborhood, brings the noise everywhere to the same level and makes what stands out stronger. So a weak signal can be seen beside a strong one. At the left end it is off. It only changes the picture, not what is heard or decoded.",
    ),
    (
        WIDTH,
        "How wide the neighborhood is that a signal is compared with, from 100 to 1000 Hz. Choose it a few times as wide as the signals you look for: 100 Hz for PSK31 and Morse code, more for RTTY and Olivia.",
    ),
    (
        WAVE,
        "A strip below the waterfall with the sound you hear against time, as on an oscilloscope: 40 ms from left to right. Quiet sound is drawn larger, the number says how strong it is.",
    ),
    (
        GRID,
        "The lines behind the spectrum at round frequencies and levels.",
    ),
    (
        SIZE,
        "How large the numbers beside and below the spectrum are.",
    ),
    (
        FONT,
        "The letters of the numbers beside and below the spectrum.",
    ),
    (
        COLOR,
        "The color of the numbers beside and below the spectrum.",
    ),
    (
        GROUND,
        "The color behind the numbers beside and below the spectrum.",
    ),
    (BOLD, "Writes the numbers of the scales in bold."),
    (ITALIC, "Writes the numbers of the scales slanted."),
    (
        SHIFT,
        "Is added to every frequency the app shows and taken off what you type, up to 9999 Hz up or down. For a radio or a converter that is a little off when its correction cannot be changed. Not while QO-100 is followed, which has its beacon for that.",
    ),
    (
        TRANSVERTER,
        "How far a transverter or converter moves the band, in MHz: 116 if 28 MHz at the radio is 144 MHz on the air, -125 for an upconverter that brings shortwave to 125 MHz. The app then shows, saves and takes the frequency on the air, and the radio is tuned to its own. For QO-100 use the frequency of the LNB instead.",
    ),
    (
        OWN,
        "Six steps from weak to strong. Choose one, move its place and mix its color from red, green and blue. The waterfall shows it at once. Programs can write them as text: 0 #000000, 50 #1e90ff, 100 #ffffff.",
    ),
    (
        TAKE,
        "Puts the colors that are in use now into the editor, to change them.",
    ),
    (
        NAME,
        "Under this name your colors are saved as a file and stand in the list of colors.",
    ),
    (
        FROM_FILE,
        "Takes colors somebody else has made: a file that was saved here, or a theme.",
    ),
    (
        FOLDER,
        "Every file in this folder stands in the list of colors. The app follows a change within a second. It lies in the folder of the themes.",
    ),
];

const TAKE: &str = "Begin with the colors in use";
const FROM_FILE: &str = "Colors from a file";
const FOLDER: &str = "Folder of the colors";

/// How often the height of the waterfall is looked at, in ticks.
const LOOK: u64 = 40;
/// So many seconds shall be on the screen if the speed is found by itself.
const SEEN: f32 = 45.0;

pub struct Waterfall {
    /// The speed that was found by itself.
    speed: &'static str,
    /// The step of the own colors that is being changed.
    step: usize,
    pub open_folder: bool,
}

impl Default for Waterfall {
    fn default() -> Self {
        Self {
            speed: USUAL,
            step: 1,
            open_folder: false,
        }
    }
}

fn time_of(speed: &str) -> Duration {
    match speed {
        "Slow" => ROW_TIME * 2,
        "Fast" => ROW_TIME * 2 / 3,
        "Very fast" => ROW_TIME / 3,
        _ => ROW_TIME,
    }
}

/// The speed at which a waterfall of this height shows about [`SEEN`] seconds. It stays as it is while it nearly fits.
fn fitting(height: f32, now: &'static str) -> &'static str {
    let wanted = SEEN / height.max(1.0);
    let away = |speed: &str| (time_of(speed).as_secs_f32() / wanted).ln().abs();
    let all = SPEEDS.into_iter().skip(1);
    let best = all
        .min_by(|a, b| away(a).total_cmp(&away(b)))
        .unwrap_or(now);
    match away(best) + 0.12 < away(now) {
        true => best,
        false => now,
    }
}

/// Says why this cannot be the text of a field, if it is one of the waterfall.
pub fn check(field: &str, text: &str) -> Result<(), String> {
    match field {
        SHIFT if read_shift(text).is_none() => Err("The offset must be -9999 to 9999 Hz".into()),
        TRANSVERTER if read_transverter(text).is_none() => {
            Err("The transverter must be a number of MHz, such as 116 or -125".into())
        }
        OWN => ramps::read_own(text).map(|_| ()),
        _ => Ok(()),
    }
}

/// A whole number of Hz up to [`MOST`]; nothing is 0.
pub fn read_shift(text: &str) -> Option<f64> {
    let hz = number(text)?;
    (hz.abs() <= MOST).then_some(hz)
}

/// In Hz. Nothing is 0.
pub fn read_transverter(text: &str) -> Option<f64> {
    let mhz = number(text)?;
    (mhz.abs() <= 300_000.0).then_some((mhz * 1e6).round())
}

fn number(text: &str) -> Option<f64> {
    let text = text.trim().replace(',', ".").replace('\u{2212}', "-");
    match text.is_empty() {
        true => Some(0.0),
        false => text.parse().ok().filter(|n: &f64| n.is_finite()),
    }
}

pub fn entries(name: &str) -> Option<Vec<&'static str>> {
    let all: &[&str] = match name {
        SPEED => &SPEEDS,
        SCALE => &["Logarithmic", ROOT],
        OVER_TIME | OVER_BAND => &AMOUNTS,
        SIZE => &["Small", USUAL, "Large", "Very large"],
        FONT => &[
            FROM_THEME,
            "Roboto",
            "Saira",
            "Saira Condensed",
            "Work Sans",
        ],
        COLOR | GROUND => {
            let own = colors(name).iter().map(|c| c.0);
            return Some(std::iter::once(FROM_THEME).chain(own).collect());
        }
        _ => return None,
    };
    Some(all.to_vec())
}

fn colors(name: &str) -> &'static [(&'static str, u32)] {
    match name {
        COLOR => &[
            ("White", 0xffffff),
            ("Yellow", 0xffe14a),
            ("Orange", 0xffa040),
            ("Red", 0xff5a4a),
            ("Light green", 0x7be08a),
            ("Light blue", 0x7cc8ff),
            ("Black", 0x000000),
        ],
        _ => &[
            ("Black", 0x000000),
            ("Dark gray", 0x202428),
            ("Dark blue", 0x0c1a38),
            ("Dark green", 0x0c2416),
            ("White", 0xffffff),
        ],
    }
}

fn color_of(name: &str, chosen: &str) -> Option<u32> {
    let mut all = colors(name).iter();
    all.find(|c| c.0 == chosen).map(|c| c.1)
}

/// What can be set for a waterfall. `speed` is missing where the lines have a pace of their own.
pub fn items(speed: bool) -> Vec<(&'static str, Item)> {
    use Item::*;
    let mut all = vec![
        (SCALE, Options),
        (CUT, Slide(Slider::NoiseCut)),
        (OVER_TIME, Options),
        (OVER_BAND, Options),
        ("Weak signals", Heading),
        (GAIN, Slide(Slider::WeakGain)),
        (WIDTH, Slide(Slider::WeakWidth)),
        ("Sound", Heading),
        (WAVE, Check),
        ("Scale", Heading),
        (GRID, Check),
        (SIZE, Options),
        (FONT, Options),
        (COLOR, Options),
        (GROUND, Options),
        (BOLD, Check),
        (ITALIC, Check),
        (SHIFT, Text("0")),
        (TRANSVERTER, Text("0")),
    ];
    if speed {
        all.insert(0, (SPEED, Options));
    }
    all
}

/// The page of the settings: all of it, and the editor for own colors.
pub fn settings() -> Vec<(&'static str, Item)> {
    use Item::*;
    let mut all = items(true);
    let own = [
        ("Waterfall colors", Options),
        (OWN, Ramp),
        (
            TAKE,
            State(
                |_| String::new(),
                |_| Some(("Take over", Station::take_colors)),
            ),
        ),
        (NAME, Text("")),
        (
            "Save these colors",
            State(
                |_| String::new(),
                |_| Some(("Save", Station::save_colors_named)),
            ),
        ),
        (
            FROM_FILE,
            State(
                |_| String::new(),
                |_| Some(("Open", |s| s.file_wish = Some(FileWish::Colors))),
            ),
        ),
        (
            FOLDER,
            State(
                |_| String::new(),
                |_| Some(("Open", |s| s.waterfall.open_folder = true)),
            ),
        ),
        ("Picture", Heading),
    ];
    all.splice(0..0, own);
    all
}

impl Station {
    /// Time between two rows of the waterfall.
    pub fn row_time(&self) -> Duration {
        time_of(match self.option(SPEED) {
            ITSELF => self.waterfall.speed,
            chosen => chosen,
        })
    }

    pub fn use_speed(&self) {
        let time = self.row_time();
        for radio in &self.radios {
            radio.scope.borrow_mut().set_row_time(time);
        }
        self.transponder.near.borrow_mut().set_row_time(time);
    }

    /// Finds the speed by itself, takes over own colors and looks for files with colors.
    pub fn follow_waterfall(&mut self, cx: &mut Context<Self>) {
        if self.ticks.is_multiple_of(4)
            && let Ok(steps) = ramps::read_own(self.text(OWN))
        {
            ramps::use_own(steps);
        }
        if self.ticks.is_multiple_of(LOOK) && self.option(SPEED) == ITSELF {
            let part = 1.0 - self.part();
            let scopes = self.radios.iter().map(|r| r.scope.borrow());
            let heights = scopes.map(|s| f32::from(s.bounds.size.height) * part);
            let speed = fitting(heights.fold(0.0, f32::max), self.waterfall.speed);
            // Before it was drawn nobody knows how high it is.
            if speed != self.waterfall.speed
                && self.radios.iter().any(|r| r.scope.borrow().is_drawn())
            {
                self.waterfall.speed = speed;
                self.use_speed();
            }
        }
        if self.ticks.is_multiple_of(20)
            && let Some(problem) = ramps::reload().and_then(|p| p.into_iter().next())
        {
            log::warn!(target: "theme", "{problem}");
            self.say(format!("Waterfall colors: {problem}"));
        }
        if std::mem::take(&mut self.waterfall.open_folder) {
            match self.colors_folder() {
                Ok(folder) => files::show(&folder, cx),
                Err(e) => self.complain("files", e),
            }
        }
    }

    fn colors_folder(&self) -> Result<std::path::PathBuf, String> {
        let folder = ramps::folder().ok_or("There is no home folder")?;
        std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        Ok(folder)
    }

    /// What is done to the levels before they get their colors.
    pub fn treat(&self) -> Treat {
        let amount = |name| {
            let chosen = self.option(name);
            AMOUNTS.iter().position(|a| *a == chosen).unwrap_or(0)
        };
        Treat {
            scale: match self.option(SCALE) {
                ROOT => Scale::Root,
                _ => Scale::Logarithmic,
            },
            cut: self.noise_cut(),
            gain: self.value(Slider::WeakGain) / 100.0,
            width: self.weak_width(),
            rows: [1, 2, 4, 8][amount(OVER_TIME)],
            values: [1, 3, 5, 9][amount(OVER_BAND)],
        }
    }

    /// In dB above the noise.
    fn noise_cut(&self) -> f32 {
        self.value(Slider::NoiseCut) * 0.3
    }

    fn weak_width(&self) -> f64 {
        let hz = 100.0 + f64::from(self.value(Slider::WeakWidth)) * 9.0;
        (hz / 10.0).round() * 10.0
    }

    /// How the numbers of the scales are written.
    pub fn writing(&self) -> Writing {
        Writing {
            larger: match self.option(SIZE) {
                "Small" => -2.0,
                "Large" => 3.0,
                "Very large" => 5.0,
                _ => 0.0,
            },
            color: color_of(COLOR, self.option(COLOR)),
            ground: color_of(GROUND, self.option(GROUND)),
            font: Some(self.option(FONT)).filter(|f| *f != FROM_THEME),
            bold: self.is_on(BOLD),
            italic: self.is_on(ITALIC),
        }
    }

    /// The sound of the receiver of this radio that is heard, if the view of it is on.
    pub fn wave(&self, radio: &Radio) -> Option<Wave> {
        if !self.is_on(WAVE) {
            return None;
        }
        let rate = perfect_sdr_dsp::AUDIO_RATE as f32;
        let sound = match &radio.source {
            _ if !radio.running => Vec::new(),
            Source::Live { engine, .. } => engine.wave(),
            // Made up as its signals are.
            Source::Sample { .. } => {
                let rx = self.audible(radio.device).filter(|r| !r.muted);
                let above = rx.and_then(|r| self.level(r)).map_or(0.0, |l| l.1);
                sample_wave(self.ticks, above, rate)
            }
        };
        Some(Wave { sound, rate })
    }

    /// What is added to the frequencies at the radio by a transverter and the offset, in Hz. A satellite with a converter
    /// of its own has [`Station::converter`] instead.
    pub fn lift(&self) -> f64 {
        match self.is_on_qo100() {
            true => 0.0,
            false => self.transverter() + read_shift(self.text(SHIFT)).unwrap_or(0.0),
        }
    }

    pub fn transverter(&self) -> f64 {
        match self.is_on_qo100() {
            true => 0.0,
            false => read_transverter(self.text(TRANSVERTER)).unwrap_or(0.0),
        }
    }

    /// What a slider of the waterfall is set to.
    pub fn waterfall_words(&self, slider: Slider) -> Option<String> {
        let part = |shift: u32| format!("{}", self.own_step().1 >> shift & 0xff);
        Some(match slider {
            Slider::NoiseCut if self.noise_cut() == 0.0 => "Off".into(),
            Slider::NoiseCut => format!("{:.0} dB", self.noise_cut().max(1.0)),
            Slider::WeakGain if self.value(slider) == 0.0 => "Off".into(),
            Slider::WeakWidth => format!("{:.0} Hz", self.weak_width()),
            Slider::StepRed => part(16),
            Slider::StepGreen => part(8),
            Slider::StepBlue => part(0),
            _ => return None,
        })
    }

    // Own colors

    fn own_steps(&self) -> Vec<ramps::Step> {
        let first = || ramps::read_own(ramps::FIRST).unwrap_or_default();
        ramps::read_own(self.text(OWN)).unwrap_or_else(|_| first())
    }

    /// The step that is being changed.
    fn own_step(&self) -> ramps::Step {
        self.own_steps()[self.waterfall.step]
    }

    pub fn step_value(&self, slider: Slider) -> f32 {
        let (place, color) = self.own_step();
        let part = |shift: u32| (color >> shift & 0xff) as f32 / 2.55;
        match slider {
            Slider::StepRed => part(16),
            Slider::StepGreen => part(8),
            Slider::StepBlue => part(0),
            _ => place * 100.0,
        }
    }

    pub fn set_step_value(&mut self, slider: Slider, value: f32) {
        let (mut steps, at) = (self.own_steps(), self.waterfall.step);
        let (place, color) = steps[at];
        let mixed = |shift: u32| {
            let part = (value * 2.55).round().clamp(0.0, 255.0) as u32;
            color & !(0xff << shift) | part << shift
        };
        steps[at] = match slider {
            Slider::StepRed => (place, mixed(16)),
            Slider::StepGreen => (place, mixed(8)),
            Slider::StepBlue => (place, mixed(0)),
            // The first and the last one stay at the ends, the others between their neighbors.
            _ if at == 0 || at == steps.len() - 1 => return,
            _ => {
                let (low, high) = (steps[at - 1].0 + 0.01, steps[at + 1].0 - 0.01);
                let place = (value.round() / 100.0).clamp(low, high.max(low));
                ((place * 100.0).round() / 100.0, color)
            }
        };
        self.use_colors(&steps);
    }

    /// Puts these into the editor and shows them.
    pub fn use_colors(&mut self, steps: &[ramps::Step]) {
        let steps = ramps::six(steps);
        self.texts.insert(OWN, ramps::write_own(&steps));
        ramps::use_own(steps);
        self.unsaved = true;
        if self.config.palette != Palette::Own {
            self.set_option("Colors", ramps::OWN);
        }
    }

    fn take_colors(&mut self) {
        let steps = self.config.palette.steps();
        self.use_colors(&steps);
    }

    pub fn save_colors_named(&mut self) {
        let result = self.save_colors(&self.text(NAME).to_string());
        self.tell(result);
    }

    /// Saves the own colors as a file and uses it.
    pub fn save_colors(&mut self, name: &str) -> Result<String, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Type a name for the colors first".into());
        }
        if ramps::is_taken(name) {
            return Err(format!("The app has colors named {name} already"));
        }
        let text = ramps::write(name, &self.own_steps());
        self.keep_colors(name, &text)?;
        Ok(format!("Saved: {name}"))
    }

    fn keep_colors(&mut self, name: &str, text: &str) -> Result<(), String> {
        let path = self.colors_folder()?.join(ramps::file_name(name));
        perfect_sdr_logbook::write_safely(&path, text.as_bytes())
            .map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
        ramps::reload();
        self.set_option("Colors", themes::keep(name));
        Ok(())
    }

    /// Takes over a file with colors, or those of a theme.
    pub fn open_colors(&mut self, path: &std::path::Path) -> Result<String, String> {
        let wrong = |e: String| format!("Cannot read {}: {e}", path.display());
        let text = std::fs::read_to_string(path).map_err(|e| wrong(e.to_string()))?;
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        let (mut name, steps) = ramps::read(&text, &stem).map_err(wrong)?;
        if ramps::is_taken(&name) {
            name += " 2";
        }
        self.keep_colors(&name, &ramps::write(&name, &steps))?;
        Ok(format!("Waterfall colors: {name}"))
    }

    /// The editor for own colors: how they look, their steps, and the place and the color of the chosen one.
    pub fn ramp_editor(&self, cx: &mut Context<Self>) -> Div {
        let steps = self.own_steps();
        let chosen = self.waterfall.step;
        let shown = steps.clone();
        let strip = drawing(256.0, move |b| {
            for x in 0..128 {
                let color = ramps::color_at(&shown, x as f32 / 127.0);
                b.rect(x as f32 * 2.0, 0.0, 2.6, 40.0, rgb(color));
            }
        });
        let chips = steps.iter().enumerate().map(|(i, (place, color))| {
            let on = i == chosen;
            div()
                .id(("step", i))
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .min_w(px(either(40.0, 34.0)))
                .h(px(either(44.0, 32.0)))
                .rounded(px(theme().radius))
                .border_2()
                .border_color(rgb(if on { hue().text_strong } else { hue().line }))
                .bg(rgb(*color))
                .cursor_pointer()
                .pressed(on)
                .named(format!("Color {}", i + 1))
                // Readable on every color.
                .child(
                    div()
                        .px(px(4.0))
                        .rounded(px(3.0))
                        .bg(rgb(hue().popup))
                        .text_size(px(small()))
                        .child(raw(format!("{:.0}", place * 100.0))),
                )
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(Self::act(cx, move |s| s.waterfall.step = i))
        });
        let chips: Vec<_> = chips.collect();
        let sliders = [
            ("Place", Slider::StepPlace),
            ("Red part", Slider::StepRed),
            ("Green part", Slider::StepGreen),
            ("Blue part", Slider::StepBlue),
        ];
        let sliders: Vec<_> = sliders
            .into_iter()
            .map(|(name, slider)| {
                row()
                    .h(px(either(44.0, 30.0)))
                    .gap(px(12.0))
                    .child(div().flex_none().w(px(96.0)).child(name))
                    .child(self.slider(slider, cx))
                    .child(
                        div()
                            .flex_none()
                            .w(px(44.0))
                            .text_right()
                            .text_color(rgb(hue().text_soft))
                            .child(SharedString::from(self.slider_words(slider))),
                    )
            })
            .collect();
        column()
            .w_full()
            .gap(px(8.0))
            .child(
                div()
                    .h(px(40.0))
                    .rounded(px(theme().radius))
                    .overflow_hidden()
                    .child(strip),
            )
            .child(row().gap(px(6.0)).children(chips))
            .children(sliders)
    }
}

/// A voice that is not there: some tones that come and go, and the hiss below them.
fn sample_wave(ticks: u64, above: f32, rate: f32) -> Vec<f32> {
    let loud = ((above - 6.0) / 60.0).clamp(0.0, 0.6);
    let begin = (ticks % 4_000) as f32 * 0.025;
    let mut hiss = ticks as u32 | 1;
    (0..rate as usize / 10)
        .map(|i| {
            let time = begin + i as f32 / rate;
            let tone = |hz: f32| (time * hz * std::f32::consts::TAU).sin();
            // The random numbers of Numerical Recipes, good enough to look like noise.
            hiss = hiss.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = hiss as f32 / u32::MAX as f32 - 0.5;
            let voice = 0.5 * tone(180.0) + 0.3 * tone(540.0) + 0.2 * tone(1_260.0);
            loud * voice * (0.6 + 0.4 * tone(3.0)) + 0.02 * noise
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_speed_fits_the_height() {
        assert_eq!(fitting(300.0, USUAL), "Slow");
        assert_eq!(fitting(640.0, "Slow"), USUAL);
        assert_eq!(fitting(1000.0, USUAL), "Fast");
        assert_eq!(fitting(2200.0, USUAL), "Very fast");
        // Between two speeds it does not jump back and forth.
        assert_eq!(fitting(455.0, USUAL), USUAL);
        assert_eq!(fitting(455.0, "Slow"), "Slow");
        let times = SPEEDS.map(time_of);
        assert!(times[1..].windows(2).all(|t| t[0] > t[1]));
    }

    #[test]
    fn offsets_are_read() {
        assert_eq!(read_shift(""), Some(0.0));
        assert_eq!(read_shift("-9999"), Some(-9999.0));
        assert_eq!(read_shift("\u{2212}250"), Some(-250.0));
        assert_eq!(read_shift("10000"), None);
        assert_eq!(read_transverter("116"), Some(116e6));
        assert_eq!(read_transverter("-125,0"), Some(-125e6));
        assert_eq!(read_transverter("two"), None);
    }

    #[test]
    fn everything_has_help_and_choices() {
        for (name, item) in settings() {
            let explained = HELP.iter().any(|h| h.0 == name) || !crate::help::text(name).is_empty();
            let silent = matches!(item, Item::Heading) || name == "Save these colors";
            assert!(explained || silent, "{name}");
        }
        for (name, first) in OPTIONS {
            assert!(entries(name).unwrap().contains(&first), "{name}");
        }
        for name in [COLOR, GROUND] {
            assert_eq!(color_of(name, FROM_THEME), None);
            assert_eq!(color_of(name, "White"), Some(0xffffff));
        }
    }
}
