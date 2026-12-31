// SPDX-License-Identifier: MPL-2.0

//! Pictures out of a sound file from anywhere: a recording of another program, of a phone or from the internet. No radio
//! is needed for it. The file is read as fast as the computer can, and every picture in it is saved beside the received
//! ones.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{Context, Div, RenderImage, Stateful, div, px, rgb};
use perfect_sdr_engine::{FoundPicture, PictureSearch, SearchEnd};
use serde_json::{Value, json};

use super::{LEAST, Shown, fitted, name, name_of, png, rendered};
use crate::files;
use crate::records::FileWish;
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;
use crate::words::raw;

pub const TITLE: &str = "Pictures from a sound file";
/// The button that opens a file.
pub const OPEN: &str = "Decode sound file";
const STOP: &str = "Stop reading";

pub const HELP: &[(&str, &str)] = &[(
    TITLE,
    "Finds the SSTV pictures in a recording from anywhere: another program, a phone or the internet. WAV, MP3, FLAC, OGG, M4A and others, with any sample rate. No radio is needed. A long file can hold several pictures, and each one is saved beside the received ones. Picture mode is for pictures whose beginning is missing.",
)];

/// The picture that is being read, as far as it is.
struct Growing {
    label: &'static str,
    rows: usize,
    height: usize,
    image: Arc<RenderImage>,
}

/// The file that is read, or the last one.
pub struct FromFile {
    name: String,
    /// `None` when it is over.
    search: Option<PictureSearch>,
    /// Where its pictures were saved, in the order of the file.
    found: Vec<PathBuf>,
    /// Pictures of which too little was there to keep them.
    short: usize,
    error: Option<String>,
    /// Length of the sound.
    seconds: Option<f64>,
    /// 0 to 1.
    progress: f32,
    /// When it began, for the names of the pictures.
    begun: f64,
    growing: Option<Growing>,
}

impl Station {
    /// Starts to look for pictures in this file. Another file that is being read is given up.
    pub fn decode_sound_file(&mut self, path: &Path) -> Result<(), String> {
        let file = path.file_name().unwrap_or_default().to_string_lossy();
        let search = PictureSearch::start(path, self.picture_mode())
            .map_err(|e| format!("Cannot read {file}: {e}"))?;
        self.drop_sound_file();
        self.pictures.from_file = Some(FromFile {
            name: file.into_owned(),
            search: Some(search),
            found: Vec::new(),
            short: 0,
            error: None,
            seconds: None,
            progress: 0.0,
            begun: now(),
            growing: None,
        });
        self.pictures.is_send_tab = false;
        Ok(())
    }

    fn drop_sound_file(&mut self) {
        let old = self.pictures.from_file.take();
        let image = old.and_then(|o| o.growing).map(|g| g.image);
        self.pictures.unused.extend(image);
    }

    pub fn is_reading_sound_file(&self) -> bool {
        let file = self.pictures.from_file.as_ref();
        file.is_some_and(|f| f.search.is_some())
    }

    /// Gives up the file that is being read. The pictures that were found stay.
    pub fn stop_sound_file(&mut self) {
        let Some(file) = self.pictures.from_file.as_mut() else {
            return;
        };
        if file.search.take().is_some() {
            let image = file.growing.take().map(|g| g.image);
            self.pictures.unused.extend(image);
            self.say("Stopped reading the sound file");
        }
    }

    /// Fetches what was found in the file and saves it. Runs with every tick.
    pub(super) fn follow_sound_file(&mut self) {
        let look = self.ticks.is_multiple_of(8);
        let Some(file) = self.pictures.from_file.as_mut() else {
            return;
        };
        let Some(search) = &file.search else {
            return;
        };
        // In this order: the last picture comes before the end.
        let end = search.end();
        let found = search.take();
        file.progress = search.progress();
        let grown = search.growing().filter(|_| look && end.is_none());
        let mut old = Vec::new();
        if let Some(new) = grown.filter(|n| file.growing.as_ref().is_none_or(|g| g.rows != n.rows))
            && let Some(image) =
                image::RgbImage::from_raw(new.width as u32, new.height as u32, new.pixels.to_vec())
        {
            let new = Growing {
                label: new.mode.label(),
                rows: new.rows,
                height: new.height,
                image: rendered(image),
            };
            old.extend(file.growing.replace(new).map(|g| g.image));
        }
        if end.is_some() || !found.is_empty() {
            old.extend(file.growing.take().map(|g| g.image));
        }
        if end.is_some() {
            file.search = None;
        }
        self.pictures.unused.extend(old);
        for picture in found {
            if let Err(e) = self.keep_found(picture) {
                self.complain("pictures", format!("The picture was not saved: {e}"));
            }
        }
        let Some(end) = end else {
            return;
        };
        let Some(file) = self.pictures.from_file.as_mut() else {
            return;
        };
        let name = raw(&file.name);
        match end {
            SearchEnd::Done(seconds) => {
                file.seconds = Some(seconds);
                let last = file.found.last().cloned();
                let said = match file.found.len() {
                    0 => format!("No picture found in {name}"),
                    1 => format!("1 picture found in {name}"),
                    n => format!("{n} pictures found in {name}"),
                };
                if last.is_some() {
                    self.pictures.wanted = Some(last);
                }
                self.tell(Ok(said));
            }
            SearchEnd::Failed(e) => {
                let said = format!("Cannot read {name}: {e}");
                file.error = Some(e);
                self.tell(Err(said));
            }
        }
    }

    /// Saves a picture of the file beside the received ones.
    fn keep_found(&mut self, found: FoundPicture) -> Result<(), String> {
        let folder = self.picture_folder()?;
        let Some(file) = self.pictures.from_file.as_mut() else {
            return Ok(());
        };
        let picture = &found.picture;
        if (picture.rows as f32) < LEAST * picture.height as f32 {
            file.short += 1;
            return Ok(());
        }
        let told = |e: std::io::Error| format!("{}: {e}", folder.display());
        std::fs::create_dir_all(&folder).map_err(told)?;
        // One second later each, so that they stay in the order of the file.
        let time = file.begun + (file.found.len() + file.short) as f64;
        let label = picture.mode.label();
        let name = name_of(time, 0.0, label, found.call.as_deref());
        let path = files::free(&folder, &name, "png");
        std::fs::write(&path, png(picture)?).map_err(told)?;
        file.found.push(path);
        self.pictures.changed = true;
        Ok(())
    }

    /// What the screen shows while a file is read.
    pub(super) fn shown_sound_file(&self) -> Option<Shown> {
        let file = self.pictures.from_file.as_ref()?;
        file.search.as_ref()?;
        let so_far = match file.found.len() {
            0 => "No picture found so far".to_string(),
            1 => "1 picture found so far".into(),
            n => format!("{n} pictures found so far"),
        };
        let note = match &file.growing {
            Some(g) => format!("{}, {so_far}", g.label),
            None => so_far,
        };
        let (lines, picture) = match &file.growing {
            Some(g) => (
                format!("Line {} of {}", g.rows, g.height),
                fitted(g.image.clone()),
            ),
            None => {
                let words = div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .p(px(24.0))
                    .text_center()
                    .text_color(rgb(hue().text_strong))
                    .child("Looking for pictures in the sound");
                (String::new(), words.into_any_element())
            }
        };
        Some(Shown {
            source: Some("Sound file"),
            note,
            title: format!("Reading {}", raw(&file.name)),
            lines,
            progress: file.progress,
            picture,
        })
    }

    /// The button that opens a sound file, or ends reading one.
    pub fn sound_file_button(
        &self,
        chip: &impl Fn(&'static str, &'static str, bool) -> Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let reading = self.is_reading_sound_file();
        let label = if reading { STOP } else { OPEN };
        chip("sound file", label, reading).on_click(Self::act(cx, move |s| match reading {
            true => s.stop_sound_file(),
            false => s.file_wish = Some(FileWish::PictureSound),
        }))
    }

    /// The file that is read or was read last, for other programs.
    pub fn sound_file_state(&self) -> Value {
        let Some(file) = &self.pictures.from_file else {
            return Value::Null;
        };
        json!({
            "file": file.name,
            "reading": file.search.is_some(),
            "read_percent": (file.progress * 100.0).round(),
            "sound_seconds": file.seconds,
            "pictures": file.found.iter().map(|p| name(p)).collect::<Vec<_>>(),
            "too_short_to_keep": file.short,
            "error": file.error,
        })
    }

    /// A path starts to read that file, `stop` ends it, `state` only tells.
    pub fn sound_file_command(&mut self, wanted: &str) -> Result<Value, String> {
        match wanted {
            "state" => {}
            "stop" => self.stop_sound_file(),
            path => self.decode_sound_file(Path::new(path))?,
        }
        Ok(json!({"sound_file": self.sound_file_state()}))
    }
}
