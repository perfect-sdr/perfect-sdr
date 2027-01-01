// SPDX-License-Identifier: MPL-2.0

//! Pictures that are sent with SSTV. A file or a saved picture is cut to the size of the mode and the callsign is written
//! into it. It leaves the way all else does, see `outgoing.rs`.

use std::path::Path;

use gpui::{Context, Div, Stateful, div, px, rgb};
use image::RgbImage;
use perfect_sdr_dsp::sstv::Sending;
use perfect_sdr_dsp::{AUDIO_RATE, morse};
use perfect_sdr_engine::PictureMode;
use serde_json::{Value, json};

use crate::card;
use crate::dialogs::Item;
use crate::outgoing::{Load, Way};
use crate::records::FileWish;
use crate::sstv::{Pictures, Shown, fitted, mode_from_label, name};
use crate::sstv_templates::Wish;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;

/// The option for the mode in which pictures are sent, and the text that is written into them.
pub const MODE: &str = "Send pictures in";
pub const WORDS: &str = "Words on pictures";
/// The callsign behind the picture as tones, as many programs read it, and in Morse code.
pub const FSK: &str = "Callsign after pictures (FSK ID)";
pub const MORSE: &str = "Morse callsign with pictures";
pub const MORSES: &[&str] = &["No", AFTER, BEFORE];
const AFTER: &str = "After the picture";
const BEFORE: &str = "Before the picture";
/// How much too fast the sound card of the transceiver runs.
pub const CLOCK: &str = "Sound card correction, ppm";
/// More is no sound card, but a mistake.
pub const MOST: f64 = 1_000.0;
pub const OPTIONS: [(&str, &str); 3] = [
    (MODE, "Martin 1"),
    (MORSE, "No"),
    (crate::sstv_templates::TEMPLATE, "CQ"),
];

pub fn texts() -> [(&'static str, String); 2] {
    [CLOCK, crate::sstv::FOLDER].map(|name| (name, String::new()))
}

/// The lines in the settings.
pub fn settings() -> Vec<(&'static str, Item)> {
    let mut all = vec![
        ("Pictures", Item::Heading),
        (MODE, Item::Options),
        (WORDS, Item::Text("{mycall}")),
        (FSK, Item::Check),
        (MORSE, Item::Options),
        (CLOCK, Item::Text("0")),
    ];
    // The Files app of an iPad shows only the folder of the app.
    if !cfg!(target_os = "ios") {
        all.push((crate::sstv::FOLDER, Item::Text("Pictures/Perfect SDR/SSTV")));
        let choose = |_: &Station| {
            let wish: fn(&mut Station) = |s| s.file_wish = Some(FileWish::PictureFolder);
            Some(("Choose", wish))
        };
        all.push(("Find the folder", Item::State(|_| String::new(), choose)));
    }
    all
}

/// What the settings say about them in a few words.
pub const ABOUT: [(&str, &str); 6] = [
    (MODE, "How SSTV pictures are sent"),
    (WORDS, "At the top of a picture from a file"),
    (FSK, "Other programs show it beside your picture"),
    (MORSE, "At the speed for Morse code"),
    (CLOCK, "Only for sending with a transceiver"),
    (crate::sstv::FOLDER, "Empty for the usual one"),
];

pub const HELP: &[(&str, &str)] = &[
    (
        "Send a picture",
        "Sends a file or a saved picture with SSTV on the frequency of the receiver. It goes out with an SDR while \"Send on the air\" is on, or with the transceiver while \"Allow transmitting\" is on. Without both it goes into a recording.",
    ),
    (
        MODE,
        "How the picture is sent. Martin 1 is usual on shortwave in Europe, Scottie 1 in America. PD120 looks better, Robot 36 is the fastest. The receiver recognizes the mode by itself.",
    ),
    (
        WORDS,
        "Written at the top of every picture you send from a file, because your callsign has to be in it. {mycall} is your callsign, {call} that of the other station.",
    ),
    (
        FSK,
        "Sends your callsign as tones for one or two seconds after the picture. Most SSTV programs read them and know from whom the picture is. This app does too: it shows the callsign, writes it into the name of the file and fills it into your answer.",
    ),
    (
        MORSE,
        "Sends DE and your callsign in Morse code before or after the picture, for everybody who listens.",
    ),
    (
        CLOCK,
        "Every sound card runs a little too fast or too slow. Then your pictures lean at the other station. Write here by how many parts per million that of your transceiver is too fast, or with a minus too slow. To find it, send a picture and receive it with your SDR, or on a radio on the internet. Then choose Correct and Take for my sound card.",
    ),
    (
        crate::sstv::FOLDER,
        "Where received pictures are saved. A name without a slash at its beginning is a folder in your pictures. Pictures that are there already stay where they are.",
    ),
];

/// The sound of a picture is made quieter than it may be.
const LOUDER: f32 = 1.8;

pub struct ToSend {
    name: String,
    /// The picture of a file with a number of its own, `None` for the chosen template.
    file: Option<(u64, RgbImage)>,
}

impl ToSend {
    pub fn template(name: &str) -> Self {
        Self {
            name: name.into(),
            file: None,
        }
    }
}

impl Pictures {
    pub fn sends_template(&self) -> bool {
        self.to_send.as_ref().is_some_and(|p| p.file.is_none())
    }
}

/// Before and after a callsign, in seconds.
const PAUSE: f32 = 0.3;
/// The tone of the callsign in Morse code, in Hz.
const PITCH: f32 = 800.0;

/// A callsign in Morse code, as loud as the tones of a picture.
fn in_morse(call: &str, speed: f32) -> Vec<f32> {
    let turn = std::f32::consts::TAU * PITCH / AUDIO_RATE as f32;
    let key = morse::key(&format!("DE {call}"), speed);
    let place = |i: usize| (i % AUDIO_RATE as usize) as f32;
    let tone = key.iter().enumerate();
    tone.map(|(i, key)| 0.5 * key * (place(i) * turn).sin())
        .collect()
}

/// Cuts a picture to the size of a mode and writes something at its top.
fn prepared(picture: &RgbImage, mode: PictureMode, words: &str) -> RgbImage {
    let (width, height) = mode.size();
    let (width, height) = (width as u32, height as u32);
    let mut done = cut(picture, width, height);
    if let Some(letters) = card::lettered(width, height, words) {
        for (under, over) in done.pixels_mut().zip(letters.pixels()) {
            // The colors of the letters are already as strong as they cover.
            let rest = 255 - over.alpha() as u32;
            for (under, over) in under
                .0
                .iter_mut()
                .zip([over.red(), over.green(), over.blue()])
            {
                *under = (u32::from(over) + u32::from(*under) * rest / 255).min(255) as u8;
            }
        }
    }
    done
}

/// Cuts a picture from its middle and makes it this large.
fn cut(picture: &RgbImage, width: u32, height: u32) -> RgbImage {
    let shape = f64::from(width) / f64::from(height);
    let (w, h) = (f64::from(picture.width()), f64::from(picture.height()));
    let part = match w / h > shape {
        true => (h * shape, h),
        false => (w, w / shape),
    };
    let part = (
        part.0.round().max(1.0) as u32,
        part.1.round().max(1.0) as u32,
    );
    let from = (
        picture.width().saturating_sub(part.0) / 2,
        picture.height().saturating_sub(part.1) / 2,
    );
    let cut = image::imageops::crop_imm(picture, from.0, from.1, part.0, part.1).to_image();
    let filter = image::imageops::FilterType::Triangle;
    image::imageops::resize(&cut, width, height, filter)
}

impl Station {
    pub fn sending_mode(&self) -> PictureMode {
        mode_from_label(self.option(MODE)).unwrap_or(PictureMode::Martin1)
    }

    /// Puts this file on the screen to be sent.
    pub fn picture_to_send(&mut self, path: &Path) -> Result<(), String> {
        let file = crate::cards::read_picture(path)?;
        let picture = image::load_from_memory(&file).map_err(|e| e.to_string())?;
        // The tick alone would be the same for two files in a row.
        let last = self.pictures.to_send.as_ref().and_then(|p| p.file.as_ref());
        let number = last.map_or(self.ticks, |f| f.0 + 1);
        self.put_to_send(ToSend {
            name: name(path).to_string(),
            file: Some((number, picture.to_rgb8())),
        })
    }

    pub fn put_to_send(&mut self, to_send: ToSend) -> Result<(), String> {
        if self.is_picture_out() {
            return Err("A picture is being sent already".into());
        }
        self.pictures.to_send = Some(to_send);
        self.pictures.is_send_tab = true;
        Ok(())
    }

    /// The saved picture that is shown.
    pub fn send_open_picture(&mut self) {
        let result = match self.pictures.open.as_ref().map(|o| o.0.clone()) {
            Some(path) => self.picture_to_send(&path),
            None => Err("Click a saved picture first".into()),
        };
        self.or_say(result);
    }

    pub fn drop_picture_to_send(&mut self) {
        self.pictures.to_send = None;
    }

    /// Whether a picture is on its way.
    pub(crate) fn is_picture_out(&self) -> bool {
        self.pictures.sending.is_some() && self.is_outgoing()
    }

    /// What the picture that will be sent is made from now.
    fn wished_picture(&self) -> Option<Wish> {
        if self.edits_template() || self.pictures.sends_template() {
            return Some(self.wished_template());
        }
        let (number, _) = self.pictures.to_send.as_ref()?.file.as_ref()?;
        let words = self.fill_in(self.text(WORDS), "SSTV").unwrap_or_default();
        Some(Wish::File(*number, self.sending_mode(), words))
    }

    /// Makes the picture again if its mode or its words have changed. Runs with every tick.
    pub fn follow_picture_to_send(&mut self, cx: &mut Context<Self>) {
        self.pictures.drop_all(cx);
        if !self.is_outgoing() {
            self.pictures.sending = None;
        }
        // What is on its way stays as it is.
        if self.is_picture_out() {
            return;
        }
        // A few times a second is enough, and the letters that somebody types come together.
        let is_there = self.pictures.drawing.done.is_some();
        if is_there && !self.ticks.is_multiple_of(4) {
            return;
        }
        match self.wished_picture() {
            Some(wish @ Wish::Template(..)) => self.draw_template(wish, cx),
            Some(wish) => {
                let done = self.pictures.drawing.done.as_ref();
                if done.is_none_or(|d| d.0 != wish)
                    && let Some(picture) = self.made(&wish)
                {
                    self.pictures.put_drawing(wish, picture);
                }
            }
            None => {
                let old = self.pictures.drawing.done.take();
                self.pictures.unused.extend(old.map(|d| d.2));
            }
        }
    }

    pub fn name_to_send(&self) -> Option<&str> {
        self.pictures.to_send.as_ref().map(|p| p.name.as_str())
    }

    /// The chosen picture for a mode that is no SSTV mode, cut to this size.
    pub fn picture_for_text(&self, (width, height): (u32, u32)) -> Result<RgbImage, String> {
        let wish = self.wished_picture().ok_or("Choose a picture first")?;
        let picture = match &wish {
            Wish::Template(design, facts, _) => {
                self.template_lacks(design, facts)?;
                self.made(&wish).ok_or("The picture is damaged")?
            }
            Wish::File(..) => {
                let file = self.pictures.to_send.as_ref().and_then(|p| p.file.as_ref());
                file.ok_or("Choose a picture first")?.1.clone()
            }
        };
        Ok(cut(&picture, width, height))
    }

    /// The picture for this wish, made at once.
    fn made(&self, wish: &Wish) -> Option<RgbImage> {
        match wish {
            Wish::File(_, mode, words) => {
                let file = self.pictures.to_send.as_ref()?.file.as_ref()?;
                Some(prepared(&file.1, *mode, words))
            }
            Wish::Template(design, facts, mode) => {
                let (width, height) = mode.size();
                design.picture(facts, width, height).ok()
            }
        }
    }

    /// By how many parts per million the sound card of the transceiver is too fast.
    pub fn sound_card_clock(&self) -> f64 {
        let typed = self.text(CLOCK).trim().replace(',', ".");
        let typed = typed.replace('\u{2212}', "-").parse::<f64>();
        let sane = |ppm: &f64| ppm.is_finite() && ppm.abs() <= MOST;
        typed.ok().filter(sane).unwrap_or(0.0)
    }

    /// The picture with everything that is sent around it.
    fn picture_sound(&self, mode: PictureMode, picture: &RgbImage) -> Result<Vec<f32>, String> {
        // Only the sound card of a transceiver has a clock of its own. An SDR counts by that of its radio.
        let sending = match self.outgoing_way() {
            Way::Radio => Sending::through(self.sound_card_clock()),
            _ => Sending::default(),
        };
        let call = self.text("Callsign").trim();
        let pause = || std::iter::repeat_n(0.0, (PAUSE * AUDIO_RATE as f32) as usize);
        let mut sound = Vec::new();
        if self.option(MORSE) == BEFORE && !call.is_empty() {
            sound.extend(in_morse(call, self.morse_speed()));
            sound.extend(pause());
        }
        let picture = sending.picture(mode, picture.as_raw());
        sound.extend(picture.ok_or("The picture is damaged")?);
        if self.is_on(FSK) {
            sound.extend(sending.call(call));
        }
        if self.option(MORSE) == AFTER && !call.is_empty() {
            sound.extend(pause());
            sound.extend(in_morse(call, self.morse_speed()));
        }
        sound.iter_mut().for_each(|x| *x *= LOUDER);
        Ok(sound)
    }

    /// Sends the picture as it is shown.
    pub fn send_picture(&mut self) -> Result<(), String> {
        let mode = self.sending_mode();
        let wish = self.wished_picture().ok_or("Choose a picture first")?;
        match &wish {
            Wish::Template(design, facts, _) => self.template_lacks(design, facts)?,
            // Says what is missing in the words.
            Wish::File(..) => _ = self.fill_in(self.text(WORDS), "SSTV")?,
        }
        let screen = self.picture_screen();
        let rx = self.receivers.get(self.selected_on(screen));
        let rx = rx.ok_or("Connect a radio first")?;
        if !matches!(rx.mode, Mode::Usb | Mode::Lsb | Mode::Nfm) {
            return Err("Choose USB or LSB to send a picture, or NFM on VHF and UHF".into());
        }
        let picture = match &self.pictures.drawing.done {
            Some((made, picture, _)) if *made == wish => picture.clone(),
            _ => self.made(&wish).ok_or("The picture is damaged")?,
        };
        let sound = self.picture_sound(mode, &picture)?;
        let seconds = sound.len() as f64 / f64::from(AUDIO_RATE);
        let longest = self.longest_test();
        if seconds + 0.5 > longest {
            return Err(format!(
                "A picture in {} takes {seconds:.0} s, but \"{}\" in Settings, Transmit is {longest:.0} s",
                mode.label(),
                crate::transmit::LONGEST
            ));
        }
        self.send_load("SSTV picture".into(), Load::Sound(sound), screen)?;
        self.pictures.put_drawing(wish, picture);
        self.pictures.sending = Some(seconds);
        Ok(())
    }

    pub fn press_send_picture(&mut self) {
        if self.is_picture_out() {
            return self.stop_outgoing();
        }
        let result = self.send_picture();
        self.or_say(result);
    }

    pub fn choose_picture_to_send(&mut self) {
        self.show(Screen::Sstv);
        self.file_wish = Some(FileWish::PictureToSend);
    }

    /// Seconds of the picture that are over.
    fn picture_seconds(&self) -> f64 {
        let over = self.over_state().map(|o| o.seconds);
        let test = self.test_now().map(|t| t.0);
        test.or(over).unwrap_or(0.0)
    }

    /// Whether the part of the screen beside the signal is the one that sends.
    pub fn is_send_tab(&self) -> bool {
        self.pictures.is_send_tab
    }

    /// How much of a picture that is arriving is there, 0 to 1.
    fn arriving(&self) -> Option<f32> {
        let shown = self.received_now()?;
        (!shown.finished).then_some(shown.rows as f32 / shown.height as f32)
    }

    /// Receive and Transmit. Each has the whole place, and says on its tab what goes on while the other one is open.
    pub fn picture_tabs(&self, cx: &mut Context<Self>) -> Div {
        let sends = self.is_send_tab();
        let is_out = self.is_picture_out();
        let arriving = self.arriving().filter(|_| sends);
        let arriving = arriving.map(|part| format!("{:.0} %", part * 100.0));
        let left = is_out.then(|| format!("{:.0} s left", self.picture_seconds_left()));
        let tab = |label: &'static str, sending: bool, state: Option<String>| {
            let on = sends == sending;
            let red = sending && is_out;
            let ink = match (red, on) {
                (true, _) => ON_RED,
                (_, false) => hue().text_soft,
                _ if desk() => hue().accent,
                _ => hue().selected_text,
            };
            let picture = if sending { "picture-out" } else { "picture-in" };
            div()
                .id(label)
                .pressed(on)
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .justify_center()
                .gap(px(tight(8.0)))
                .whitespace_nowrap()
                .cursor_pointer()
                .text_color(rgb(ink))
                .when(desk(), |d| {
                    d.h(px(40.0))
                        .text_size(px(15.0))
                        .border_b_2()
                        .border_color(rgb(if on { ink } else { hue().line }))
                        .child(icon(picture, 19.0, ink))
                })
                .when(!desk(), |d| {
                    d.h(px(tight(38.0))).rounded(px(tight(9.0))).bg(rgb(if on {
                        hue().selected
                    } else {
                        hue().section
                    }))
                })
                .when(red, |d| d.bg(rgb(hue().transmit)))
                .when(on, |d| d.font_weight(BOLD))
                .child(label)
                .children(state)
        };
        let receive = tab("Receive", false, arriving)
            .on_click(Self::act(cx, |s| s.pictures.is_send_tab = false));
        let send =
            tab("Transmit", true, left).on_click(Self::act(cx, |s| s.pictures.is_send_tab = true));
        let tabs = div()
            .flex()
            .flex_1()
            .min_w_0()
            .when(!desk(), |d| {
                d.gap(px(tight(3.0)))
                    .p(px(tight(3.0)))
                    .rounded(px(tight(11.0)))
                    .bg(rgb(hue().section))
            })
            .child(receive)
            .child(send);
        let help = if sends {
            "Send a picture"
        } else {
            "SSTV picture"
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(tight(6.0)))
            .child(tabs)
            .children(self.info(help, cx))
    }

    /// Seconds until the picture is sent, or how long it will take.
    pub(crate) fn picture_seconds_left(&self) -> f64 {
        let is_out = self.is_picture_out();
        let seconds = self.pictures.sending.filter(|_| is_out);
        let seconds = seconds.unwrap_or(self.sending_mode().seconds());
        let done = if is_out { self.picture_seconds() } else { 0.0 };
        (seconds - done).max(0.0)
    }

    /// The picture that will be sent, for the large place of the part that sends.
    pub fn shown_to_send(&self) -> Shown {
        let Some(to_send) = &self.pictures.to_send else {
            let picture = div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .p(px(24.0))
                .text_center()
                .text_color(rgb(hue().text_strong))
                .child("Choose a template or a file.");
            return Shown {
                source: None,
                note: String::new(),
                title: "Nothing to send yet".into(),
                lines: String::new(),
                progress: 0.0,
                picture: picture.into_any_element(),
            };
        };
        // Until a template was drawn for the first time its place is empty.
        let drawn = self.pictures.drawing.done.as_ref();
        let picture = drawn.map_or_else(|| div().into_any_element(), |d| fitted(d.2.clone()));
        let is_out = self.is_picture_out();
        let left = self.picture_seconds_left();
        let whole = self.pictures.sending.filter(|_| is_out).unwrap_or(left);
        Shown {
            source: None,
            note: to_send.name.clone(),
            title: if is_out { "Sending" } else { "To send" }.into(),
            lines: match is_out {
                true => format!("{left:.0} s left"),
                false => format!("{}, {left:.0} s", self.sending_mode().label()),
            },
            progress: (1.0 - left / whole.max(1.0)) as f32,
            picture,
        }
    }

    /// What belongs to the picture that will be sent, and all that can be sent.
    pub fn send_picture_rows(
        &self,
        chip: impl Fn(&'static str, &'static str, bool) -> Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Div {
        let gap = px(tight(10.0));
        let row = || {
            let row = div().flex().flex_none().flex_wrap();
            row.items_center().gap(px(tight(8.0)))
        };
        let all = div().flex().flex_col().flex_none().min_w_0().gap(gap);
        let is_out = self.is_picture_out();
        let state = match self.outgoing_way() {
            Way::Test if !is_out => "Goes into a recording".into(),
            _ => self.outgoing_words(),
        };
        // It has a line of its own where it does not fit, because it says whether this goes on the air.
        let state = dim(state).flex_none().max_w_full().truncate();
        let send = match is_out {
            true => chip("send picture", "Stop", false)
                .bg(rgb(hue().transmit))
                .text_color(rgb(ON_RED)),
            // Lit, but not switched on.
            false => chip("send picture", "Send", false)
                .bg(rgb(hue().selected))
                .text_color(rgb(hue().selected_text)),
        };
        let send = send.on_click(Self::act(cx, Self::press_send_picture));
        if is_out {
            return all.child(row().child(send).child(state));
        }
        let file = chip("choose picture", "Choose a file", false)
            .on_click(Self::act(cx, Self::choose_picture_to_send));
        let Some(to_send) = &self.pictures.to_send else {
            return all
                .child(row().child(file).child(state))
                .child(self.template_row(&chip, cx));
        };
        let close = chip("close picture", "Close", false)
            .on_click(Self::act(cx, Self::drop_picture_to_send));
        let first = row()
            .child(send)
            .child(self.option_chip(MODE, &chip, cx))
            .child(file)
            .child(close)
            .child(state);
        let words =
            (to_send.file.is_some()).then(|| self.field(WORDS, "Your callsign", cx).flex_none());
        let fsk = self.is_on(FSK);
        let ident = row()
            .child(chip("fsk id", "FSK ID", fsk).on_click(Self::act(cx, move |s| s.toggle(FSK))))
            .children(self.info(FSK, cx))
            .child(dim("Morse callsign"))
            .child(self.option_chip(MORSE, &chip, cx))
            .children(self.info(MORSE, cx));
        all.child(first)
            .children(words)
            .child(ident)
            .child(self.template_row(&chip, cx))
    }

    /// For other programs: `file` is a path or the name of a saved picture.
    pub fn send_picture_command(&mut self, file: &str) -> Result<Value, String> {
        self.choose_picture_file(file)?;
        self.send_picture()?;
        Ok(self.picture_sending_state())
    }

    /// `file` is a path or the name of a saved picture.
    pub fn choose_picture_file(&mut self, file: &str) -> Result<(), String> {
        let saved = self.picture_folder()?.join(file);
        let is_saved = !file.contains(['/', '\\']) && saved.is_file();
        self.picture_to_send(if is_saved { &saved } else { Path::new(file) })
    }

    /// The same with a template. `with` is the received picture that stands in it, else the last one.
    pub fn send_template_command(
        &mut self,
        name: &str,
        with: Option<&str>,
    ) -> Result<Value, String> {
        self.answer_picture(with)?;
        self.template_to_send(name)?;
        self.send_picture()?;
        Ok(self.picture_sending_state())
    }

    pub fn picture_sending_state(&self) -> Value {
        json!({
            "picture": self.pictures.to_send.as_ref().map(|p| &p.name),
            "template": self.pictures.sends_template(),
            "mode": self.sending_mode().label(),
            "seconds": self.pictures.sending.unwrap_or(self.sending_mode().seconds()),
            "running": self.is_picture_out(),
            "on_the_air": self.outgoing_way() != Way::Test,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_cut_and_not_stretched() {
        // A circle stays one, whatever the shape of the file was.
        for size in [(900, 300), (300, 900), (320, 256)] {
            let middle = (size.0 as i32 / 2, size.1 as i32 / 2);
            let picture = RgbImage::from_fn(size.0, size.1, |x, y| {
                let (x, y) = (x as i32 - middle.0, y as i32 - middle.1);
                image::Rgb([if x * x + y * y < 100 * 100 { 255 } else { 0 }; 3])
            });
            let done = prepared(&picture, PictureMode::Martin1, "");
            assert_eq!((done.width(), done.height()), (320, 256));
            let is_white = |p: &image::Rgb<u8>| p[0] > 127;
            let wide = (0..320)
                .filter(|x| is_white(done.get_pixel(*x, 128)))
                .count();
            let high = (0..256)
                .filter(|y| is_white(done.get_pixel(160, *y)))
                .count();
            assert!(wide.abs_diff(high) <= 4, "{size:?}: {wide} {high}");
        }
    }

    #[test]
    fn the_callsign_is_written_at_the_top() {
        let gray = RgbImage::from_pixel(320, 256, image::Rgb([128; 3]));
        for words in ["Q1ABC", "CQ CQ CQ de Q1ABC in a very long line of text"] {
            let done = prepared(&gray, PictureMode::Martin1, words);
            let changed: Vec<(u32, u32)> = done
                .enumerate_pixels()
                .filter(|(_, _, p)| p[0] != 128)
                .map(|(x, y, _)| (x, y))
                .collect();
            assert!(changed.len() > 200, "{words}");
            assert!(changed.iter().all(|c| c.1 < 60), "{words}");
            // Nothing is cut off.
            assert!(changed.iter().all(|c| (1..319).contains(&c.0)), "{words}");
            assert!(done.pixels().any(|p| p[0] > 240) && done.pixels().any(|p| p[0] < 20));
        }
    }

    #[test]
    fn the_callsign_in_morse_code_can_be_read() {
        let sound = in_morse("Q0AAA", 20.0);
        let mut decoder = morse::Decoder::new();
        decoder.process(&vec![0.0; 24_000]);
        decoder.process(&sound);
        decoder.process(&vec![0.0; 96_000]);
        let text = decoder.reading().text.clone();
        assert!(text.contains("DE Q0AAA"), "{text}");
        assert!(sound.iter().all(|x| x.abs() <= 0.5));
    }
}
