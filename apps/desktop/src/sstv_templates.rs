// SPDX-License-Identifier: MPL-2.0

//! Templates for pictures that are sent: a background, texts whose fields are filled in, and the picture that was received
//! last. A template is a design as a card is one, see `card.rs`, and is changed in the same editor, see `cards.rs`. Here is
//! what is filled in, the picture as it will be sent, and the row from which one is chosen.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{App, Context, Div, RenderImage, SharedString, Stateful, div, px, rgb};
use image::RgbImage;
use perfect_sdr_dsp::sstv::HEADER_ROWS;
use perfect_sdr_engine::PictureMode;
use perfect_sdr_logbook::band_of;
use serde_json::{Value, json};

use crate::card::{self, Design, Facts, PICTURE_FIELDS, Shelf};
use crate::screen::mhz;
use crate::sstv::{call_in_name, name, rendered};
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;

/// The option with the name of the template.
pub const TEMPLATE: &str = "Picture template";

pub const HELP: &[(&str, &str)] = &[
    (
        TEMPLATE,
        "A picture into which your callsign, that of the other station, the report and the picture you received last are written by themselves. Click one and then Send. An answer needs no more than these two clicks.",
    ),
    (
        "Template editor",
        "Click something on the picture to move or change it, or add a text, a picture or a shape. The first change to a template that comes with the app makes a copy of your own. Every change is saved by itself in one file for each template, which you can give to others.",
    ),
    (
        "Template fields",
        "They are filled in when the picture is sent. Their callsign, name and report come from the line for a new contact. If no callsign is there, the one that came with the picture is taken.",
    ),
    (
        "As it is sent",
        "The picture in the size of the chosen mode, with as few points as the other station gets. The first 16 lines above the dashed line were made for a scale of grays, and some programs do not show them. So keep your text below them.",
    ),
];

/// What a picture is made from, to notice when it has to be made again.
#[derive(Clone, PartialEq)]
pub enum Wish {
    /// The number of the file that was chosen, and the words at its top.
    File(u64, PictureMode, String),
    Template(Arc<Design>, Facts, PictureMode),
}

/// The picture that will be sent, as it was made last.
#[derive(Default)]
pub struct Drawing {
    pub done: Option<(Wish, RgbImage, Arc<RenderImage>)>,
    is_busy: bool,
}

/// For the screen, with a dashed line below the rows that some programs hide.
pub fn with_mark(mut picture: RgbImage) -> Arc<RenderImage> {
    let y = HEADER_ROWS as u32;
    if picture.height() > y {
        for x in 0..picture.width() {
            let light = if x / 6 % 2 == 0 { 255 } else { 0 };
            picture.put_pixel(x, y, image::Rgb([light; 3]));
        }
    }
    rendered(picture)
}

impl Station {
    /// The template that is used.
    pub fn picture_template(&self) -> Arc<Design> {
        Shelf::Pictures.find(self.option(TEMPLATE))
    }

    /// The saved picture that goes into a template: the open one, else the last one.
    pub fn picture_to_answer(&self) -> Option<PathBuf> {
        let open = self.pictures.open.as_ref().map(|o| &o.0);
        let last = self.pictures.saved.first().map(|s| &s.path);
        open.or(last).cloned()
    }

    /// What is written into a template. With `example` a picture is there in any case.
    pub fn picture_facts(&self, example: bool) -> Facts {
        let path = self.picture_to_answer();
        let rx = self.receivers.get(self.selected_on(self.picture_screen()));
        let place = rx.map(|rx| (self.on_air(rx), rx.mode.label()));
        let fields = PICTURE_FIELDS.map(|(field, _)| {
            let value = match (field, place) {
                ("frequency", Some((hz, _))) => format!("{} MHz", mhz(hz)),
                ("band", Some((hz, _))) => band_of(hz).unwrap_or_default().to_string(),
                ("frequency" | "band", None) => String::new(),
                ("mode", _) => self.sending_mode().label().to_string(),
                _ => self
                    .fill_in(&format!("{{{field}}}"), "SSTV")
                    .unwrap_or_default(),
            };
            (field, value)
        });
        let heard = path.as_ref().and_then(|p| call_in_name(name(p)));
        let fields = fields.map(|(field, value)| match (field, &heard) {
            ("call", Some(call)) if value.is_empty() => (field, call.clone()),
            _ => (field, value),
        });
        let received = path.and_then(|p| self.pictures.file_of(&p));
        let received = received.or_else(|| example.then(card::example_photo));
        Facts::of_picture(fields, received)
    }

    /// Whether the editor works on a template.
    pub fn edits_template(&self) -> bool {
        self.cards.open && self.cards.shelf == Shelf::Pictures
    }

    /// The template with everything that is known now.
    pub fn wished_template(&self) -> Wish {
        let facts = match self.edits_template() {
            true => self.picture_facts(true).with_names(),
            false => self.picture_facts(false),
        };
        Wish::Template(self.picture_template(), facts, self.sending_mode())
    }

    /// What is missing before the template can be sent.
    pub fn template_lacks(&self, design: &Design, facts: &Facts) -> Result<(), String> {
        let missing = design.missing(facts);
        if missing.contains(&"My callsign") {
            return Err("Enter your callsign in Settings, Station first".into());
        }
        if missing.contains(&"Their callsign") {
            return Err(
                "Type the callsign of the other station into the line for a new contact first"
                    .into(),
            );
        }
        if design.has_received() && facts.received.is_none() {
            return Err("This template needs a received picture, and there is none yet".into());
        }
        Ok(())
    }

    /// Makes the picture of the template beside the window, and keeps the one before until then.
    pub fn draw_template(&mut self, wish: Wish, cx: &mut Context<Self>) {
        let drawing = &mut self.pictures.drawing;
        if drawing.is_busy || drawing.done.as_ref().is_some_and(|d| d.0 == wish) {
            return;
        }
        let Wish::Template(design, facts, mode) = wish.clone() else {
            return;
        };
        drawing.is_busy = true;
        let work = cx.background_executor().spawn(async move {
            let (width, height) = mode.size();
            design.picture(&facts, width, height)
        });
        cx.spawn(async move |this, cx| {
            let made = work.await;
            let _ = this.update(cx, |this, cx| {
                this.pictures.drawing.is_busy = false;
                match made {
                    Ok(picture) => this.pictures.put_drawing(wish, picture),
                    Err(e) => log::warn!(target: "card", "{e}"),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Puts this template on the screen to be sent. The same one again takes it away.
    pub fn press_template(&mut self, name: &str) {
        let is_shown = self.pictures.sends_template() && self.option(TEMPLATE) == name;
        if is_shown {
            return self.drop_picture_to_send();
        }
        let result = self.template_to_send(name);
        self.or_say(result);
    }

    pub fn template_to_send(&mut self, name: &str) -> Result<(), String> {
        let designs = Shelf::Pictures.designs();
        let design = designs
            .iter()
            .find(|d| d.name.eq_ignore_ascii_case(name.trim()));
        let design = design.ok_or_else(|| {
            let names: Vec<&str> = designs.iter().map(|d| d.name.as_str()).collect();
            format!(
                "There is no template \"{name}\". Possible: {}",
                names.join(", ")
            )
        })?;
        self.put_to_send(crate::sstv_send::ToSend::template(&design.name))?;
        self.set_option(TEMPLATE, crate::themes::keep(&design.name));
        Ok(())
    }

    pub fn edit_template(&mut self) {
        self.open_editor(Shelf::Pictures);
    }

    /// Opens an empty one.
    pub fn new_template(&mut self) {
        let made = self.with_shelf(Shelf::Pictures, |s| {
            s.take_new_design(Design {
                name: "My template".into(),
                shelf: Shelf::Pictures,
                size: card::PICTURE,
                background: 0xf3ead6,
                ramp: None,
                parts: Vec::new(),
                path: None,
            })
        });
        match made {
            Ok(()) => self.edit_template(),
            Err(e) => self.say(e),
        }
    }

    // Files

    pub fn template_file_name(&self) -> String {
        format!(
            "{}.toml",
            crate::files::clean(&self.picture_template().name)
        )
    }

    /// Writes the chosen template with its pictures into one file.
    pub fn write_template(&self, path: &Path) -> Result<(), String> {
        std::fs::write(path, self.picture_template().write())
            .map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn load_template(&mut self, path: &Path) {
        let result = self.read_template(path);
        self.or_say(result);
    }

    fn read_template(&mut self, path: &Path) -> Result<(), String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let design = Design::read(&text)?;
        if design.shelf != Shelf::Pictures {
            return Err("This file is a card and not a template for pictures".into());
        }
        self.with_shelf(Shelf::Pictures, |s| s.take_new_design(design))
    }

    /// For other programs, see `commands.rs`.
    pub fn template_command(
        &mut self,
        action: &str,
        name: Option<&str>,
        text: Option<&str>,
    ) -> Result<Value, String> {
        self.with_shelf(Shelf::Pictures, |s| {
            let problems = s.reload_cards();
            let used = s.picture_template().name.clone();
            let wanted = name.unwrap_or(&used);
            let find = |wanted: &str| {
                let designs = Shelf::Pictures.designs();
                let found = designs
                    .into_iter()
                    .find(|d| d.name.eq_ignore_ascii_case(wanted));
                found.ok_or(format!("There is no template \"{wanted}\""))
            };
            match action {
                "list" => {
                    let all = Shelf::Pictures.designs().into_iter();
                    let all = all.map(|d| json!({"name": d.name, "own": !d.is_built_in()}));
                    return Ok(json!({
                        "chosen": used,
                        "templates": all.collect::<Vec<_>>(),
                        "fields": PICTURE_FIELDS.map(|f| f.0),
                        "fonts": card::FONTS.map(|f| f.0),
                        "folder": Shelf::Pictures.folder(),
                        "problems": problems,
                    }));
                }
                "get" => {
                    let design = find(wanted)?;
                    return Ok(json!({"name": design.name, "template": design.write_short()}));
                }
                "save" => {
                    let text = text.ok_or("save needs template_text")?;
                    let design = Design::read_with_pictures(text, None)?;
                    if design.shelf != Shelf::Pictures {
                        return Err("A template has the line for = \"pictures\"".into());
                    }
                    s.take_design(design)?;
                }
                "copy" => {
                    let name = find(wanted)?.name.clone();
                    s.choose_card(&name);
                    s.copy_design();
                }
                "delete" => {
                    let name = find(wanted)?.name.clone();
                    s.delete_design(&name)?;
                }
                _ => return Err("template_action must be list, get, save, copy or delete".into()),
            }
            Ok(json!({"chosen": s.picture_template().name}))
        })
    }

    // On the screen

    /// All templates in a row, the own ones first. One click shows the picture that would be sent.
    pub fn template_row(
        &self,
        chip: &impl Fn(&'static str, &'static str, bool) -> Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut designs = Shelf::Pictures.designs();
        designs.sort_by_key(|d| d.is_built_in());
        let facts = self.picture_facts(true).with_names();
        let used = self.option(TEMPLATE);
        let shown = self.pictures.sends_template();
        let width = if touch() { 108.0 } else { 88.0 };
        let tiles = designs.into_iter().map(|design| {
            let on = shown && design.name == used;
            let name = design.name.clone();
            div()
                .id(SharedString::from(format!("template {name}")))
                .flex()
                .flex_col()
                .flex_none()
                .w(px(width + 4.0))
                .gap(px(3.0))
                .cursor_pointer()
                .pressed(on)
                .child(
                    div()
                        .rounded(px(tight(6.0)))
                        .overflow_hidden()
                        .border_2()
                        .border_color(rgb(if on { hue().selected } else { hue().panel }))
                        .child(self.card_with(&design, width, facts.clone()).0),
                )
                .child(dim(name.clone()).text_size(px(12.0)).truncate())
                .on_click(Self::act(cx, move |s| s.press_template(&name)))
        });
        let tiles: Vec<_> = tiles.collect();
        let title = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(tight(8.0)))
            .child(div().font_weight(BOLD).child("Templates"))
            .children(self.info(TEMPLATE, cx))
            .child(div().flex_1())
            .child(
                chip("edit template", "Edit", false).on_click(Self::act(cx, Self::edit_template)),
            )
            .child(chip("new template", "New", false).on_click(Self::act(cx, Self::new_template)));
        div()
            .flex()
            .flex_col()
            .flex_none()
            .min_w_0()
            .gap(px(tight(8.0)))
            .child(title)
            .child(
                div()
                    .id("templates")
                    .flex()
                    .gap(px(tight(8.0)))
                    .overflow_x_scroll()
                    .children(tiles),
            )
    }

    /// In the editor: the picture as the other station gets it.
    pub fn template_preview(&self, cx: &mut Context<Self>) -> Option<[Div; 2]> {
        let (wish, _, picture) = self.pictures.drawing.done.as_ref()?;
        let Wish::Template(design, facts, mode) = wish else {
            return None;
        };
        let (width, height) = mode.size();
        // One point for each point of the picture, as long as there is room.
        let wide = (width as f32).min(320.0);
        let hidden = design.has_words_above(facts, HEADER_ROWS as f32 / height as f32);
        let picture = div()
            .flex_none()
            .w(px(wide))
            .h(px((wide * height as f32 / width as f32).round()))
            .child(crate::sstv::fitted(picture.clone()));
        let words = match hidden {
            true => "Text above the dashed line may be hidden at the other station",
            false => "All text is below the dashed line",
        };
        let title = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .text_color(rgb(hue().text_dim))
            .child("As it is sent")
            .children(self.info("As it is sent", cx))
            .child(format!("{}, {width} × {height}", mode.label()));
        let below = div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(picture)
            .child(dim(words).text_size(px(12.0)));
        Some([title, below])
    }
}

impl crate::sstv::Pictures {
    pub fn put_drawing(&mut self, wish: Wish, picture: RgbImage) {
        let shown = with_mark(picture.clone());
        let old = self.drawing.done.replace((wish, picture, shown));
        self.unused.extend(old.map(|d| d.2));
    }

    /// The content of a saved picture, which is only read when it is another one.
    fn file_of(&self, path: &Path) -> Option<Arc<Vec<u8>>> {
        let mut kept = self.answered.borrow_mut();
        if kept.as_ref().is_none_or(|k| k.0 != path) {
            let file = std::fs::read(path).ok()?;
            *kept = Some((path.to_path_buf(), Arc::new(file)));
        }
        kept.as_ref().map(|k| k.1.clone())
    }

    pub fn drop_all(&mut self, cx: &mut App) {
        for old in self.unused.drain(..) {
            cx.drop_image(old, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use perfect_sdr_dsp::sstv::{Decoder, Sending};

    use super::*;

    fn facts(call: &str, received: bool) -> Facts {
        let fields = PICTURE_FIELDS.map(|(field, _)| {
            let value = match field {
                "mycall" => "Q0AAA",
                "call" => call,
                "rst" => "59",
                "name" => "Deniz",
                "myname" => "Ada",
                "myplace" => "Berlin, Germany",
                "mygrid" => "JO62",
                "date" => "2026-12-27",
                "time" => "18:04",
                _ => "",
            };
            (field, value.to_string())
        });
        Facts::of_picture(fields, received.then(card::example_photo))
    }

    /// To look at them: PERFECT_SDR_CARDS=/tmp cargo test -p perfect-sdr sstv_templates::
    fn save(name: &str, picture: &RgbImage) {
        if let Some(folder) = std::env::var_os("PERFECT_SDR_CARDS") {
            let path = PathBuf::from(folder).join(format!("{name}.png"));
            picture.save(path).unwrap();
        }
    }

    fn difference(a: &[u8], b: &[u8]) -> f32 {
        let sum: u64 = a
            .iter()
            .zip(b)
            .map(|(a, b)| u64::from(a.abs_diff(*b)))
            .sum();
        sum as f32 / a.len() as f32
    }

    #[test]
    fn templates_come_with_the_app() {
        let all = Shelf::Pictures.built_in();
        assert_eq!(all.len(), 6);
        for design in all {
            assert_eq!(Design::read(&design.write()).as_ref(), Ok(&**design));
            for mode in [
                PictureMode::Martin1,
                PictureMode::Robot36,
                PictureMode::Pd290,
            ] {
                let (width, height) = mode.size();
                let picture = design
                    .picture(&facts("Q1ABC", true), width, height)
                    .unwrap();
                assert_eq!(
                    (picture.width(), picture.height()),
                    (width as u32, height as u32)
                );
                save(&format!("{} {}", design.name, mode.label()), &picture);
            }
            let hidden = HEADER_ROWS as f32 / 256.0;
            assert!(
                !design.has_words_above(&facts("Q1ABC", true), hidden),
                "{}",
                design.name
            );
            let drawn = design.draw(&facts("EA8/Q1ABC/P", true), 320).unwrap();
            for (part, place) in design.parts.iter().zip(drawn.places) {
                let (x, y, w, h) = place.expect("every field is filled");
                let fits = x >= -1.0 && y >= 0.0 && x + w <= 1281.0 && y + h <= 1025.0;
                assert!(fits || !part.is_text(), "{}: {part:?}", design.name);
            }
        }
    }

    #[test]
    fn a_template_arrives_at_the_other_station() {
        let mode = PictureMode::Robot36;
        let (width, height) = mode.size();
        let design = Shelf::Pictures.find("Reply");
        let sent = design
            .picture(&facts("Q1ABC", true), width, height)
            .unwrap();
        let sending = Sending::default();
        let mut sound = sending.picture(mode, sent.as_raw()).unwrap();
        sound.extend(sending.call("Q0AAA"));
        sound.extend(vec![0.0; 48_000 * 4]);
        let mut decoder = Decoder::new();
        let mut got: Vec<_> = sound
            .chunks(4_800)
            .flat_map(|p| decoder.process(p))
            .collect();
        let got = got.pop().unwrap();
        assert_eq!((got.mode, got.rows), (mode, height));
        // This mode has half as many colors as points.
        let left = difference(&got.pixels, sent.as_raw());
        assert!(left < 8.0, "{left}");
        assert_eq!(decoder.take_call().as_deref(), Some("Q0AAA"));
        // Another callsign is another picture, by far more than what the way does.
        let other = design
            .picture(&facts("Q9ZZZ", false), width, height)
            .unwrap();
        assert!(difference(&other, sent.as_raw()) > 2.0 * left);
    }

    #[test]
    fn says_what_is_missing() {
        let design = Shelf::Pictures.find("Reply");
        assert!(design.has_received());
        assert_eq!(design.missing(&facts("", true)), ["Their callsign"]);
        assert!(design.missing(&facts("Q1ABC", true)).is_empty());
        assert!(!Shelf::Pictures.find("CQ").has_received());
    }

    #[test]
    fn parts_are_turned_and_ramps_are_drawn() {
        let text = "format = 1\nname = \"A\"\nfor = \"pictures\"\nsize = [320, 256]\nbackground = \"#000000\"\n\
             to = \"#ffffff\"\nacross = true\n[[part]]\nkind = \"box\"\nat = [110, 118]\nsize = [100, 20]\n\
             color = \"#ff0000\"\nturn = 90\n[[part]]\nkind = \"box\"\nat = [0, 0]\nsize = [40, 40]\ncolor = \"#0000ff\"\n\
             round = true";
        let design = Design::read(text).unwrap();
        assert_eq!(Design::read(&design.write()), Ok(design.clone()));
        let picture = design.picture(&facts("", false), 320, 256).unwrap();
        let red = |x, y| picture.get_pixel(x, y)[0] > 200 && picture.get_pixel(x, y)[1] < 40;
        assert!(
            red(160, 90) && red(160, 165) && !red(120, 128),
            "it stands upright"
        );
        assert!(picture.get_pixel(0, 250)[1] < 10 && picture.get_pixel(319, 250)[1] > 245);
        // A circle leaves its corners free.
        assert!(picture.get_pixel(20, 20)[2] > 200 && picture.get_pixel(1, 1)[2] < 60);
        let (x, y, w, h) = design.parts[0].area();
        assert!((x - 150.0).abs() < 0.1 && (y - 78.0).abs() < 0.1);
        assert!((w - 20.0).abs() < 0.1 && (h - 100.0).abs() < 0.1);
        // In a mode of another shape a circle stays one.
        let lower = design.shaped(320, 240);
        assert_eq!(lower.size, (320.0, 240.0));
        assert!(Design::read(&text.replace("pictures", "cubes")).is_err());
    }
}
