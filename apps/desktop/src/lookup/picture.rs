// SPDX-License-Identifier: MPL-2.0

//! Pictures of stations. They stand on servers of anybody, so they are only loaded if the person wants them.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use gpui::RenderImage;
use image::Frame;

use super::ask::fetch_bytes;
use crate::station::Station;

/// Loads the picture of everybody who is looked up.
pub const ALWAYS: &str = "Pictures of stations";

const PATIENT: Duration = Duration::from_secs(20);
/// In bytes. The usual ones have less than one million.
const LARGEST: u64 = 10_000_000;
/// The longer side in pixels. More than the card has.
const SIDE: u32 = 900;
/// So many are kept until the app is closed.
const KEPT: usize = 24;

pub enum Picture {
    Loading(Receiver<Option<Arc<RenderImage>>>),
    /// With its width for a height of 1.
    Here(Arc<RenderImage>, f32),
    Failed,
}

/// Reads a picture and makes it small enough to be kept.
fn read(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes));
    let mut limits = image::Limits::default();
    // A small file can claim to be a huge picture.
    (limits.max_image_width, limits.max_image_height) = (Some(12_000), Some(12_000));
    limits.max_alloc = Some(256 << 20);
    reader.limits(limits);
    let image = reader.with_guessed_format().ok()?.decode().ok()?;
    let image = match image.width().max(image.height()) > SIDE {
        true => image.thumbnail(SIDE, SIDE),
        false => image,
    };
    let mut image = image.to_rgba8();
    // The other way around, as the window wants it.
    image.pixels_mut().for_each(|p| p.0.swap(0, 2));
    Some(Arc::new(RenderImage::new(vec![Frame::new(image)])))
}

impl Station {
    /// Loads the picture of the person who is shown.
    pub fn load_station_picture(&mut self) {
        let shown = self.lookup.shown.clone().unwrap_or_default();
        let person = self.facts_of(&shown).person;
        let Some(url) = person.map(|p| p.picture.clone()).filter(|p| !p.is_empty()) else {
            return;
        };
        self.lookup.pictures.retain(|p| p.0 != url);
        if self.lookup.pictures.len() >= KEPT {
            self.lookup.pictures.remove(0);
        }
        let (sender, picture) = channel();
        let address = url.clone();
        std::thread::spawn(move || {
            let answer = fetch_bytes(&address, None, PATIENT, LARGEST);
            let bytes = answer.ok().filter(|a| a.0 == 200).map(|a| a.1);
            let _ = sender.send(bytes.and_then(|b| read(&b)));
        });
        let new = Picture::Loading(picture);
        self.lookup.pictures.push((url, new));
    }

    pub fn station_picture(&self, url: &str) -> Option<&Picture> {
        let mut all = self.lookup.pictures.iter();
        all.find(|p| p.0 == url).map(|p| &p.1)
    }

    pub(super) fn follow_station_pictures(&mut self) -> bool {
        let mut changed = false;
        for (_, picture) in &mut self.lookup.pictures {
            let Picture::Loading(waits) = picture else {
                continue;
            };
            let image = match waits.try_recv() {
                Err(TryRecvError::Empty) => continue,
                Err(TryRecvError::Disconnected) => None,
                Ok(image) => image,
            };
            changed = true;
            *picture = match image {
                Some(image) => {
                    let size = image.size(0);
                    let wide = size.width.0 as f32 / size.height.0.max(1) as f32;
                    Picture::Here(image, wide)
                }
                None => Picture::Failed,
            };
        }
        if self.is_on(ALWAYS)
            && let Some(call) = self.lookup.shown.clone()
            && let Some(found) = self.found_person(&call)
            && !found.person.picture.is_empty()
            && self.station_picture(&found.person.picture).is_none()
        {
            self.load_station_picture();
            changed = true;
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_large_pictures_small() {
        let mut file = std::io::Cursor::new(Vec::new());
        let large = image::RgbImage::from_pixel(1800, 900, image::Rgb([255, 0, 10]));
        large.write_to(&mut file, image::ImageFormat::Jpeg).unwrap();
        let picture = read(file.get_ref()).unwrap();
        let size = picture.size(0);
        assert_eq!((size.width.0, size.height.0), (900, 450));
        assert!(read(b"<html>").is_none());
    }
}
