// SPDX-License-Identifier: MPL-2.0

//! Pictures between the text of MFSK: they are drawn below the text while they come in, and saved beside those of SSTV.

use std::path::PathBuf;

use image::RgbImage;
use perfect_sdr_dsp::AUDIO_RATE;
use perfect_sdr_dsp::digital::{Picture, Sender, can_send_picture};

use super::history::is_own;
use super::kit::*;
use super::*;
use crate::outgoing::Load;
use crate::records::FileWish;
use crate::sstv::{fitted, rendered};

/// How large it is and whether it has colors. Colors take three times as long.
pub const SIZE: &str = "Picture between text";
const SIZES: [(&str, (u32, u32), bool); 4] = [
    ("160 x 120, gray", (160, 120), false),
    ("160 x 120, color", (160, 120), true),
    ("320 x 240, gray", (320, 240), false),
    ("320 x 240, color", (320, 240), true),
];
pub const USUAL: &str = SIZES[1].0;
/// The button that sends it.
pub const SEND: &str = "Send picture between text";

/// Ticks between two drawings of a picture that grows.
const STEP: u64 = 12;
/// Without a new line for so many ticks its signal is gone.
const LOST: u64 = 240;
/// Less than this part of a picture is not saved.
const LEAST: usize = 10;

pub const HELP: &[(&str, &str)] = &[
    (
        SIZE,
        "The size of a picture that is sent in MFSK16, MFSK32 or MFSK64, and whether it has colors. A small one in gray takes 20 seconds, a large one in color four minutes.",
    ),
    (
        SEND,
        "Sends the chosen picture in the same mode as the text, so that the other station sees it without SSTV. Only MFSK16, MFSK32 and MFSK64 have pictures. Those you receive are shown below the text and saved with the SSTV pictures.",
    ),
];

pub fn entries(name: &str) -> Option<Vec<&'static str>> {
    (name == SIZE).then(|| SIZES.map(|s| s.0).to_vec())
}

/// A picture that came in.
pub struct Between {
    picture: Arc<Picture>,
    image: Arc<RenderImage>,
    /// The tick of its last drawing.
    drawn: u64,
    saved: Option<PathBuf>,
}

/// What is received now, and where.
struct Heard {
    id: u64,
    picture: Arc<Picture>,
    hz: f64,
    mode: String,
    call: Option<String>,
}

/// The lines that are there. What is missing stays dark.
fn pixels(picture: &Picture) -> RgbImage {
    let mut done = RgbImage::new(picture.width as u32, picture.height as u32);
    for (y, row) in picture.rows.iter().enumerate().take(picture.height) {
        for (x, point) in row.iter().enumerate().take(picture.width) {
            done.put_pixel(x as u32, y as u32, image::Rgb(*point));
        }
    }
    done
}

impl Station {
    /// The mode in which text is sent now, if it has pictures too.
    fn mode_with_pictures(&self) -> Option<DigitalMode> {
        let mode = DigitalMode::from_label(self.mode_to_send())?;
        can_send_picture(mode).then_some(mode)
    }

    fn pictures_between(&self) -> Vec<Heard> {
        let own = self.text("Callsign").trim().to_uppercase();
        let heard = |id, reading: &DigitalReading, hz, mode: &str| {
            let text = &reading.text.text;
            let calls = words::calls(text).into_iter().rev();
            let mut calls = calls.map(|c| text[c].to_uppercase());
            Some(Heard {
                id,
                picture: reading.text.picture.clone()?,
                hz,
                mode: mode.into(),
                call: calls.find(|c| !is_own(c, &own)),
            })
        };
        if !self.digital.on_own_screen {
            let has_any = self.reads_digital()
                && matches!(self.digital_work(), DigitalWork::Text(m) if can_send_picture(m));
            let reading = self.digital_reading().filter(|_| has_any);
            let hz = self
                .digital_receiver()
                .map_or(0.0, |r| self.on_air(r) + self.digital_offset(r));
            let one = reading.and_then(|(r, _)| heard(0, &r, hz, self.option(MODE)));
            return one.into_iter().collect();
        }
        let rx = self.receivers.get(self.selected_on(Screen::Digital));
        let shift = rx.map_or(0.0, |r| self.on_air(r) - r.frequency);
        let mut all = Vec::new();
        for (number, tab) in self.digital.tabs.all.iter().enumerate() {
            let (mode, _) = self.mode_of_tab(number);
            for (place, channel) in tab.channels.iter().enumerate() {
                let Some(channel) = channel else { continue };
                let hz = self.signal_place(number, place).unwrap_or(0.0) + shift;
                let reading = self.reading_of(channel.id);
                all.extend(reading.and_then(|r| heard(channel.id, r, hz, mode)));
            }
        }
        all
    }

    /// Draws what has come in, and saves what is complete or does not go on. Runs with every tick.
    pub fn follow_pictures_between(&mut self) {
        for new in self.pictures_between() {
            let before = self.digital.between.get(&new.id);
            let (is_same, drawn) = before.map_or((false, 0), |b| {
                (b.picture.number == new.picture.number, b.drawn)
            });
            let has_grown =
                before.is_none_or(|b| b.picture.rows.len() != new.picture.rows.len()) || !is_same;
            let waited = self.ticks.saturating_sub(drawn);
            if has_grown && (!is_same || new.picture.is_whole() || waited >= STEP) {
                // Another one begins before the last was complete.
                if !is_same {
                    self.keep_picture_between(&new);
                }
                let one = Between {
                    image: rendered(pixels(&new.picture)),
                    picture: new.picture.clone(),
                    drawn: self.ticks,
                    saved: None,
                };
                let old = self.digital.between.insert(new.id, one);
                self.pictures.unused.extend(old.map(|o| o.image));
            }
            if new.picture.is_whole() || (!has_grown && waited > LOST) {
                self.keep_picture_between(&new);
            }
        }
    }

    /// Saves the picture that is shown at this place, unless it is saved already or hardly has begun.
    fn keep_picture_between(&mut self, heard: &Heard) {
        let Some(one) = self.digital.between.get(&heard.id) else {
            return;
        };
        let has_enough = one.picture.rows.len() * LEAST >= one.picture.height;
        if one.saved.is_some() || !has_enough {
            return;
        }
        let picture = pixels(&one.picture);
        let result =
            self.save_other_picture(&picture, &heard.mode, heard.hz, heard.call.as_deref());
        let path = match result {
            Ok(path) => {
                self.say("A picture came with the text. It is saved with the SSTV pictures");
                path
            }
            Err(why) => {
                self.say(why);
                // Not again with every tick.
                PathBuf::new()
            }
        };
        if let Some(one) = self.digital.between.get_mut(&heard.id) {
            one.saved = Some(path);
        }
    }

    /// The picture below the text of the chosen place.
    pub(super) fn picture_below_text(&self, id: u64, cx: &mut Context<Self>) -> Option<Div> {
        let one = self.digital.between.get(&id)?;
        let (width, height) = (one.picture.width as f32, one.picture.height as f32);
        let high = wide(150.0);
        let part = one.picture.rows.len() * 100 / one.picture.height.max(1);
        Some(
            div()
                .flex()
                .flex_none()
                .items_end()
                .gap(px(tight(10.0)))
                .p(px(tight(10.0)))
                .child(
                    div()
                        .flex_none()
                        .w(px((high * width / height).min(wide(300.0))))
                        .h(px(high))
                        .child(fitted(one.image.clone())),
                )
                .children((part < 100).then(|| format!("{part} %")))
                .child(
                    small_chip("close picture between", "Close", false)
                        .named("Close the picture")
                        .on_click(Self::act(cx, move |s| s.close_picture_between(id))),
                ),
        )
    }

    pub fn close_picture_between(&mut self, id: u64) {
        let old = self.digital.between.remove(&id);
        self.pictures.unused.extend(old.map(|o| o.image));
    }

    /// Sends the chosen picture in the mode of the text.
    pub fn send_picture_between(&mut self) -> Result<(), String> {
        let mode = self
            .mode_with_pictures()
            .ok_or("Only MFSK16, MFSK32 and MFSK64 have pictures between the text")?;
        let (_, size, is_color) = self.size_between();
        let picture = self.picture_for_text(size)?;
        let points: Vec<[u8; 3]> = picture.pixels().map(|p| p.0).collect();
        let picture =
            Picture::new(size.0 as usize, &points, is_color).ok_or("The picture is damaged")?;
        let (hz, is_mirrored) = self.tone_of_text()?;
        let mut sender = Sender::new(mode, hz, is_mirrored);
        if !sender.push_picture(picture) {
            return Err("The picture is damaged".into());
        }
        sender.finish();
        let sound = sender.take(usize::MAX);
        let seconds = sound.len() as f64 / f64::from(AUDIO_RATE);
        let longest = self.longest_test();
        if seconds + 0.5 > longest {
            return Err(format!(
                "A picture in {} takes {seconds:.0} s, but \"{}\" in Settings, Transmit is {longest:.0} s",
                mode.label(),
                crate::transmit::LONGEST
            ));
        }
        let what = format!("Picture in {}", mode.label());
        self.send_load(what, Load::Sound(sound), self.digital_place())
    }

    fn size_between(&self) -> (&'static str, (u32, u32), bool) {
        let chosen = self.option(SIZE);
        let found = SIZES.into_iter().find(|s| s.0 == chosen);
        found.unwrap_or(SIZES[1])
    }

    /// Whether macros send their pictures between the text now.
    pub fn sends_pictures_between(&self) -> bool {
        self.mode_with_pictures().is_some() && self.reads_digital()
    }

    fn press_picture_between(&mut self) {
        let result = self.send_picture_between();
        self.or_say(result);
    }

    /// The buttons for sending one, in the modes that have it.
    pub fn picture_choices(
        &self,
        chip: &impl Fn(&'static str, &'static str, bool) -> Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        self.mode_with_pictures()?;
        let name = self.name_to_send();
        let choose = chip("picture for text", "Choose a picture", false)
            .on_click(Self::act(cx, |s| {
                s.file_wish = Some(FileWish::PictureToSend)
            }));
        let send = name.is_some().then(|| {
            chip(SEND, "Send picture", false).on_click(Self::act(cx, Self::press_picture_between))
        });
        Some(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(tight(8.0)))
                .child(choose)
                .children(name.map(|n| div().max_w(px(wide(160.0))).truncate().child(raw(n))))
                .child(self.option_chip(SIZE, chip, cx))
                .children(send)
                .children(self.info(SEND, cx)),
        )
    }

    /// For other programs.
    pub(super) fn picture_between_state(&self, id: u64) -> Value {
        let one = self.digital.between.get(&id);
        one.map_or(Value::Null, |one| {
            let file = one.saved.as_ref().filter(|p| p.is_absolute());
            json!({
                "width": one.picture.width,
                "height": one.picture.height,
                "lines": one.picture.rows.len(),
                "is_whole": one.picture.is_whole(),
                "file": file,
            })
        })
    }
}
