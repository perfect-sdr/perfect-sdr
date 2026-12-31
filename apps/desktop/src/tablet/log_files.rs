// SPDX-License-Identifier: MPL-2.0

//! The files of the logbook as a page: writing files for others, taking over the logbook of another program, and the
//! backups. One of the three is open, and each thing one can do there has a card that says what it is for.

use gpui::{AnyElement, Context, Div, div, px, rgb};

use super::*;
use crate::log_setup::WAYS;
use crate::log_tools::{BY_ITSELF, FILES, Form, IMPORT};
use crate::records::FileWish;
use crate::words::prelude::*;
use perfect_sdr_logbook::Activity;

/// Width of the page at most, so that the cards do not become long lines on a wide screen.
const WIDE: f32 = 1100.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Choice {
    Export,
    Import,
    Backup,
}

/// A card with a picture and a name, and a sentence about what it is for.
fn titled(picture: &'static str, name: &'static str, about: Option<&'static str>) -> Div {
    let head = row()
        .flex_none()
        .gap(px(tight(10.0)))
        .child(icon(picture, wide(22.0), hue().text_strong))
        .child(headline(name));
    card()
        .flex_1()
        .min_w(px(wide(280.0)))
        .gap(px(tight(12.0)))
        .child(head)
        .children(about.map(|a| dim(a).whitespace_normal()))
}

/// Cards beside each other, below each other where they do not fit.
fn cards() -> Div {
    row()
        .flex_none()
        .items_stretch()
        .flex_wrap()
        .gap(px(tight(10.0)))
}

impl Station {
    pub(super) fn log_files_page(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let choice = match (self.log.tab == IMPORT, self.log.backup) {
            (true, _) => Choice::Import,
            (_, true) => Choice::Backup,
            _ => Choice::Export,
        };
        let all = [
            (Choice::Export, "Export"),
            (Choice::Import, "Import"),
            (Choice::Backup, "Backup"),
        ];
        let tabs = Self::segments("log files", all, Some(choice), cx, |s, choice| {
            s.log.backup = choice == Choice::Backup;
            s.log.tab = match choice {
                Choice::Import => IMPORT,
                _ => FILES,
            };
            s.scroll_up("logbook files");
        });
        let head = self
            .page_head("\u{2039} Logbook", Screen::Logbook, "Files", cx)
            .child(tabs.flex_none());
        let content = match choice {
            Choice::Export => self.files_export(cx),
            Choice::Import => self.files_import(cx),
            Choice::Backup => self.files_backup(cx),
        };
        let page = column()
            .id("logbook files")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(
                column()
                    .w_full()
                    .max_w(px(wide(WIDE)))
                    .gap(px(tight(10.0)))
                    .children(content),
            );
        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .px(px(tight(12.0)))
            .pb(px(tight(12.0)))
            .text_size(px(normal()))
            .child(self.scrolls("logbook files", page, cx));
        vec![head.into_any_element(), body.into_any_element()]
    }

    /// Which contacts are written, and a card for each kind of file.
    fn files_export(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let count = format!("{}.", self.log_ids_words());
        let which = row()
            .flex_none()
            .flex_wrap()
            .gap(px(tight(10.0)))
            .px(px(tight(14.0)))
            .py(px(tight(12.0)))
            .rounded(px(tight(14.0)))
            .bg(rgb(hue().header))
            .child(icon("out", wide(20.0), hue().text_strong))
            .child(bold(count).text_color(rgb(hue().text_strong)))
            .child(dim("Files are written into the documents folder."));
        let kind = |picture, name, about, forms: &[Form], cx: &mut Context<Self>| {
            let forms = forms.iter().map(|form| {
                let form = *form;
                pill(form.label(), form.label(), false)
                    .on_click(Self::act(cx, move |s| s.save_files(form)))
            });
            titled(picture, name, Some(about))
                .child(div().flex_1())
                .child(
                    row()
                        .flex_none()
                        .flex_wrap()
                        .gap(px(tight(8.0)))
                        .children(forms.collect::<Vec<_>>()),
                )
        };
        let activities = [Activity::Pota, Activity::Sota, Activity::Wwff].map(Form::For);
        let kinds = cards()
            .child(kind(
                "log",
                "Logbook",
                "For other logging programs and online logbooks.",
                &[Form::Adif, Form::Xml, Form::Table],
                cx,
            ))
            .child(kind(
                "globe",
                "Map",
                "Your contacts on a map, for Google Earth and other map programs.",
                &[Form::Kml, Form::GeoJson],
                cx,
            ))
            .child(kind(
                "star",
                "Activities",
                "For contacts with your reference: one file for each park, summits in one file.",
                &activities,
                cx,
            ));
        vec![which.into_any_element(), kinds.into_any_element()]
    }

    /// The way to choose a file and where such files come from, or what came with the file that was chosen.
    fn files_import(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if self.log.arrived.is_some() && self.import_merge().is_some() {
            let parts = self.import_part(cx);
            return vec![
                card()
                    .gap(px(tight(16.0)))
                    .children(parts)
                    .into_any_element(),
            ];
        }
        let choose = column()
            .flex_none()
            .w_full()
            .max_w(px(wide(460.0)))
            .items_center()
            .text_center()
            .gap(px(tight(14.0)))
            .child(icon("in", wide(44.0), hue().text_dim))
            .child(headline("Take over a logbook"))
            .child(
                dim("Choose the file of another program. Nothing is saved before you have seen what is in it.")
                    .whitespace_normal(),
            )
            .child(
                pictured("choose file", "in", "Choose a file", MAIN)
                    .on_click(Self::act(cx, |s| s.file_wish = Some(FileWish::Import))),
            );
        let start = card()
            .flex_1()
            .min_w(px(wide(320.0)))
            .items_center()
            .justify_center()
            .py(px(tight(36.0)))
            .child(choose);
        let last = WAYS.len() - 1;
        let ways = WAYS.into_iter().enumerate().map(|(i, (program, how))| {
            column()
                .flex_none()
                .gap(px(2.0))
                .pb(px(tight(10.0)))
                .when(i < last, |d| d.border_b_1().border_color(rgb(hue().line)))
                .child(bold(program).text_color(rgb(hue().text_strong)))
                .child(dim(how).whitespace_normal())
        });
        let from = titled("log", "Where the file comes from", None).children(ways);
        vec![cards().child(start).child(from).into_any_element()]
    }

    /// Saving the whole logbook, by hand or by itself, and bringing a saved one back.
    fn files_backup(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let chosen = self.option(BY_ITSELF);
        let times = Self::entries(BY_ITSELF).into_iter().map(|e| (e, e));
        let by_itself = Self::segments("automatic backup", times, Some(chosen), cx, |s, o| {
            s.set_option(BY_ITSELF, o)
        });
        let save = titled("save", "Backup", None)
            .child(
                row().flex_none().child(
                    pictured("back up", "save", "Back up now", MAIN)
                        .on_click(Self::act(cx, Self::save_backup)),
                ),
            )
            .child(rule())
            .child(self.label("By itself", BY_ITSELF, cx))
            .child(row().flex_none().child(by_itself))
            .child(
                dim("Writes the whole logbook into the documents folder once a day or once a week, while the app is open. The last 14 files are kept.")
                    .whitespace_normal()
                    .text_size(px(small())),
            );
        let way = |id: &'static str, name, about: &'static str, wish, cx: &mut Context<Self>| {
            column()
                .flex_none()
                .items_start()
                .gap(px(tight(6.0)))
                .child(
                    pill(id, name, false)
                        .on_click(Self::act(cx, move |s| s.file_wish = Some(wish))),
                )
                .child(dim(about).whitespace_normal())
        };
        let restore = titled("back", "Restore", None)
            .child(way(
                "restore",
                "Bring back what is missing",
                "Adds contacts that are not there now and changes nothing else.",
                FileWish::Restore,
                cx,
            ))
            .child(rule())
            .child(way(
                "restore all",
                "Make it as it was",
                "Also undoes changes and deletes newer contacts. The present state is saved in a file before.",
                FileWish::RestoreExactly,
                cx,
            ));
        vec![cards().child(save).child(restore).into_any_element()]
    }
}
