// SPDX-License-Identifier: MPL-2.0

//! Texts that were saved: writes them into the documents, lists them and shows one.

use std::path::{Path, PathBuf};

use gpui::{Context, Div, div, px};

use super::kit::*;
use super::tabs::NAMES;
use super::*;
use crate::files::{self, Folder};

/// Texts that are listed.
const LISTED: usize = 200;
/// Of a file that is larger only the end is shown.
const LONGEST: u64 = 400_000;

fn folder() -> Result<PathBuf, String> {
    Ok(files::folder(Folder::Documents)?.join("Digital texts"))
}

/// The saved texts, the newest first.
fn listed(folder: &Path) -> Vec<PathBuf> {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut all: Vec<PathBuf> = files
        .map(|f| f.path())
        .filter(|p| p.extension().is_some_and(|e| e == "txt"))
        .collect();
    // The names begin with the date.
    all.sort_by(|a, b| b.file_name().cmp(&a.file_name()));
    all.truncate(LISTED);
    all
}

fn name_of_file(path: &Path) -> String {
    path.file_stem()
        .map_or(String::new(), |n| n.to_string_lossy().into())
}

fn contents(path: &Path) -> Result<String, String> {
    use std::io::{Read, Seek, SeekFrom};
    let read = || -> std::io::Result<Vec<u8>> {
        let mut file = std::fs::File::open(path)?;
        let size = file.metadata()?.len();
        file.seek(SeekFrom::Start(size.saturating_sub(LONGEST)))?;
        let mut bytes = Vec::new();
        file.take(LONGEST).read_to_end(&mut bytes)?;
        Ok(bytes)
    };
    let bytes = read().map_err(|e| format!("The text cannot be read: {e}"))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Texts that are saved, and the one that is open.
#[derive(Default)]
pub struct Viewer {
    files: Vec<PathBuf>,
    open: Option<(PathBuf, String)>,
}

impl Station {
    /// Writes the text of the chosen place into a file.
    pub fn save_digital_text(&mut self) {
        let result = self.write_digital_text();
        match result {
            Ok(path) => {
                self.say(format!("Saved as {}", name_of_file(&path)));
                self.list_digital_texts();
            }
            Err(why) => self.say(files::short(&why)),
        }
    }

    pub fn write_digital_text(&self) -> Result<PathBuf, String> {
        let tabs = &self.digital.tabs;
        let log = &tabs.chosen().log;
        if log.is_empty() {
            return Err("There is no text to save".into());
        }
        let folder = folder()?;
        std::fs::create_dir_all(&folder).map_err(|e| format!("The text cannot be saved: {e}"))?;
        let now = now();
        let clock = clock_at(now).replace(':', "");
        let mode = name_of(self.option(MODE), self.is_on(REVERSED));
        let name = files::clean(&format!("{} {clock} {mode}", date_at(now)));
        let path = files::free(&folder, &name, "txt");
        let rx = self.receivers.get(self.selected_on(Screen::Digital));
        let hz = rx.map_or(0.0, |r| self.on_air(r));
        let head = format!("{mode}, {} MHz\n\n", mhz(hz));
        let text = head + &log.written(NAMES[tabs.active]);
        std::fs::write(&path, text).map_err(|e| format!("The text cannot be saved: {e}"))?;
        Ok(path)
    }

    /// Looks again what is in the folder.
    pub fn list_digital_texts(&mut self) {
        self.digital.viewer.files = folder().map(|f| listed(&f)).unwrap_or_default();
    }

    fn open_saved_text(&mut self, path: &Path) {
        match contents(path) {
            Ok(text) => self.digital.viewer.open = Some((path.into(), text)),
            Err(why) => self.say(files::short(&why)),
        }
    }

    /// The list of the saved texts, or the one that is open.
    pub fn digital_texts(&self, cx: &mut Context<Self>) -> Div {
        let viewer = &self.digital.viewer;
        if let Some((path, text)) = &viewer.open {
            let text = div().id("saved text").w_full().child(raw(text));
            let text = text.flex_1().min_h_0().overflow_y_scroll();
            let close = small_chip("close saved text", "All texts", false)
                .on_click(Self::act(cx, |s| s.digital.viewer.open = None));
            return column()
                .flex_1()
                .min_h_0()
                .gap(px(tight(8.0)))
                .child(
                    row()
                        .flex_none()
                        .gap(px(tight(8.0)))
                        .child(bold(raw(name_of_file(path))).flex_1().min_w_0().truncate())
                        .child(close),
                )
                .child(self.scrolls("saved text", text, cx));
        }
        let folder = small_chip("folder of texts", "Open folder", false).on_click(cx.listener(
            |this, _, _, cx| {
                cx.stop_propagation();
                let made = folder().and_then(|f| {
                    std::fs::create_dir_all(&f).map_err(|e| e.to_string())?;
                    Ok(f)
                });
                match made {
                    Ok(folder) => files::show(&folder, cx),
                    Err(why) => this.say(why),
                }
                cx.notify();
            },
        ));
        let rows = viewer.files.iter().enumerate().map(|(i, path)| {
            let opened = path.clone();
            entry(format!("saved {i}"), false)
                .child(div().truncate().child(raw(name_of_file(path))))
                .on_click(Self::act(cx, move |s| s.open_saved_text(&opened)))
        });
        let rows: Vec<_> = rows.collect();
        let is_empty = rows.is_empty();
        let list = column()
            .id("saved texts")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(is_empty.then(|| dim("Texts that you save are listed here.")))
            .children(rows);
        column()
            .flex_1()
            .min_h_0()
            .gap(px(tight(8.0)))
            .child(
                row()
                    .flex_none()
                    .child(above("Saved texts").flex_1())
                    .child(folder),
            )
            .child(self.scrolls("saved texts", list, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_text_is_the_first() {
        let folder = std::env::temp_dir().join(format!("digital-texts-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for name in [
            "2026-01-02 1000 PSK31.txt",
            "2026-01-03 0900 CW.txt",
            "other.pdf",
        ] {
            std::fs::write(folder.join(name), "Main> CQ").unwrap();
        }
        let names: Vec<_> = listed(&folder).iter().map(|p| name_of_file(p)).collect();
        assert_eq!(names, ["2026-01-03 0900 CW", "2026-01-02 1000 PSK31"]);
        assert_eq!(
            contents(&folder.join("2026-01-03 0900 CW.txt")).unwrap(),
            "Main> CQ"
        );
        assert!(contents(&folder.join("gone.txt")).is_err());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
