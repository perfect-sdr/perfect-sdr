// SPDX-License-Identifier: MPL-2.0

//! Pictures that are sent with SSTV. A file or a saved picture is cut to the size of the mode and the callsign is written
//! into it. It leaves the way all else does, see `outgoing.rs`.

use std::path::Path;
use std::sync::Arc;

use gpui::{App, Context, Div, RenderImage, Stateful, div, px, rgb};
use image::RgbImage;
use perfect_sdr_dsp::sstv::sound;
use perfect_sdr_engine::PictureMode;
use serde_json::{Value, json};

use crate::card;
use crate::outgoing::{Load, Way};
use crate::records::FileWish;
use crate::sstv::{Shown, fitted, mode_from_label, name, rendered};
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;

/// The option for the mode in which pictures are sent, and the text that is written into them.
pub const MODE: &str = "Send pictures in";
pub const WORDS: &str = "Words on pictures";
pub const OPTIONS: [(&str, &str); 1] = [(MODE, "Martin 1")];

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
        "Written at the top of every picture you send, because your callsign has to be in it. {mycall} is your callsign, {call} that of the other station.",
    ),
];

/// The sound of a picture is made quieter than it may be.
const LOUDER: f32 = 1.8;

pub struct ToSend {
    name: String,
    picture: RgbImage,
    /// As it will be sent, with what it was made for.
    ready: Option<(PictureMode, String, RgbImage)>,
    shown: Option<Arc<RenderImage>>,
}

/// Cuts a picture to the size of a mode and writes something at its top.
fn prepared(picture: &RgbImage, mode: PictureMode, words: &str) -> RgbImage {
    let (width, height) = mode.size();
    let (width, height) = (width as u32, height as u32);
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
    let mut done = image::imageops::resize(&cut, width, height, filter);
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

impl Station {
    fn sending_mode(&self) -> PictureMode {
        mode_from_label(self.option(MODE)).unwrap_or(PictureMode::Martin1)
    }

    /// Puts this file on the screen to be sent.
    pub fn picture_to_send(&mut self, path: &Path) -> Result<(), String> {
        let file = crate::cards::read_picture(path)?;
        let picture = image::load_from_memory(&file).map_err(|e| e.to_string())?;
        if self.is_picture_out() {
            return Err("A picture is being sent already".into());
        }
        self.drop_picture_to_send();
        self.pictures.to_send = Some(ToSend {
            name: name(path).to_string(),
            picture: picture.to_rgb8(),
            ready: None,
            shown: None,
        });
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
        let old = self.pictures.to_send.take().and_then(|p| p.shown);
        self.pictures.unused.extend(old);
    }

    /// Whether a picture is on its way.
    fn is_picture_out(&self) -> bool {
        self.pictures.is_sending && self.is_outgoing()
    }

    /// Cuts the picture again if its mode or its words have changed. Runs with every tick.
    pub fn follow_picture_to_send(&mut self, cx: &mut App) {
        for old in self.pictures.unused.drain(..) {
            cx.drop_image(old, None);
        }
        if !self.is_outgoing() {
            self.pictures.is_sending = false;
        }
        let is_drawn = self.pictures.to_send.as_ref().map(|p| p.shown.is_some());
        // What is on its way stays as it is.
        if is_drawn != Some(false) && self.is_picture_out() || is_drawn.is_none() {
            return;
        }
        let mode = self.sending_mode();
        let words = self.fill_in(self.text(WORDS), "SSTV").unwrap_or_default();
        let Some(to_send) = &mut self.pictures.to_send else {
            return;
        };
        let ready = to_send.ready.as_ref();
        if ready.is_some_and(|(m, w, _)| (*m, w) == (mode, &words)) {
            return;
        }
        let picture = prepared(&to_send.picture, mode, &words);
        let old = to_send.shown.replace(rendered(picture.clone()));
        to_send.ready = Some((mode, words, picture));
        if let Some(old) = old {
            cx.drop_image(old, None);
        }
    }

    /// Sends the picture as it is shown.
    pub fn send_picture(&mut self) -> Result<(), String> {
        let mode = self.sending_mode();
        let words = self.fill_in(self.text(WORDS), "SSTV")?;
        let to_send = self.pictures.to_send.as_ref();
        let to_send = to_send.ok_or("Choose a picture first")?;
        let screen = self.picture_screen();
        let rx = self.receivers.get(self.selected_on(screen));
        let rx = rx.ok_or("Connect a radio first")?;
        if !matches!(rx.mode, Mode::Usb | Mode::Lsb | Mode::Nfm) {
            return Err("Choose USB or LSB to send a picture, or NFM on VHF and UHF".into());
        }
        // The header takes about a second.
        let (seconds, longest) = (mode.seconds() + 1.5, self.longest_test());
        if seconds > longest {
            return Err(format!(
                "A picture in {} takes {seconds:.0} s, but \"{}\" in Settings, Transmit is {longest:.0} s",
                mode.label(),
                crate::transmit::LONGEST
            ));
        }
        let picture = match &to_send.ready {
            Some((m, w, picture)) if (*m, w) == (mode, &words) => picture.clone(),
            _ => prepared(&to_send.picture, mode, &words),
        };
        let mut tones = sound(mode, picture.as_raw()).ok_or("The picture is damaged")?;
        tones.iter_mut().for_each(|x| *x *= LOUDER);
        self.send_load("SSTV picture".into(), Load::Sound(tones), screen)?;
        self.pictures.is_sending = true;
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

    /// The picture that will be sent, for the large place of the screen.
    pub fn shown_to_send(&self) -> Option<Shown> {
        let to_send = self.pictures.to_send.as_ref()?;
        if self.picture_screen() != Screen::Sstv {
            return None;
        }
        let picture = to_send.shown.clone()?;
        let mode = self.sending_mode();
        let (is_out, seconds) = (self.is_picture_out(), mode.seconds());
        let done = if is_out { self.picture_seconds() } else { 0.0 };
        let left = (seconds + 1.0 - done).max(0.0);
        Some(Shown {
            note: to_send.name.clone(),
            title: if is_out { "Sending" } else { "To send" }.into(),
            lines: match is_out {
                true => format!("{left:.0} s left"),
                false => format!("{}, {seconds:.0} s", mode.label()),
            },
            progress: (done / seconds).min(1.0) as f32,
            picture: fitted(picture),
        })
    }

    /// The buttons that choose a picture and send it.
    pub fn send_picture_rows(
        &self,
        chip: impl Fn(&'static str, &'static str, bool) -> Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Div {
        let gap = px(tight(8.0));
        let title = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.0))
            .child(div().font_weight(BOLD).child("Send a picture"))
            .children(self.info("Send a picture", cx));
        let row = || div().flex().flex_wrap().items_center().gap(gap);
        let file = chip("choose picture", "Choose a file", false)
            .on_click(Self::act(cx, Self::choose_picture_to_send));
        let all = div().flex().flex_col().flex_none().gap(gap);
        if self.pictures.to_send.is_none() {
            let open = self.pictures.open.is_some().then(|| {
                chip("send open picture", "This picture", false)
                    .on_click(Self::act(cx, Self::send_open_picture))
            });
            return all.child(row().child(title).child(file).children(open));
        }
        let is_out = self.is_picture_out();
        let send = match is_out {
            true => chip("send picture", "Stop", false)
                .bg(rgb(hue().transmit))
                .text_color(rgb(hue().text_strong)),
            // Lit, but not switched on.
            false => chip("send picture", "Send", false)
                .bg(rgb(hue().selected))
                .text_color(rgb(hue().selected_text)),
        };
        let send = send.on_click(Self::act(cx, Self::press_send_picture));
        let state = match self.outgoing_way() {
            _ if is_out => self.outgoing_words(),
            Way::Test => "Goes into a recording".into(),
            _ => self.outgoing_words(),
        };
        all.child(
            row()
                .child(title)
                .child(dim(state).flex_1().whitespace_nowrap()),
        )
        .when(!is_out, |d| {
            d.child(self.field(WORDS, "Your callsign", cx).flex_none())
        })
        .child(
            row()
                .when(!is_out, |d| {
                    d.child(self.option_chip(MODE, &chip, cx)).child(file)
                })
                .child(send)
                .when(!is_out, |d| {
                    d.child(
                        chip("close picture", "Close", false)
                            .on_click(Self::act(cx, Self::drop_picture_to_send)),
                    )
                }),
        )
    }

    /// For other programs: `file` is a path or the name of a saved picture.
    pub fn send_picture_command(&mut self, file: &str) -> Result<Value, String> {
        let saved = crate::sstv::folder()?.join(file);
        let is_saved = !file.contains(['/', '\\']) && saved.is_file();
        self.picture_to_send(if is_saved { &saved } else { Path::new(file) })?;
        self.send_picture()?;
        Ok(self.picture_sending_state())
    }

    pub fn picture_sending_state(&self) -> Value {
        json!({
            "picture": self.pictures.to_send.as_ref().map(|p| &p.name),
            "mode": self.sending_mode().label(),
            "seconds": self.sending_mode().seconds(),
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
}
