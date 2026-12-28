// SPDX-License-Identifier: MPL-2.0

//! The Weather screen: the pictures of the weather satellites Meteor-M, while they arrive and afterwards.
//!
//! Every radio with a receiver on one of their frequencies looks for them, whatever screen is open. When a satellite is
//! gone, its picture is saved in all the ways in which it can be seen.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver as Inbox, Sender, channel};
use std::sync::{Arc, OnceLock};

use gpui::{App, Div, RenderImage, div, px, rgb};
use image::RgbImage;
use perfect_sdr_engine::made_up_weather::{self, Plan};
use perfect_sdr_engine::{
    Drawn, WEATHER_WIDTH, Weather, WeatherChannel, WeatherPicture, WeatherReading, WeatherView,
    possible_center,
};
use serde_json::{Value, json};

use crate::choice::At;
use crate::files::{self, Folder};
use crate::orbit::{Pass, SATELLITES};
use crate::sstv::{fitted, name, rendered};
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;

/// How the picture is shown.
pub const VIEW: &str = "Weather picture as";
pub const VIEWS: &[&str] = &[
    "Automatic",
    "Color",
    "Visible light",
    "Near infrared",
    "Snow and ice (1.7 µm)",
    "Infrared (3.8 µm)",
    "Heat (11 µm)",
    "Heat (12 µm)",
];
/// The switch for a picture that stands on its head.
pub const TURN: &str = "Turn weather pictures around";

pub const HELP: &[(&str, &str)] = &[
    (
        "Weather frequencies",
        "Both Meteor-M satellites usually send on 137.9 MHz. 137.1 MHz is their reserve, try it when nothing comes during a high pass. The picture appears by itself, tuning to the exact frequency is not needed.",
    ),
    (
        VIEW,
        "Automatic shows colors by day and heat at night. The others show one channel of the satellite. It sends three of six, so only those that arrive can be chosen. All of them are saved.",
    ),
    (
        TURN,
        "The app knows from the orbit whether the satellite flies north or south and puts north at the top. Use this if a picture still stands on its head, for example one from a recording.",
    ),
    (
        "Saved weather pictures",
        "When the satellite is gone, its picture is saved by itself, in color and once for every channel, in the folder Weather of your pictures.",
    ),
];

/// Where the satellites send, in Hz.
pub const PLACES: [(&str, f64); 2] = [("Usual", 137.9e6), ("Reserve", 137.1e6)];
/// Their part of the band, in Hz.
const BAND: std::ops::Range<f64> = 136.95e6..138.05e6;
/// So close to a usual frequency, in Hz, it is meant.
const NEAR: f64 = 20_000.0;
/// Km for a pixel in a file. The satellite sees no more.
const FINE: f32 = 1.0;
/// Fewer lines are not saved.
const LEAST: usize = 24;
/// So many saved pictures are shown.
const SHOWN: usize = 24;
/// The longest side of a saved picture on the screen, large and in the list.
const LARGE: u32 = 2_000;
const SMALL: u32 = 260;
/// Lines of the sample picture.
const SAMPLE: usize = 1_200;

/// Something for a picture on the way to its file.
struct Job {
    picture: WeatherPicture,
    turned: bool,
    /// Without the way in which it is seen.
    base: PathBuf,
    /// Says how it went. Pictures that are saved in between do not need to.
    aloud: bool,
}

/// What the other threads have to say.
enum News {
    Saved(Result<PathBuf, String>, bool),
    Small(PathBuf, Option<RgbImage>),
    Large(PathBuf, Result<RgbImage, String>),
}

/// The newest picture of a radio.
struct Live {
    reading: WeatherReading,
    image: Option<Arc<RenderImage>>,
}

pub struct Saved {
    pub path: PathBuf,
    /// `None` until it was read, or if it cannot be read.
    pub image: Option<Arc<RenderImage>>,
}

pub struct WeatherPictures {
    /// By device.
    live: HashMap<usize, Live>,
    /// Where the pictures of the radios are saved, by device and number.
    bases: HashMap<(usize, u64), PathBuf>,
    /// The newest first.
    pub saved: Vec<Saved>,
    pub open: Option<(PathBuf, Arc<RenderImage>)>,
    /// A click asked for it, or for the present picture.
    pub wanted: Option<Option<PathBuf>>,
    /// Files that are read, so that it does not happen twice.
    reading: HashSet<PathBuf>,
    /// The folder has to be looked at again.
    changed: bool,
    sample: Option<(usize, Arc<RenderImage>)>,
    news: (Sender<News>, Inbox<News>),
}

impl Default for WeatherPictures {
    fn default() -> Self {
        Self {
            live: HashMap::new(),
            bases: HashMap::new(),
            saved: Vec::new(),
            open: None,
            wanted: None,
            reading: HashSet::new(),
            changed: true,
            sample: None,
            news: channel(),
        }
    }
}

pub fn folder() -> Result<PathBuf, String> {
    Ok(files::folder(Folder::Pictures)?.join("Weather"))
}

fn view_of(label: &str) -> WeatherView {
    let mut channels = WeatherChannel::ALL.into_iter();
    match channels.find(|c| c.label() == label) {
        Some(channel) => WeatherView::Only(channel),
        None if label == VIEWS[1] => WeatherView::Color,
        None => WeatherView::Auto,
    }
}

/// The end of the name of a file.
fn ending(view: WeatherView) -> &'static str {
    match view {
        WeatherView::Auto => "picture",
        WeatherView::Color => "color",
        WeatherView::Only(channel) => {
            ["visible", "near-ir", "snow", "ir", "heat", "heat-12"][channel.0 as usize - 1]
        }
    }
}

/// All the ways in which this picture can be seen.
fn views(picture: &WeatherPicture) -> Vec<WeatherView> {
    let color = Some(WeatherView::Color).filter(|v| picture.has(*v));
    let channels = picture.channels().into_iter().map(WeatherView::Only);
    color.into_iter().chain(channels).collect()
}

fn image_of(drawn: &Drawn) -> Option<RgbImage> {
    let (width, height) = (drawn.width as u32, drawn.height as u32);
    RgbImage::from_raw(width, height, drawn.pixels.to_vec())
}

fn png(drawn: &Drawn) -> Result<Vec<u8>, String> {
    let mut file = std::io::Cursor::new(Vec::new());
    image_of(drawn)
        .ok_or("The picture is damaged")?
        .write_to(&mut file, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(file.into_inner())
}

/// Writes the picture in every way. Returns the first file.
fn save(job: &Job) -> Result<PathBuf, String> {
    let folder = job.base.parent().ok_or("There is no folder")?;
    std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let mut first = None;
    for view in views(&job.picture) {
        let Some(drawn) = job.picture.draw(view, FINE, job.turned) else {
            continue;
        };
        let mut path = job.base.clone().into_os_string();
        path.push(format!("_{}.png", ending(view)));
        let path = PathBuf::from(path);
        std::fs::write(&path, png(&drawn)?).map_err(|e| format!("{}: {e}", path.display()))?;
        first.get_or_insert(path);
    }
    first.ok_or("There is no picture yet".into())
}

fn read(path: &Path, side: u32) -> Result<RgbImage, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let image = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(match image.width().max(image.height()) > side {
        true => image.thumbnail(side, side),
        false => image,
    }
    .to_rgb8())
}

/// The files in the folder, the newest first, and of one picture that in color first.
fn list() -> Vec<PathBuf> {
    let Some(files) = folder().ok().and_then(|f| std::fs::read_dir(f).ok()) else {
        return Vec::new();
    };
    let mut all: Vec<PathBuf> = files
        .flatten()
        .map(|f| f.path())
        .filter(|p| p.extension().is_some_and(|e| e == "png"))
        .collect();
    let key = |path: &PathBuf| {
        let name = name(path).to_string();
        let (base, view) = name.rsplit_once('_').unwrap_or((&name, ""));
        (base.to_string(), view == "color.png", name.clone())
    };
    all.sort_by_cached_key(|p| std::cmp::Reverse(key(p)));
    all
}

/// Whether a satellite flies north at a time.
fn flies_north(station: &Station, satellite: usize, time: f64) -> Option<bool> {
    let at = |time| station.sky.at(satellite, time).map(|p| p.latitude);
    Some(at(time + 5.0)? > at(time)?)
}

fn sample_picture() -> &'static WeatherPicture {
    static SAMPLE_PICTURE: OnceLock<WeatherPicture> = OnceLock::new();
    SAMPLE_PICTURE.get_or_init(|| {
        let plan = Plan {
            strips: SAMPLE / 8,
            channels: [1, 2, 4],
            interleaved: false,
            quality: 70,
        };
        made_up_weather::picture(plan, made_up_weather::earth)
    })
}

/// What the screen says about the picture it shows.
pub struct ShownWeather {
    pub title: String,
    pub about: String,
    pub picture: gpui::AnyElement,
}

impl Station {
    pub fn weather_view(&self) -> WeatherView {
        view_of(self.option(VIEW))
    }

    /// Where the satellite is expected that this receiver is tuned to, if it is one.
    fn weather_place(rx: &Receiver) -> Option<f64> {
        let hz = rx.received();
        let usual = PLACES.iter().map(|p| p.1);
        BAND.contains(&hz)
            .then(|| usual.into_iter().find(|p| (p - hz).abs() < NEAR))
            .map(|p| p.unwrap_or(hz))
    }

    /// Where this radio looks for pictures, if it does. The receiver of the Weather screen goes first.
    fn weather_plan(&self, device: usize) -> Option<Weather> {
        let own = self.receivers.get(self.selected_on(Screen::Weather));
        let mut all = own.into_iter().chain(&self.receivers);
        let frequency = all
            .by_ref()
            .filter(|r| r.device == device)
            .find_map(Self::weather_place)?;
        Some(Weather {
            frequency,
            view: self.weather_view(),
            turned: self.is_weather_turned(device),
        })
    }

    /// The weather satellite that is highest now. A recording was made at another time.
    fn weather_satellite(&self, device: usize) -> Option<usize> {
        if device == PLAYED {
            return None;
        }
        let now = now();
        let all = (0..SATELLITES.len()).filter(|i| SATELLITES[*i].weather());
        // A public radio hears those that fly where it stands.
        let height = |i: usize| match self.place_of_shared(device) {
            Some(place) => Some(self.sky.at(i, now)?.seen_from(&place).elevation),
            None => self.sky.view(i, now).map(|v| v.elevation),
        };
        all.filter_map(|i| Some((i, height(i)?)))
            .filter(|(_, height)| *height > -5.0)
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    fn is_weather_turned(&self, device: usize) -> bool {
        let north = self
            .weather_satellite(device)
            .and_then(|s| flies_north(self, s, now()));
        north.unwrap_or(false) != self.is_on(TURN)
    }

    /// The next pass of a weather satellite, or the one that runs.
    pub fn next_weather_pass(&self) -> Option<&Pass> {
        let all = self.sky.passes(now());
        all.filter(|p| p.satellite().weather())
            .min_by(|a, b| a.rise.total_cmp(&b.rise))
    }

    /// Goes to a frequency of the satellites with the receiver of the Weather screen.
    pub fn receive_weather_at(&mut self, hz: f64) {
        self.at(At::On(Screen::Weather), |s| {
            if s.receiver().is_none() {
                return s.say("Connect a radio first");
            }
            s.jump_with(hz, Mode::Nfm);
            s.make_weather_room();
        });
    }

    /// The signal is wider than what is heard of it, so the band may have to move a little further.
    fn make_weather_room(&self) {
        let Some((rx, radio)) = self.receiver().zip(self.current()) else {
            return;
        };
        let Source::Live { engine, status, .. } = &radio.source else {
            return;
        };
        if radio.is_recording() || radio.left.is_some() {
            return;
        }
        let (hz, rate) = (rx.received(), radio.rate());
        let reach = (rate * 0.46 - WEATHER_WIDTH / 2.0).max(0.0);
        let now = status.settings.center;
        if (now - hz).abs() > reach {
            let new = now.clamp(hz - reach, hz + reach);
            engine.set_center(possible_center(new, rate));
        }
    }

    /// Fetches what is new and saves pictures that are complete. Runs with every tick.
    pub fn follow_weather(&mut self, cx: &mut App) {
        let mut finished = Vec::new();
        for radio in &self.radios {
            let Source::Live { engine, .. } = &radio.source else {
                continue;
            };
            let device = radio.device;
            // Often enough for a satellite, and nothing has to be calculated in between.
            if self.ticks.is_multiple_of(10) {
                engine.set_weather(self.weather_plan(device));
            }
            let all = engine.take_weather().into_iter();
            finished.extend(all.map(|(number, picture)| (device, number, picture)));
            if !self.ticks.is_multiple_of(10) {
                continue;
            }
            let reading = engine.weather();
            let old = self.weather.live.remove(&device);
            let new = reading.drawn.as_ref().map(|d| Arc::as_ptr(&d.pixels));
            let (before, image) = old.map_or((None, None), |o| {
                let drawn = o.reading.drawn.as_ref().map(|d| Arc::as_ptr(&d.pixels));
                (drawn, o.image)
            });
            let image = match before == new {
                true => image,
                false => {
                    if let Some(image) = image {
                        cx.drop_image(image, None);
                    }
                    let drawn = reading.drawn.as_ref().and_then(image_of);
                    drawn.map(rendered)
                }
            };
            self.weather.live.insert(device, Live { reading, image });
        }
        for (device, number, picture) in finished {
            self.keep_weather(device, number, picture, true);
        }
        let gone: Vec<usize> = (self.weather.live.keys().copied())
            .filter(|d| self.radio(*d).is_none())
            .collect();
        for device in gone {
            self.weather.bases.retain(|(d, _), _| *d != device);
            if let Some(image) = self.weather.live.remove(&device).and_then(|l| l.image) {
                cx.drop_image(image, None);
            }
        }
        self.hear_weather_news(cx);
        if let Some(wanted) = self.weather.wanted.take() {
            if let Some((_, old)) = self.weather.open.take() {
                cx.drop_image(old, None);
            }
            if let Some(path) = wanted {
                let news = self.weather.news.0.clone();
                std::thread::spawn(move || {
                    let image = read(&path, LARGE);
                    _ = news.send(News::Large(path, image));
                });
            }
        }
        if self.screen == Screen::Weather {
            if self.weather.changed || self.ticks.is_multiple_of(80) {
                self.weather.look(cx);
            }
            self.draw_weather_sample(cx);
        }
    }

    fn hear_weather_news(&mut self, cx: &mut App) {
        let news: Vec<News> = self.weather.news.1.try_iter().collect();
        for news in news {
            match news {
                News::Saved(result, aloud) => {
                    self.weather.changed = true;
                    match result {
                        Ok(path) if aloud => self.say(format!("Picture saved: {}", name(&path))),
                        Ok(_) => {}
                        Err(e) => {
                            self.complain("pictures", format!("The picture was not saved: {e}"));
                        }
                    }
                }
                News::Small(path, image) => {
                    let saved = self.weather.saved.iter_mut().find(|s| s.path == path);
                    // One that cannot be read is not tried again.
                    let Some(image) = image else { continue };
                    self.weather.reading.remove(&path);
                    let old = saved.and_then(|s| s.image.replace(rendered(image)));
                    if let Some(old) = old {
                        cx.drop_image(old, None);
                    }
                }
                News::Large(path, Ok(image)) => {
                    let new = (path, rendered(image));
                    if let Some((_, old)) = self.weather.open.replace(new) {
                        cx.drop_image(old, None);
                    }
                }
                News::Large(_, Err(e)) => self.say(e),
            }
        }
    }

    /// The sample radio has a picture of its own that grows and begins again.
    fn draw_weather_sample(&mut self, cx: &mut App) {
        let is_sample = self.current().is_some_and(Radio::is_sample);
        let lines = 600 + self.ticks as usize / 80 * 16 % (SAMPLE - 600);
        let key = lines * VIEWS.len() * 2
            + VIEWS
                .iter()
                .position(|v| *v == self.option(VIEW))
                .unwrap_or(0)
                * 2
            + usize::from(self.is_on(TURN));
        let old = self.weather.sample.as_ref().map(|s| s.0);
        if old == is_sample.then_some(key) {
            return;
        }
        if let Some((_, old)) = self.weather.sample.take() {
            cx.drop_image(old, None);
        }
        if is_sample {
            let turned = self.is_on(TURN);
            let drawn = sample_picture().draw(self.weather_view(), 2.0, turned);
            let drawn = drawn.or_else(|| sample_picture().draw(WeatherView::Auto, 2.0, turned));
            let image = drawn.as_ref().and_then(image_of).map(|image| {
                let high = (image.height() * lines as u32 / SAMPLE as u32).max(1);
                let top = if turned { image.height() - high } else { 0 };
                image::imageops::crop_imm(&image, 0, top, image.width(), high).to_image()
            });
            self.weather.sample = image.map(|i| (key, rendered(i)));
        }
    }

    /// Where the picture of a radio is saved. It stays the same while the picture grows.
    fn weather_base(
        &mut self,
        device: usize,
        number: u64,
        picture: &WeatherPicture,
    ) -> Result<PathBuf, String> {
        if let Some(base) = self.weather.bases.get(&(device, number)) {
            return Ok(base.clone());
        }
        // Eight lines take 1.2 seconds.
        let start = now() - picture.lines() as f64 * 0.15;
        let satellite = self.weather_satellite(device);
        let satellite = satellite.map_or("Meteor-M".into(), |s| {
            let letters = SATELLITES[s].name.chars();
            letters
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                .collect::<String>()
        });
        let name = format!(
            "{}_{}Z_{satellite}",
            date_at(start).replace('-', ""),
            clock_at(start).replace(':', ""),
        );
        let base = folder()?.join(name);
        self.weather.bases.insert((device, number), base.clone());
        Ok(base)
    }

    fn weather_job(
        &mut self,
        device: usize,
        number: u64,
        picture: WeatherPicture,
        aloud: bool,
    ) -> Result<Job, String> {
        Ok(Job {
            base: self.weather_base(device, number, &picture)?,
            turned: self.is_weather_turned(device),
            picture,
            aloud,
        })
    }

    /// Saves a picture without holding up the window.
    fn keep_weather(&mut self, device: usize, number: u64, picture: WeatherPicture, aloud: bool) {
        match self.weather_job(device, number, picture, aloud) {
            Ok(job) => {
                let news = self.weather.news.0.clone();
                std::thread::spawn(move || {
                    _ = news.send(News::Saved(save(&job), job.aloud));
                });
            }
            Err(e) => self.complain("pictures", format!("The picture was not saved: {e}")),
        }
    }

    /// Before the app ends or a radio goes: what was received is not lost.
    pub fn keep_unfinished_weather(&mut self, only: Option<usize>) {
        let devices = self.radios.iter().map(|r| r.device);
        let devices: Vec<usize> = devices.filter(|d| only.is_none_or(|o| o == *d)).collect();
        for device in devices {
            let Some(Source::Live { engine, .. }) = self.radio(device).map(|r| &r.source) else {
                continue;
            };
            let mut all = engine.take_weather();
            let reading = engine.weather();
            if !reading.finished && reading.picture.lines() >= LEAST {
                all.push((reading.number, reading.picture));
            }
            for (number, picture) in all {
                // Nothing is left to wait for another thread.
                let job = self.weather_job(device, number, picture, false);
                if let Err(e) = job.and_then(|j| save(&j)) {
                    self.complain("pictures", format!("The picture was not saved: {e}"));
                }
                self.weather.changed = true;
            }
        }
    }

    /// The radio whose picture the screen shows.
    fn weather_device(&self) -> Option<usize> {
        let rx = self.receivers.get(self.selected_on(Screen::Weather))?;
        Some(rx.device)
    }

    fn live_weather(&self) -> Option<&Live> {
        self.weather.live.get(&self.weather_device()?)
    }

    pub fn can_save_weather(&self) -> bool {
        let lines = self.live_weather().map(|l| l.reading.picture.lines());
        self.weather.open.is_none() && lines.is_some_and(|l| l >= LEAST)
    }

    pub fn save_this_weather(&mut self) {
        let device = self.weather_device();
        let reading = self.live_weather().map(|l| l.reading.clone());
        match device.zip(reading) {
            Some((device, r)) if r.picture.lines() >= LEAST => {
                self.keep_weather(device, r.number, r.picture, true);
            }
            _ => self.say("There is no picture yet"),
        }
    }

    /// The ways in which the present picture can be seen. Until there is one, all that are usual.
    pub fn weather_views(&self) -> Vec<&'static str> {
        let is_sample = self
            .weather_device()
            .and_then(|d| self.radio(d))
            .is_some_and(Radio::is_sample);
        let picture = match is_sample {
            true => Some(sample_picture()),
            false => self.live_weather().map(|l| &l.reading.picture),
        };
        let there = |label: &&&'static str| {
            let view = view_of(label);
            view == WeatherView::Auto
                || **label == self.option(VIEW)
                || picture.is_some_and(|p| p.has(view))
        };
        VIEWS.iter().filter(there).copied().collect()
    }

    pub fn shown_weather(&self) -> ShownWeather {
        let radio = self.weather_device().and_then(|d| self.radio(d));
        if let Some((path, image)) = &self.weather.open {
            return ShownWeather {
                title: "Saved picture".into(),
                about: name(path).to_string(),
                picture: fitted(image.clone()),
            };
        }
        if radio.is_some_and(Radio::is_sample)
            && let Some((_, image)) = &self.weather.sample
        {
            let letters = div()
                .absolute()
                .left(px(16.0))
                .top(px(12.0))
                .px(px(8.0))
                .rounded(px(6.0))
                .bg(gpui::black().opacity(0.6))
                .text_color(gpui::white())
                .font_weight(BOLD)
                .child("SAMPLE PICTURE");
            let picture = div()
                .relative()
                .size_full()
                .child(fitted(image.clone()))
                .child(letters);
            return ShownWeather {
                title: "Receiving a picture".into(),
                about: "Sample picture, not decoded from the signal".into(),
                picture: picture.into_any_element(),
            };
        }
        let (title, about) = self.weather_words(radio);
        let live = self.live_weather().and_then(|l| l.image.clone());
        ShownWeather {
            picture: match live {
                Some(image) => fitted(image),
                None => self.weather_hint(radio).into_any_element(),
            },
            title,
            about,
        }
    }

    fn weather_words(&self, radio: Option<&Radio>) -> (String, String) {
        let reading = self.live_weather().map(|l| &l.reading);
        let tuned = self
            .receivers
            .get(self.selected_on(Screen::Weather))
            .and_then(Self::weather_place);
        let state = reading.map(|r| r.state).unwrap_or_default();
        let lines = reading.map_or(0, |r| r.picture.lines());
        let clear = format!("{lines} lines, {:.0} dB", state.quality);
        let running = radio.is_some_and(|r| r.running);
        let (title, about) = match reading {
            _ if !running || tuned.is_none() => ("Not receiving", String::new()),
            Some(r) if r.cut => ("Not receiving", String::new()),
            Some(r) if state.locked && !r.finished => ("Receiving a picture", clear),
            Some(r) if !r.finished => ("The signal is gone for a moment", clear),
            _ if state.locked => (
                "A satellite is there",
                format!("{:.0} dB, not clear enough yet", state.quality),
            ),
            _ if lines > 0 => ("Received", format!("{lines} lines")),
            _ => ("Waiting for a satellite", self.weather_pass_words()),
        };
        (title.into(), about)
    }

    /// When the next satellite comes.
    pub fn weather_pass_words(&self) -> String {
        let rx = self.receivers.get(self.selected_on(Screen::Weather));
        if let Some(rx) = rx.filter(|r| self.place_of_shared(r.device).is_some()) {
            let flyby = self.directory.flybys.get(self.address(rx.device));
            return flyby.map_or(String::new(), |f| {
                format!("Over this public radio: {}", f.words(now()))
            });
        }
        let Some(pass) = self.next_weather_pass() else {
            return String::new();
        };
        let (name, height) = (pass.satellite().name, pass.highest);
        match pass.rise <= now() {
            true => format!("{name} is up now, up to {height:.0}° high"),
            false => format!(
                "Next: {name} at {} UTC, {height:.0}° high",
                &clock_at(pass.rise)[..5]
            ),
        }
    }

    /// What to do while there is no picture.
    fn weather_hint(&self, radio: Option<&Radio>) -> Div {
        let rx = self.receivers.get(self.selected_on(Screen::Weather));
        let cut = self.live_weather().is_some_and(|l| l.reading.cut);
        let hint = match (radio, rx) {
            (None, _) | (_, None) => "Connect a radio first.",
            (Some(r), _) if !r.running => "The radio is stopped.",
            (_, Some(rx)) if Self::weather_place(rx).is_none() => {
                "Choose 137.9 MHz. The picture then appears here by itself when a satellite passes."
            }
            _ if cut => {
                "The radio receives another part of the band, or too little of it. Choose the frequency again to move it."
            }
            _ => {
                "The picture appears here by itself, line by line, as soon as the satellite is high enough. A pass takes about ten minutes."
            }
        };
        let when = self.weather_pass_words();
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(8.0))
            .p(px(24.0))
            .text_center()
            .text_color(rgb(hue().text_dim))
            .child(hint)
            .when(!when.is_empty(), |d| d.child(when))
    }

    /// The state for other programs.
    pub fn weather_state(&self) -> Value {
        let device = self.weather_device();
        let live = self.live_weather();
        let state = live.map(|l| l.reading.state).unwrap_or_default();
        let tuned = self
            .receivers
            .get(self.selected_on(Screen::Weather))
            .and_then(Self::weather_place);
        let is_live = live.is_some() && tuned.is_some();
        let picture = live.map(|l| &l.reading.picture);
        let number = live.map(|l| l.reading.number);
        let file = device
            .zip(number)
            .and_then(|key| self.weather.bases.get(&key));
        json!({
            "radio": device,
            "listening_hz": tuned.filter(|_| is_live),
            "signal_outside_the_band": live.is_some_and(|l| l.reading.cut),
            "signal_found": is_live && state.locked,
            "receiving": is_live && live.is_some_and(|l| !l.reading.finished && l.reading.number > 0),
            "symbols_per_second": state.symbols,
            "beside_hz": state.offset.round(),
            "quality_db": (f64::from(state.quality) * 10.0).round() / 10.0,
            "wrong_bits": (f64::from(state.errors) * 1000.0).round() / 1000.0,
            "good_frames": state.good,
            "bad_frames": state.bad,
            "lines": picture.map_or(0, WeatherPicture::lines),
            "views": self.weather_views(),
            "view": self.option(VIEW),
            "saved_as": file,
            "next_pass": self.next_weather_pass().map(|p| json!({
                "satellite": p.satellite().name,
                "rise": format!("{}T{}Z", date_at(p.rise), clock_at(p.rise)),
                "highest_degrees": p.highest.round(),
            })),
            "needs_hz": WEATHER_WIDTH,
        })
    }

    /// What the tool for other programs does. A new view is drawn a moment later.
    pub fn weather_command(
        &mut self,
        frequency: Option<f64>,
        view: Option<&str>,
        picture: Option<&str>,
        save: bool,
    ) -> Result<(Option<Vec<u8>>, Value), String> {
        if let Some(view) = view {
            let known = VIEWS.iter().find(|v| v.eq_ignore_ascii_case(view));
            let known = known.ok_or(format!("view is one of: {}", VIEWS.join(", ")))?;
            self.set_option(VIEW, known);
        }
        if let Some(hz) = frequency {
            if !BAND.contains(&hz) {
                return Err("Weather satellites send between 137 and 138 MHz".into());
            }
            self.receive_weather_at(hz);
        }
        if save {
            if !self.can_save_weather() {
                return Err("There is no picture yet".into());
            }
            self.save_this_weather();
        }
        self.weather_file(picture)
    }

    pub fn saved_weather(&self) -> Vec<String> {
        let all = list().into_iter().take(100);
        all.map(|p| name(&p).to_string()).collect()
    }

    /// The picture as a file and what is known about it, for other programs.
    pub fn weather_file(&self, wanted: Option<&str>) -> Result<(Option<Vec<u8>>, Value), String> {
        if let Some(wanted) = wanted.filter(|w| *w != "current") {
            // Only what is in the folder, whatever else is asked for.
            let path = list().into_iter().find(|p| name(p) == wanted);
            let path = path.ok_or(format!("There is no saved picture \"{wanted}\""))?;
            let file = std::fs::read(&path).map_err(|e| e.to_string())?;
            return Ok((Some(file), json!({"file": path})));
        }
        let drawn = self.live_weather().and_then(|l| l.reading.drawn.as_ref());
        let file = drawn.map(png).transpose()?;
        let mut state = self.weather_state();
        state["saved_pictures"] = json!(self.saved_weather());
        Ok((file, state))
    }
}

impl WeatherPictures {
    fn look(&mut self, cx: &mut App) {
        let grown = std::mem::take(&mut self.changed);
        let mut old = std::mem::take(&mut self.saved);
        let mut unread = Vec::new();
        for path in list().into_iter().take(SHOWN) {
            let known = old.iter().position(|s| s.path == path);
            let image = known.and_then(|i| old.remove(i).image);
            // One that is written again can have grown.
            let is_new = image.is_none() || grown && self.is_written_now(&path);
            if is_new && self.reading.insert(path.clone()) {
                unread.push(path.clone());
            }
            self.saved.push(Saved { path, image });
        }
        if !unread.is_empty() {
            let news = self.news.0.clone();
            std::thread::spawn(move || {
                for path in unread {
                    let image = read(&path, SMALL).ok();
                    _ = news.send(News::Small(path, image));
                }
            });
        }
        for image in old.into_iter().filter_map(|s| s.image) {
            cx.drop_image(image, None);
        }
    }

    fn is_written_now(&self, path: &Path) -> bool {
        let name = name(path);
        self.bases.values().any(|b| name.starts_with(self::name(b)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_view_has_a_name_and_a_file() {
        for channel in WeatherChannel::ALL {
            assert!(VIEWS.contains(&channel.label()), "{}", channel.label());
        }
        let endings: HashSet<_> = VIEWS.iter().map(|v| ending(view_of(v))).collect();
        assert_eq!(endings.len(), VIEWS.len());
    }

    #[test]
    fn a_picture_is_saved_in_all_its_ways() {
        let folder = std::env::temp_dir().join(format!("weather-{}", std::process::id()));
        let job = Job {
            picture: sample_picture().clone(),
            turned: false,
            base: folder.join("20261228_101500Z_Meteor-M2-4"),
            aloud: true,
        };
        let first = save(&job).unwrap();
        assert!(name(&first).ends_with("_color.png"));
        let files = std::fs::read_dir(&folder).unwrap().count();
        assert_eq!(files, 4);
        let large = image::image_dimensions(&first).unwrap();
        assert!(large.0 > 2_500 && large.1 > 400, "{large:?}");
        assert_eq!(read(&first, SMALL).unwrap().width(), SMALL);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
