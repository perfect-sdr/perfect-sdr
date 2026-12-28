// SPDX-License-Identifier: MPL-2.0

//! What the Rotator screens of all devices show: the dials, the map, the lists and the record of the controller.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::UNIX_EPOCH;

use gpui::{AnyElement, SharedString};
use perfect_sdr_rotor::{Class, Entry as Line, serial_ports};

use super::*;
use crate::files::{self, Folder};
use crate::records::Ask;
use crate::rotator_dial::{
    AzimuthDial, DialColors, ElevationDial, Pick, azimuth_dial, elevation_dial,
};
use crate::rotator_map::{Beam, Mark, Picture, Pointed, RotatorMap, Scene, map};
use crate::words::raw;
use places::Goal;

/// Spots on the map. More would hide it.
const MOST_SPOTS: usize = 80;
/// Lines of the record that are shown.
const LINES: usize = 300;
/// Ticks after which a place is looked up again.
const FRESH: u64 = 60;

/// The commands of the GS-232 for calibrating, and what to do with them.
pub const CALIBRATING: [(&str, &str, bool); 4] = [
    ("O", "Zero of the direction", false),
    ("F", "Full scale of the direction", false),
    ("O2", "Zero of the elevation", true),
    ("F2", "Full scale of the elevation", true),
];
pub const CALIBRATION_STEPS: &str = "Turn the rotator to its left end with its own buttons, send O and turn OFFSET or \
     OUT VOL as the manual of the controller says until the number in the log is right. Then turn it to its right end and \
     send F. Do the same with O2 and F2 for the elevation. Somebody should have the antenna in sight.";

/// The parts of the screen beside the dials.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum View {
    #[default]
    Map,
    Countries,
    Log,
    Programs,
}

impl View {
    pub const ALL: [(Self, &str); 4] = [
        (Self::Map, "Map"),
        (Self::Countries, "Countries"),
        (Self::Log, "Log"),
        (Self::Programs, "Other programs"),
    ];
}

#[derive(Default)]
pub struct Looks {
    pub view: View,
    pub map: RotatorMap,
    /// The place under the pointer, or the one that was tapped.
    pub pointed: Option<Pointed>,
    /// While a needle is dragged.
    drag: (Option<f64>, Option<f64>),
    /// The picture that was asked for, and the thread that reads it.
    picture: String,
    reading: Option<Receiver<Result<Picture, String>>>,
    /// The place that is typed, so that it is not looked up for every frame.
    typed: RefCell<Option<(String, u64, Option<Goal>)>>,
    spots: Vec<Mark>,
}

impl Antenna {
    /// Where it points, such as "245°, 30° up".
    pub fn words(&self) -> Option<String> {
        let place = self.place()?;
        let (azimuth, elevation) = place.looks();
        let azimuth = format!("{:.0}°", azimuth.round() % 360.0);
        Some(match place.elevation {
            Some(_) => format!("{azimuth}, {elevation:.0}° up").replace('-', "\u{2212}"),
            None => azimuth,
        })
    }
}

fn line_text(line: &Line) -> String {
    let time = line.time.duration_since(UNIX_EPOCH);
    let time = time.map_or(0.0, |t| t.as_secs_f64());
    format!(
        "{}  {:8}  {}",
        clock_at(time),
        class_name(line.class),
        line.text
    )
}

fn class_name(class: Class) -> &'static str {
    match class {
        Class::Sent => "Sent",
        Class::Received => "Received",
        Class::Note => "Note",
    }
}

impl Station {
    // Dials

    /// The colors that were chosen, or nothing for those of the theme.
    fn dial_colors(&self) -> Option<DialColors> {
        let usual = DialColors::default();
        let color = |name: &'static str, usual: u32| {
            let chosen = settings::COLORS.iter().find(|c| c.0 == self.option(name));
            chosen.map_or(usual, |c| c.1)
        };
        let gloss = self.option(GLOSS).trim_end_matches(" %").parse();
        Some(DialColors {
            face: color(FACE, usual.face),
            markings: color(MARKINGS, usual.markings),
            rim: color(RIM, usual.rim),
            gloss: gloss.unwrap_or(usual.gloss),
            ..usual
        })
        .filter(|c| *c != usual)
    }

    pub fn dial_words(&self) -> String {
        match self.dial_colors() {
            None => "Those of the theme".into(),
            Some(_) => "Your own".into(),
        }
    }

    pub fn dial_deed(&self) -> Option<crate::dialogs::Deed> {
        self.dial_colors().map(|_| {
            (
                "Default",
                (|s: &mut Self| {
                    for name in [FACE, MARKINGS, RIM, GLOSS] {
                        let usual = OPTIONS.iter().find(|o| o.0 == name);
                        s.options.insert(name, usual.expect("it has one").1);
                    }
                    s.unsaved = true;
                }) as fn(&mut Self),
            )
        })
    }

    pub fn raises(&self) -> bool {
        self.option(AXES) == BOTH
    }

    pub fn azimuth_dial(&self, id: &'static str, cx: &mut Context<Self>) -> Stateful<Div> {
        let place = self.antenna.place().filter(|_| self.can_turn_antenna());
        let target = self.antenna.status.target.map(|t| t.azimuth);
        let limits = self.rotator_limits().ok();
        let show = AzimuthDial {
            position: place.map(|p| p.azimuth),
            target: self.looks.drag.0.or(target),
            ends: limits.map(|l| (l.left, l.right)),
            width: self.beam_width(),
            backwards: place.is_some_and(|p| p.elevation.is_some_and(|e| e > 90.0)),
            both_ways: self.is_on(BOTH_WAYS),
            colors: self.dial_colors(),
        };
        let pick = |pick: Pick, s: &mut Self, cx: &mut Context<Self>| {
            s.looks.drag.0 = (!pick.done).then_some(pick.degrees);
            if pick.done {
                let done = s.turn_antenna(pick.degrees, None);
                s.or_say(done);
            }
            cx.notify();
        };
        azimuth_dial(id, show, pick, cx)
    }

    pub fn elevation_dial(&self, id: &'static str, cx: &mut Context<Self>) -> Stateful<Div> {
        let place = self.antenna.place().filter(|_| self.can_turn_antenna());
        let limits = self.rotator_limits().ok();
        let target = self.antenna.status.target.and_then(|t| t.elevation);
        let show = ElevationDial {
            position: place.and_then(|p| p.elevation),
            target: self.looks.drag.1.or(target),
            ends: limits.and_then(|l| l.elevation),
            over_the_top: limits.is_some_and(|l| l.flips()),
            colors: self.dial_colors(),
        };
        let pick = |pick: Pick, s: &mut Self, cx: &mut Context<Self>| {
            s.looks.drag.1 = (!pick.done).then_some(pick.degrees);
            if pick.done {
                let done = s.raise_antenna(pick.degrees);
                s.or_say(done);
            }
            cx.notify();
        };
        elevation_dial(id, show, pick, cx)
    }

    /// Only the elevation, the direction stays.
    pub fn raise_antenna(&mut self, elevation: f64) -> Result<(), String> {
        let place = self.antenna.goal();
        let place = place.ok_or("The rotator does not tell where it is. Type a direction")?;
        let limits = self.rotator_limits()?;
        let range = limits.elevation;
        let (low, high) = range.ok_or("This rotator only turns the direction")?;
        self.antenna.rotor()?.go(Aim {
            azimuth: place.azimuth,
            elevation: Some(elevation.clamp(low, high)),
        })?;
        self.take_antenna();
        Ok(())
    }

    fn beam_width(&self) -> Option<f64> {
        let (width, _) = degrees(self.text(WIDTH))?;
        (1.0..=360.0).contains(&width).then_some(width)
    }

    // Map

    fn typed_goal(&self) -> Option<Goal> {
        let text = self.text(TURN).trim();
        if text.is_empty() {
            return None;
        }
        let mut typed = self.looks.typed.borrow_mut();
        let known =
            |t: &(String, u64, Option<Goal>)| t.0 == text && self.ticks.saturating_sub(t.1) < FRESH;
        if !typed.as_ref().is_some_and(known) {
            *typed = Some((text.into(), self.ticks, self.read_goal(text).ok()));
        }
        typed.as_ref()?.2.clone()
    }

    /// Direction and distance of what is typed, before the antenna turns.
    pub fn goal_words(&self) -> Option<String> {
        let Goal::Place { name, at } = self.typed_goal()? else {
            return None;
        };
        self.ways_words(&name, &at)
    }

    /// Reads the picture of the map and looks where the spots are.
    pub(super) fn follow_looks(&mut self) {
        let wanted = self.text(PICTURE).trim().to_string();
        if self.looks.picture != wanted && self.editing != Some(PICTURE) {
            self.looks.picture = wanted.clone();
            self.looks.reading = None;
            self.looks.map.set_picture(None);
            if !wanted.is_empty() {
                let (tell, news) = channel();
                let path = PathBuf::from(wanted);
                std::thread::spawn(move || _ = tell.send(Picture::read(&path)));
                self.looks.reading = Some(news);
            }
        }
        let news = self.looks.reading.as_ref().and_then(|r| r.try_recv().ok());
        if let Some(news) = news {
            self.looks.reading = None;
            match news {
                Ok(picture) => self.looks.map.set_picture(Some(picture)),
                Err(e) => self.say(e),
            }
        }
        let shows = self.place() == Screen::Rotator && self.is_on(SPOTS_ON_MAP);
        if !shows {
            self.looks.spots.clear();
        } else if self.ticks.is_multiple_of(FRESH) {
            let spots = self.cluster.spots.iter().take(MOST_SPOTS);
            let color = hue().text_soft;
            self.looks.spots = spots
                .filter_map(|s| {
                    Some(Mark {
                        place: self.place_of_station(&s.call, &s.grid).ok()?,
                        name: s.call.clone(),
                        color,
                    })
                })
                .collect();
        }
    }

    /// The map as large as there is room.
    pub fn antenna_map(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let place = self.antenna.place().filter(|_| self.can_turn_antenna());
        let target = match self.typed_goal() {
            Some(Goal::Place { name, at }) => Some(Mark {
                place: at,
                name,
                color: hue().wanted,
            }),
            _ => None,
        };
        let aim = self.antenna.status.target.filter(|_| place.is_some());
        let scene = Scene {
            home: self.sky.home(),
            beam: place.map(|p| Beam {
                direction: p.looks().0,
                width: self.beam_width(),
                both_ways: self.is_on(BOTH_WAYS),
            }),
            aim: self.looks.drag.0.or(aim.map(|a| a.looks().0)),
            target,
            marks: self.looks.spots.clone(),
            fields: self.is_on(FIELDS_ON_MAP),
            night: self.is_on(NIGHT_ON_MAP).then(now),
        };
        map(
            &self.looks.map,
            scene,
            |pointed, s: &mut Self, cx| {
                s.looks.pointed = pointed;
                cx.notify();
            },
            |place, s: &mut Self, cx| {
                s.turn_antenna_to_map(&place);
                cx.notify();
            },
            cx,
        )
    }

    pub fn turn_antenna_to_map(&mut self, place: &Location) {
        match self.turn_antenna_to(place) {
            Ok(()) => self.say(format!("The antenna turns to {}", place.grid())),
            Err(e) => self.say(e),
        }
    }

    /// What is under the pointer, or how the map is used.
    pub fn pointed_words(&self) -> String {
        match &self.looks.pointed {
            Some(pointed) => raw(pointed.text()).to_string(),
            None if touch() => "Rest a finger on a place to turn the antenna there".into(),
            None => "Double click a place to turn the antenna there".into(),
        }
    }

    #[cfg(not(target_os = "ios"))]
    pub fn choose_map_picture(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(crate::words::t("Open")),
        });
        cx.spawn(async move |this, cx| {
            let chosen = paths.await;
            let _ = this.update(cx, |this, cx| {
                match chosen {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.first() {
                            this.texts.insert(PICTURE, path.display().to_string());
                            this.unsaved = true;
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

    // Record

    /// What was sent and received, the oldest first. Without the questions for the position unless they are wanted.
    pub fn rotator_log(&self) -> Vec<Line> {
        let all = self.antenna.rotor.as_ref().map(|r| r.1.log());
        let mut all = all.unwrap_or_default();
        let full = self.is_on(FULL_LOG);
        all.retain(|l| full || !l.routine);
        all
    }

    pub fn clear_rotator_log(&mut self) {
        if let Some((_, rotor)) = &self.antenna.rotor {
            rotor.clear_log();
        }
    }

    pub fn rotator_log_text(&self) -> String {
        let lines = self.rotator_log();
        lines.iter().map(|l| line_text(l) + "\n").collect()
    }

    pub fn write_rotator_log(&self, folder: &Path) -> Result<PathBuf, String> {
        let name = files::clean(&format!("Rotator log {}", date()));
        let path = files::free(folder, &name, "txt");
        std::fs::write(&path, self.rotator_log_text())
            .map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
        Ok(path)
    }

    pub fn save_rotator_log(&mut self) {
        let result = files::folder(Folder::Documents).and_then(|f| self.write_rotator_log(&f));
        self.tell(result.map(|p| format!("Saved in {}", p.display())));
    }

    /// Sends a line to the controller as it is.
    pub fn send_to_rotator(&mut self, text: &str, elevation: bool) -> Result<(), String> {
        let rotor = self.antenna.rotor()?;
        match elevation && !self.text(SECOND).trim().is_empty() {
            true => rotor.send_to_elevation(text),
            false => rotor.send(text),
        }
    }

    pub fn send_typed_to_rotator(&mut self) {
        let text = self.text(COMMAND).to_string();
        let done = self.send_to_rotator(&text, false);
        if done.is_ok() {
            self.texts.insert(COMMAND, String::new());
        }
        self.or_say(done);
    }

    pub fn calibrates_like_yaesu(&self) -> bool {
        protocol(self.option(TYPE)) == perfect_sdr_rotor::Protocol::Yaesu
    }

    /// The newest lines, the last one first.
    pub fn rotator_log_lines(&self) -> Vec<AnyElement> {
        let lines = self.rotator_log();
        let small = px(small());
        lines
            .iter()
            .rev()
            .take(LINES)
            .map(|line| {
                let time = line.time.duration_since(UNIX_EPOCH);
                let time = time.map_or(0.0, |t| t.as_secs_f64());
                row()
                    .flex_none()
                    .items_start()
                    .gap(px(tight(10.0)))
                    .text_size(small)
                    .child(dim(clock_at(time)).flex_none().w(px(wide(62.0))))
                    .child(
                        div()
                            .flex_none()
                            .w(px(wide(72.0)))
                            .text_color(rgb(match line.class {
                                Class::Sent => hue().text_strong,
                                _ => hue().text_soft,
                            }))
                            .child(class_name(line.class)),
                    )
                    .child(div().flex_1().min_w_0().child(match line.class {
                        // The words of the app are translated, those of the controller are not.
                        Class::Note => SharedString::from(line.text.clone()),
                        _ => raw(&line.text),
                    }))
                    .into_any_element()
            })
            .collect()
    }

    // Lists

    /// The rotators with what one can do with each, for the settings.
    pub fn rotator_list(&self, cx: &mut Context<Self>) -> Div {
        let all = self.rotators();
        let several = all.len() > 1;
        let count = all.len();
        let lines = all
            .into_iter()
            .filter(|_| several)
            .enumerate()
            .map(|(i, rotator)| {
                let (back, strong, soft) = match rotator.chosen {
                    true => (hue().selected, hue().selected_text, hue().selected_text),
                    false => (hue().button, hue().text_strong, hue().text_soft),
                };
                let state = match (rotator.on, rotator.connected, &rotator.place) {
                    (_, true, Some(place)) => place.clone(),
                    (_, true, None) => "Connected".into(),
                    (true, false, _) => "Not reached".into(),
                    _ => "Off".into(),
                };
                let name = raw(&rotator.name);
                let deed = |what: &'static str,
                            picture,
                            run: fn(&mut Self, usize),
                            cx: &mut Context<Self>| {
                    row()
                        .id((what, i))
                        .flex_none()
                        .justify_center()
                        .size(px(tap(30.0)))
                        .cursor_pointer()
                        .child(icon(picture, 16.0, soft))
                        .named(format!("{what}, {name}"))
                        .on_click(Self::act(cx, move |s| run(s, i)))
                };
                let up = (i > 0).then(|| deed("Move up", "up", |s, i| s.move_rotator(i, true), cx));
                let down = (i + 1 < count)
                    .then(|| deed("Move down", "down", |s, i| s.move_rotator(i, false), cx));
                let gone = deed("Delete", "trash", |s, i| s.ask(Ask::RemoveRotator(i)), cx);
                row()
                    .id(("rotator", i))
                    .w_full()
                    .min_h(px(tap(40.0)))
                    .pl(px(14.0))
                    .pr(px(6.0))
                    .gap(px(10.0))
                    .rounded(px(9.0))
                    .cursor_pointer()
                    .bg(rgb(back))
                    .text_color(rgb(soft))
                    .child(bold(name.clone()).flex_none().text_color(rgb(strong)))
                    .child(div().flex_1().min_w_0().truncate().child(state))
                    .children(up)
                    .children(down)
                    .child(gone)
                    .on_click(Self::act(cx, move |s| s.choose_rotator(i)))
            });
        let lines: Vec<_> = lines.collect();
        column().w_full().gap(px(6.0)).children(lines).child(
            row().child(
                button("add rotator", "Add rotator", false)
                    .flex_none()
                    .on_click(Self::act(cx, |s| {
                        let result = s.add_rotator("");
                        s.tell(result);
                    })),
            ),
        )
    }

    /// The serial ports of this computer, to choose one.
    pub fn rotator_ports(&self, cx: &mut Context<Self>) -> Div {
        // The tests are to be the same on every computer.
        let ports = if cfg!(test) {
            Vec::new()
        } else {
            serial_ports()
        };
        let none = ports.is_empty();
        let chosen = self.text(ADDRESS).trim();
        let ports: Vec<_> = ports
            .into_iter()
            .map(|port| {
                button(
                    SharedString::from(format!("port {port}")),
                    "",
                    port == chosen,
                )
                .flex_none()
                .child(raw(&port))
                .on_click(Self::act(cx, move |s| {
                    s.texts.insert(ADDRESS, port.clone());
                    s.unsaved = true;
                }))
            })
            .collect();
        row()
            .flex_wrap()
            .gap(px(6.0))
            .children(ports)
            .children(none.then(|| dim("None found")))
    }
}
