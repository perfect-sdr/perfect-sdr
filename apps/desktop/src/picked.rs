// SPDX-License-Identifier: MPL-2.0

//! Files that the person chooses for band layouts and memories, to read them or to write them.

use std::io::Read;
use std::path::Path;

use crate::files;
use crate::station::*;
use crate::words::raw;

/// A file to be read.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Picked {
    BandLayout,
    /// What is heard outside of the bands.
    BandSound,
    Memories,
    /// The own keys, see `keys.rs`.
    Keys,
}

/// A file to be written.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Saved {
    BandLayout,
    /// All that is known, for this app.
    Memories,
    /// For a table.
    MemoriesCsv,
    /// For CHIRP.
    MemoriesChirp,
    /// The own keys.
    Keys,
}

/// More is no list that somebody made.
const LARGEST: u64 = 20 << 20;

/// The text of a file from any program: UTF-8, UTF-16 as Windows likes it, or the older letters of Western Europe.
pub fn text_of(path: &Path) -> Result<String, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let cannot = |e: std::io::Error| format!("Cannot read {}: {e}", raw(&name));
    let file = std::fs::File::open(path).map_err(cannot)?;
    let mut bytes = Vec::new();
    file.take(LARGEST + 1)
        .read_to_end(&mut bytes)
        .map_err(cannot)?;
    if bytes.len() as u64 > LARGEST {
        return Err(format!("{} is too large", raw(&name)));
    }
    Ok(decode(&bytes))
}

pub fn decode(bytes: &[u8]) -> String {
    let wide = |order: fn([u8; 2]) -> u16, rest: &[u8]| {
        let units: Vec<u16> = rest.chunks_exact(2).map(|p| order([p[0], p[1]])).collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xff, 0xfe, rest @ ..] => wide(u16::from_le_bytes, rest),
        [0xfe, 0xff, rest @ ..] => wide(u16::from_be_bytes, rest),
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        // Without a mark, but with a zero behind each letter.
        [_, 0, _, 0, ..] => wide(u16::from_le_bytes, bytes),
        _ => match std::str::from_utf8(bytes) {
            Ok(text) => text.into(),
            Err(_) => bytes.iter().map(|b| char::from(*b)).collect(),
        },
    }
}

impl Station {
    /// Reads a file that was chosen.
    pub fn read_picked(&mut self, what: Picked, path: &Path) {
        let result = match what {
            Picked::BandLayout => self.read_band_layout(path),
            Picked::BandSound => self.use_outside_sound(path),
            Picked::Memories => self.read_memories(path),
            Picked::Keys => self.load_keys(path),
        };
        self.tell(result);
    }

    /// The name that is suggested for a file.
    pub fn saved_name(&self, what: Saved) -> String {
        let day = date_at(now());
        match what {
            Saved::BandLayout => format!("{}.txt", files::clean(&self.band_layout().name)),
            Saved::Memories => format!("Memories {day}.json"),
            Saved::MemoriesCsv => format!("Memories {day}.csv"),
            Saved::MemoriesChirp => format!("Memories {day} CHIRP.csv"),
            Saved::Keys => "Perfect SDR keys.json".into(),
        }
    }

    pub fn write_saved(&mut self, what: Saved, path: &Path) -> Result<String, String> {
        let (text, count) = match what {
            Saved::BandLayout => (self.band_layout().text(), None),
            Saved::Keys => (self.keys_text(), None),
            Saved::Memories => self.memories_text(crate::favorites::Form::Json),
            Saved::MemoriesCsv => self.memories_text(crate::favorites::Form::Csv),
            Saved::MemoriesChirp => self.memories_text(crate::favorites::Form::Chirp),
        };
        perfect_sdr_logbook::write_safely(path, text.as_bytes())
            .map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        Ok(match count {
            None => format!("Saved as {}", raw(name)),
            Some(1) => format!("1 memory is saved as {}", raw(name)),
            Some(n) => format!("{n} memories are saved as {}", raw(name)),
        })
    }
}

/// The windows of the desktop for it.
#[cfg(not(target_os = "ios"))]
mod windows {
    use gpui::{Context, PathPromptOptions};

    use super::*;
    use crate::files::Folder;
    use crate::words::t;

    impl Station {
        pub fn pick_file(&mut self, what: Picked, cx: &mut Context<Self>) {
            let paths = cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some(t(match what {
                    Picked::BandSound => "Use this sound",
                    _ => "Import",
                })),
            });
            cx.spawn(async move |this, cx| {
                let chosen = paths.await;
                let _ = this.update(cx, |this, cx| {
                    match chosen {
                        Ok(Ok(Some(paths))) => {
                            if let Some(path) = paths.first() {
                                this.read_picked(what, path);
                            }
                        }
                        Ok(Err(e)) => this.say(format!("No window to choose a file: {e}")),
                        _ => return,
                    }
                    cx.notify();
                });
            })
            .detach();
        }

        pub fn save_file(&mut self, what: Saved, cx: &mut Context<Self>) {
            let folder = files::folder(Folder::Documents).unwrap_or_default();
            // The window of the desktop starts in a folder that exists.
            let _ = std::fs::create_dir_all(&folder);
            let name = self.saved_name(what);
            let path = cx.prompt_for_new_path(&folder, Some(&name));
            cx.spawn(async move |this, cx| {
                let chosen = path.await;
                let _ = this.update(cx, |this, cx| {
                    let result = match chosen {
                        Ok(Ok(Some(path))) => this.write_saved(what, &path),
                        // Without such a window it goes where the backups are.
                        Ok(Err(_)) => this.write_saved(what, &folder.join(&name)),
                        _ => return,
                    };
                    this.tell(result);
                    cx.notify();
                });
            })
            .detach();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_of_other_programs() {
        assert_eq!(decode("Köln".as_bytes()), "Köln");
        assert_eq!(decode(&[0xef, 0xbb, 0xbf, b'a']), "a");
        assert_eq!(decode(&[b'K', 0xf6, b'l', b'n']), "Köln");
        assert_eq!(decode(&[0xff, 0xfe, b'a', 0, b'b', 0]), "ab");
        assert_eq!(decode(&[b'a', 0, b'b', 0]), "ab");
        assert_eq!(decode(&[0xfe, 0xff, 0, b'a']), "a");
        assert_eq!(decode(&[]), "");
    }
}
