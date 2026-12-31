// SPDX-License-Identifier: MPL-2.0

//! A received picture that somebody corrects: put straight, moved, read again in another mode, lighter or stronger. As
//! long as the signal is still there it is read again; else the picture itself is moved.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{Context, Div, RenderImage, Stateful, div, px};
use image::RgbImage;
use perfect_sdr_dsp::sstv::{lit, moved};
use perfect_sdr_engine::{ByHand, Picture, PictureMode, PicturePast};
use serde_json::{Value, json};

use super::{Shown, fitted, mode_from_label, name, read, rendered};
use crate::sstv_send::CLOCK;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;

pub const TITLE: &str = "Correct a picture";
const TAKE: &str = "Correction from this picture";

pub const HELP: &[(&str, &str)] = &[
    (
        TITLE,
        "For a picture that leans or whose edge is in the middle. The signal of the last ten minutes is kept, so a newer picture can be read again, also in another mode. An older one is moved as it is. What you save is a new file, the first one stays.",
    ),
    (
        "Slant",
        "How many points further to the right the last line goes than the first one.",
    ),
    (
        "Straighten by itself",
        "Finds the lines by the pulses between them, as the app does while it receives. Switch it off if noise led it to the wrong place, and use Slant and Shift instead.",
    ),
    (
        TAKE,
        "Only for a picture that you sent yourself with the sound card of your transceiver and received with your SDR, or with one on the internet. Its slant then shows how wrong the clock of that sound card is, and this keeps it as Sound card correction. Send another picture to check it: its slant should be near 0.",
    ),
];

/// What was set by hand.
#[derive(Clone, Copy, PartialEq)]
pub struct Wanted {
    mode: Option<PictureMode>,
    straight: bool,
    hand: ByHand,
    brightness: f32,
    contrast: f32,
}

impl Default for Wanted {
    fn default() -> Self {
        Self {
            mode: None,
            straight: true,
            hand: ByHand::default(),
            brightness: 0.0,
            contrast: 0.0,
        }
    }
}

/// What a corrected picture is made from.
#[derive(Clone)]
struct Basis {
    file: RgbImage,
    /// The signal it came from, if that is still there.
    kept: Option<(PicturePast, Picture)>,
}

impl Basis {
    fn make(&self, wanted: Wanted) -> RgbImage {
        let plain = Wanted {
            brightness: 0.0,
            contrast: 0.0,
            ..wanted
        } == Wanted::default();
        let again = self
            .kept
            .as_ref()
            .filter(|_| !plain)
            .and_then(|(past, picture)| {
                let mode = wanted.mode.unwrap_or(picture.mode);
                let new = past.read(picture, mode, wanted.straight, wanted.hand)?;
                RgbImage::from_raw(new.width as u32, new.height as u32, new.pixels.to_vec())
            });
        let mut picture = again.unwrap_or_else(|| match plain {
            true => self.file.clone(),
            false => {
                let pixels = moved(self.file.as_raw(), self.file.width() as usize, wanted.hand);
                RgbImage::from_raw(self.file.width(), self.file.height(), pixels)
                    .expect("as many as before")
            }
        });
        lit(&mut picture, wanted.brightness, wanted.contrast);
        picture
    }

    /// How much too fast the clock of the sender runs in the picture as it stands there, in parts per million.
    fn clock(&self, wanted: Wanted) -> Option<f64> {
        let (_, picture) = self.kept.as_ref()?;
        let mode = wanted.mode.unwrap_or(picture.mode);
        if !picture.from_start || picture.rows < picture.height * 3 / 4 {
            return None;
        }
        let found = if wanted.straight {
            f64::from(picture.slant)
        } else {
            0.0
        };
        Some(f64::from(wanted.hand.slant) * mode.ppm_per_point() - found)
    }
}

/// A picture on the bench.
pub struct Bench {
    pub path: PathBuf,
    source: Basis,
    wanted: Wanted,
    /// What it was made with, and the result.
    done: Option<(Wanted, RgbImage, Arc<RenderImage>)>,
    is_busy: bool,
}

impl Station {
    /// Takes the picture that is shown to correct it: an open one, or the one that was received last.
    pub fn correct_picture(&mut self) -> Result<(), String> {
        if self.pictures.bench.is_some() {
            return Ok(());
        }
        let path = self.picture_to_share()?;
        self.correct_file(&path)
    }

    fn correct_file(&mut self, path: &Path) -> Result<(), String> {
        let file = read(path)?;
        let taken = self.pictures.taken.iter().rev().find(|t| t.0 == path);
        let kept = taken.and_then(|(_, device, picture)| {
            let Source::Live { engine, .. } = &self.radio(*device)?.source else {
                return None;
            };
            let past = engine.picture_past();
            past.has(picture).then(|| (past, picture.clone()))
        });
        self.leave_bench();
        self.pictures.is_send_tab = false;
        self.pictures.bench = Some(Bench {
            path: path.to_path_buf(),
            source: Basis { file, kept },
            wanted: Wanted::default(),
            done: None,
            is_busy: false,
        });
        Ok(())
    }

    pub fn leave_bench(&mut self) {
        let done = self.pictures.bench.take().and_then(|b| b.done);
        self.pictures.unused.extend(done.map(|d| d.2));
    }

    /// Makes the picture again after a change, beside the window. Runs with every tick.
    pub fn follow_bench(&mut self, cx: &mut Context<Self>) {
        let Some(bench) = &mut self.pictures.bench else {
            return;
        };
        let wanted = bench.wanted;
        if bench.is_busy || bench.done.as_ref().is_some_and(|d| d.0 == wanted) {
            return;
        }
        bench.is_busy = true;
        let (source, path) = (bench.source.clone(), bench.path.clone());
        let work = cx
            .background_executor()
            .spawn(async move { source.make(wanted) });
        cx.spawn(async move |this, cx| {
            let picture = work.await;
            let _ = this.update(cx, |this, cx| {
                let bench = this.pictures.bench.as_mut();
                if let Some(bench) = bench.filter(|b| b.path == path) {
                    bench.is_busy = false;
                    let shown = rendered(picture.clone());
                    let old = bench.done.replace((wanted, picture, shown));
                    this.pictures.unused.extend(old.map(|d| d.2));
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn change_bench(&mut self, change: impl FnOnce(&mut Wanted)) {
        if let Some(bench) = &mut self.pictures.bench {
            change(&mut bench.wanted);
        }
    }

    /// Writes the corrected picture beside the first one, and opens it.
    pub fn save_bench(&mut self) -> Result<PathBuf, String> {
        let bench = self
            .pictures
            .bench
            .as_ref()
            .ok_or("There is no picture yet")?;
        let picture = match &bench.done {
            Some((wanted, picture, _)) if *wanted == bench.wanted => picture.clone(),
            _ => bench.source.make(bench.wanted),
        };
        let stem = bench.path.file_stem().and_then(|s| s.to_str());
        let stem = stem.unwrap_or("picture").trim_end_matches(" corrected");
        let folder = self.picture_folder()?;
        std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        let path = crate::files::free(&folder, &format!("{stem} corrected"), "png");
        picture
            .save(&path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        self.pictures.look_again();
        self.leave_bench();
        self.pictures.wanted = Some(Some(path.clone()));
        Ok(path)
    }

    fn press_save_bench(&mut self) {
        let result = self.save_bench();
        self.say(match result {
            Ok(path) => format!("Picture saved: {}", name(&path)),
            Err(e) => e,
        });
    }

    /// Keeps the slant of an own picture as the error of the sound card that sent it.
    fn take_clock(&mut self) -> Result<f64, String> {
        let bench = self
            .pictures
            .bench
            .as_ref()
            .ok_or("There is no picture yet")?;
        let found = bench.source.clock(bench.wanted);
        let found =
            found.ok_or("This needs a whole picture that was received a few minutes ago")?;
        // It was sent with the correction of that time.
        let ppm = (self.sound_card_clock() + found).round();
        if ppm.abs() > crate::sstv_send::MOST {
            return Err("This picture leans too much for the clock of a sound card".into());
        }
        self.texts.insert(CLOCK, format!("{ppm:.0}"));
        self.unsaved = true;
        Ok(ppm)
    }

    pub(super) fn shown_bench(&self) -> Option<Shown> {
        let bench = self.pictures.bench.as_ref()?;
        let picture = match &bench.done {
            Some(done) => fitted(done.2.clone()),
            None => div().into_any_element(),
        };
        let note = match bench.source.kept {
            Some(_) => "The signal is still there and is read again",
            None => "The signal is gone, so the picture itself is moved",
        };
        Some(Shown {
            source: Some("Correcting"),
            note: note.into(),
            title: "Correcting".into(),
            lines: String::new(),
            progress: 1.0,
            picture,
        })
    }

    /// What can be done with the received picture that is shown.
    pub fn received_deeds(
        &self,
        chip: &impl Fn(&'static str, &'static str, bool) -> Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let is_open = self.pictures.open.is_some();
        if self.is_correcting() {
            return None;
        }
        let has_picture = (is_open || self.has_finished_picture()) && !self.is_reading_sound_file();
        let correct = has_picture.then(|| {
            chip("correct picture", "Correct", false).on_click(Self::act(cx, |s| {
                let result = s.correct_picture();
                s.or_say(result);
            }))
        });
        let about = self.info(TITLE, cx).filter(|_| has_picture);
        let send = (is_open && has_picture).then(|| {
            chip("send open picture", "Send this picture", false)
                .on_click(Self::act(cx, Self::send_open_picture))
        });
        // The desktop places the file picker next to the radio above the preview.
        if desk() && !has_picture {
            return None;
        }
        let row = div().flex().flex_none().flex_wrap().items_center();
        Some(
            row.gap(px(tight(8.0)))
                .children(correct)
                .children(about)
                .children(send)
                .when(!desk(), |d| {
                    d.child(self.sound_file_button(chip, cx))
                        .children(self.info(super::from_file::TITLE, cx))
                }),
        )
    }

    /// The controls for the picture on the bench.
    pub fn bench_rows(
        &self,
        chip: &impl Fn(&'static str, &'static str, bool) -> Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let bench = self.pictures.bench.as_ref()?;
        let gap = px(tight(8.0));
        let row = || div().flex().flex_wrap().items_center().gap(gap);
        let all = || div().flex().flex_col().flex_none().gap(gap);
        let title = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.0))
            .child(div().font_weight(BOLD).child(TITLE))
            .children(self.info(TITLE, cx));
        let wanted = bench.wanted;
        // Two sizes of steps: the small one is a point of the picture.
        let steps = |[key, much_less, less, more, much_more]: [&'static str; 5],
                     value: String,
                     change: fn(&mut Wanted, f32),
                     large: f32,
                     cx: &mut Context<Self>| {
            let mut step = |id: &'static str, sign: &'static str, by: f32| {
                chip(id, sign, false)
                    .named(id)
                    .on_click(Self::act(cx, move |s| s.change_bench(|w| change(w, by))))
            };
            let less = [
                step(much_less, "\u{2212}\u{2212}", -large),
                step(less, "\u{2212}", -1.0),
            ];
            let more = [step(more, "+", 1.0), step(much_more, "++", large)];
            let label = div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .w(px(tight(92.0)))
                .child(key);
            let value = div().w(px(tight(44.0))).text_center().child(value);
            div()
                .flex()
                .items_center()
                .gap(px(tight(6.0)))
                .child(label)
                .children(less)
                .child(value)
                .children(more)
        };
        let whole = |x: f32| format!("{x:.0}");
        let lines = [
            steps(
                [
                    "Shift",
                    "Shift, far to the left",
                    "Shift, to the left",
                    "Shift, to the right",
                    "Shift, far to the right",
                ],
                whole(wanted.hand.shift),
                |w, by| w.hand.shift = (w.hand.shift + by).clamp(-800.0, 800.0),
                20.0,
                cx,
            ),
            steps(
                [
                    "Slant",
                    "Slant, far to the left",
                    "Slant, to the left",
                    "Slant, to the right",
                    "Slant, far to the right",
                ],
                whole(wanted.hand.slant),
                |w, by| w.hand.slant = (w.hand.slant + by).clamp(-800.0, 800.0),
                20.0,
                cx,
            ),
            steps(
                [
                    "Brightness",
                    "Brightness, much less",
                    "Brightness, less",
                    "Brightness, more",
                    "Brightness, much more",
                ],
                whole(wanted.brightness),
                |w, by| w.brightness = (w.brightness + 5.0 * by).clamp(-100.0, 100.0),
                4.0,
                cx,
            ),
            steps(
                [
                    "Contrast",
                    "Contrast, much less",
                    "Contrast, less",
                    "Contrast, more",
                    "Contrast, much more",
                ],
                whole(wanted.contrast),
                |w, by| w.contrast = (w.contrast + 5.0 * by).clamp(-100.0, 100.0),
                4.0,
                cx,
            ),
        ];
        let kept = bench.source.kept.as_ref();
        let modes = kept.map(|(_, picture)| {
            let used = wanted.mode.unwrap_or(picture.mode);
            row()
                .child(dim("Read again as"))
                .children(PictureMode::ALL.map(|mode| {
                    chip(mode.label(), mode.label(), mode == used)
                        .on_click(Self::act(cx, move |s| {
                            s.change_bench(|w| w.mode = Some(mode))
                        }))
                }))
        });
        let straight = kept.map(|_| {
            row()
                .child(
                    chip("straighten", "Straighten by itself", wanted.straight).on_click(
                        Self::act(cx, |s| s.change_bench(|w| w.straight = !w.straight)),
                    ),
                )
                .children(self.info("Straighten by itself", cx))
        });
        let clock = bench.source.clock(wanted).map(|ppm| {
            row()
                .child(dim(format!("Clock of the sender: {ppm:+.0} ppm")))
                .child(
                    chip("take clock", "Take for my sound card", false).on_click(Self::act(
                        cx,
                        |s| {
                            let result = s.take_clock();
                            s.say(match result {
                                Ok(ppm) => format!("Sound card correction is {ppm:.0} ppm now"),
                                Err(e) => e,
                            });
                        },
                    )),
                )
                .children(self.info(TAKE, cx))
        });
        let buttons = row()
            .child(
                chip("save corrected", "Save", false)
                    .bg(gpui::rgb(hue().selected))
                    .text_color(gpui::rgb(hue().selected_text))
                    .on_click(Self::act(cx, Self::press_save_bench)),
            )
            .child(
                chip("reset corrected", "Reset", false).on_click(Self::act(cx, |s| {
                    s.change_bench(|w| *w = Wanted::default())
                })),
            )
            .child(chip("leave bench", "Close", false).on_click(Self::act(cx, Self::leave_bench)));
        Some(
            all()
                .child(title)
                .children(lines)
                .children(straight)
                .children(modes)
                .children(clock)
                .child(buttons),
        )
    }

    /// For other programs: corrects a saved picture, or the last one, and saves it as another file.
    pub fn correct_command(
        &mut self,
        picture: Option<&str>,
        given: &Value,
    ) -> Result<Value, String> {
        let path = match picture.filter(|p| *p != "current") {
            Some(picture) => self.saved_picture(picture)?,
            None => self.picture_to_share()?,
        };
        let values = given.as_object().ok_or("correct must be an object")?;
        let known = [
            "mode",
            "straighten",
            "shift",
            "slant",
            "brightness",
            "contrast",
        ];
        if let Some(wrong) = values.keys().find(|k| !known.contains(&k.as_str())) {
            return Err(format!(
                "There is no \"{wrong}\" here. Possible: {}",
                known.join(", ")
            ));
        }
        let number = |key: &str, most: f64| match values.get(key) {
            None => Ok(0.0),
            Some(value) => value
                .as_f64()
                .filter(|v| v.abs() <= most)
                .map(|v| v as f32)
                .ok_or(format!("{key} must be a number from -{most} to {most}")),
        };
        let mode = match values.get("mode").and_then(Value::as_str) {
            Some(label) => {
                Some(mode_from_label(label).ok_or(format!("There is no mode \"{label}\""))?)
            }
            None => None,
        };
        let wanted = Wanted {
            mode,
            straight: values
                .get("straighten")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            hand: ByHand {
                shift: number("shift", 800.0)?,
                slant: number("slant", 800.0)?,
            },
            brightness: number("brightness", 100.0)?,
            contrast: number("contrast", 100.0)?,
        };
        self.correct_file(&path)?;
        self.change_bench(|w| *w = wanted);
        let bench = self.pictures.bench.as_ref();
        let (again, clock) = bench.map_or((false, None), |b| {
            (b.source.kept.is_some(), b.source.clock(wanted))
        });
        if mode.is_some() && !again {
            self.leave_bench();
            return Err(
                "The signal of this picture is gone, so it cannot be read in another mode".into(),
            );
        }
        let path = self.save_bench()?;
        Ok(json!({"file": path, "read_again": again, "sender_clock_ppm": clock.map(f64::round)}))
    }
}

#[cfg(test)]
mod tests {
    use perfect_sdr_dsp::sstv::{Decoder, Sending, test_signal};

    use super::*;

    fn received(sending: Sending) -> Basis {
        received_in(PictureMode::Robot36, sending)
    }

    fn received_in(mode: PictureMode, sending: Sending) -> Basis {
        let (width, height) = mode.size();
        let mut sound = sending.picture(mode, &test_signal::picture(mode)).unwrap();
        sound.extend(vec![0.0; 48_000 * 2]);
        let mut decoder = Decoder::new();
        let mut got: Vec<_> = sound
            .chunks(4_800)
            .flat_map(|p| decoder.process(p))
            .collect();
        let picture = got.pop().unwrap();
        let file =
            RgbImage::from_raw(width as u32, height as u32, picture.pixels.to_vec()).unwrap();
        Basis {
            file,
            kept: Some((decoder.past().clone(), picture)),
        }
    }

    fn difference(a: &RgbImage, b: &RgbImage) -> f32 {
        let sum: u64 = (a.iter().zip(b.iter()))
            .map(|(a, b)| u64::from(a.abs_diff(*b)))
            .sum();
        sum as f32 / a.len() as f32
    }

    #[test]
    fn what_is_not_changed_stays() {
        let source = received(Sending::default());
        assert_eq!(source.make(Wanted::default()), source.file);
        let gone = Basis {
            kept: None,
            ..source.clone()
        };
        assert_eq!(gone.make(Wanted::default()), source.file);
    }

    #[test]
    fn a_shift_is_the_same_with_and_without_the_signal() {
        // In the Robot modes the colors are sent faster than the light, so a shift moves them further.
        let source = received_in(PictureMode::Martin1, Sending::default());
        let gone = Basis {
            kept: None,
            ..source.clone()
        };
        let hand = ByHand {
            shift: 12.0,
            slant: 0.0,
        };
        let wanted = Wanted {
            hand,
            ..Wanted::default()
        };
        let (a, b) = (source.make(wanted), gone.make(wanted));
        assert!(difference(&a, &source.file) > 10.0);
        assert!(difference(&a, &b) < 6.0, "{}", difference(&a, &b));
        let other = Wanted {
            mode: Some(PictureMode::Martin2),
            ..Wanted::default()
        };
        assert_eq!(source.make(other).dimensions(), (320, 256));
    }

    /// Whoever takes the slant of an own picture as correction sends straight ones from then on.
    #[test]
    fn the_clock_of_the_own_sound_card_is_found() {
        // A card that is too fast by 300 ppm plays a picture as somebody else hears it who counts right.
        let card = |ppm: f64| Sending {
            clock: ppm * 1e-6,
            offset: 0.0,
        };
        let found = received(card(300.0)).clock(Wanted::default()).unwrap();
        assert!((found - 300.0).abs() < 25.0, "{found}");
        let rest = Sending::through(found).clock + 300e-6;
        assert!(rest.abs() < 25e-6, "{rest}");
        // Without the pulses the slant that was set by hand says the same.
        let points = 300.0 / PictureMode::Robot36.ppm_per_point();
        let hand = ByHand {
            shift: 0.0,
            slant: points as f32,
        };
        let wanted = Wanted {
            straight: false,
            hand,
            ..Wanted::default()
        };
        let source = received(card(300.0));
        assert!((source.clock(wanted).unwrap() - 300.0).abs() < 1.0);
        let straight = received(Sending::default());
        let left = difference(&source.make(wanted), &straight.file);
        assert!(left < 4.0, "{left}");
    }
}
