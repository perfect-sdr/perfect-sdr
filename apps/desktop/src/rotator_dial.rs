// SPDX-License-Identifier: MPL-2.0

//! Round dials for the direction and the elevation of the antenna. They only show what they are given and tell what was
//! chosen on them with the mouse, a finger or the arrow keys. Turning the antenna is up to the screen around them.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AccessibleAction, Bounds, Context, Div, HitboxBehavior, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, Point, Stateful, TextAlign,
    TouchDragEvent, TouchPhase, Window, accesskit::ActionData, canvas, div, fill,
    linear_color_stop, linear_gradient, point, px, rgb, size,
};

use crate::draw::{Brush, section};
use crate::theme::*;
use crate::themes::mix;
use crate::words::{prelude::*, raw};

/// A dial is drawn in a square of this size, with its middle in the middle.
const SIDE: f32 = 200.0;
const MIDDLE: f32 = SIDE / 2.0;
const RIM: f32 = 99.0;
const FACE: f32 = 92.0;
/// Closer to the middle than this there is no direction.
const HUB: f32 = 27.0;
/// A finger takes hold of the needle or the mark when it is no further away than this, in degrees.
const REACH: f64 = 22.0;

/// The colors of a dial.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DialColors {
    pub face: u32,
    pub markings: u32,
    pub rim: u32,
    pub needle: u32,
    /// How much the glass shines, 0 to 100.
    pub gloss: f32,
}

impl Default for DialColors {
    /// Those of the theme.
    fn default() -> Self {
        Self {
            face: if is_bright() { hue().input } else { hue().well },
            markings: hue().text,
            rim: mix(hue().text_dim, hue().panel, 0.45),
            needle: hue().accent,
            gloss: 25.0,
        }
    }
}

/// What was chosen on a dial.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pick {
    /// Whole degrees: 0 to 359 on the azimuth dial, up to 90 or 180 on the elevation dial.
    pub degrees: f64,
    /// False while the mouse or the finger still holds the mark. Until then it should only be shown.
    pub done: bool,
}

/// What the azimuth dial shows. The degrees are those of the rotator, which can go on beyond north.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AzimuthDial {
    pub position: Option<f64>,
    /// Where it has to turn to, or what is being chosen.
    pub target: Option<f64>,
    /// The left and the right end, such as 0 and 450.
    pub ends: Option<(f64, f64)>,
    /// The opening angle of the antenna, if it is to be shown.
    pub width: Option<f64>,
    /// The elevation is beyond 90°, so the antenna looks the other way over the top.
    pub backwards: bool,
    /// The antenna sends the same to the back.
    pub both_ways: bool,
    /// Without it those of the theme.
    pub colors: Option<DialColors>,
}

/// What the elevation dial shows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ElevationDial {
    pub position: Option<f64>,
    pub target: Option<f64>,
    /// The lowest and the highest elevation.
    pub ends: Option<(f64, f64)>,
    /// It goes on to 180° over the top.
    pub over_the_top: bool,
    pub colors: Option<DialColors>,
}

impl AzimuthDial {
    /// The direction in which the antenna looks, 0 to 360.
    pub fn looks(&self) -> Option<f64> {
        let turn = if self.backwards { 180.0 } else { 0.0 };
        self.position.map(|p| (p + turn).rem_euclid(360.0))
    }

    /// From where to where the rotator cannot turn, clockwise.
    fn beyond_ends(&self) -> Option<(f64, f64)> {
        let (left, right) = self.ends?;
        (right - left < 359.5).then_some((right, left + 360.0))
    }

    /// From where to where it can be in two places.
    fn overlap(&self) -> Option<(f64, f64)> {
        let (left, right) = self.ends?;
        (right - left > 360.5).then_some((left, (right - 360.0).min(left + 360.0)))
    }
}

impl ElevationDial {
    fn most(&self) -> f64 {
        if self.over_the_top { 180.0 } else { 90.0 }
    }
}

/// The direction of a point that counts from the middle of the dial to the right and down.
fn direction_of((x, y): (f32, f32)) -> f64 {
    f64::from(x)
        .atan2(-f64::from(y))
        .to_degrees()
        .rem_euclid(360.0)
}

/// The elevation of such a point. What is below the horizon belongs to its nearer end.
fn elevation_of((x, y): (f32, f32), most: f64) -> f64 {
    let up = f64::from(-y).atan2(f64::from(x)).to_degrees();
    match up {
        // Below the horizon to the left.
        up if up < -90.0 => most,
        up => up.clamp(0.0, most),
    }
}

/// The smaller angle between two directions.
fn apart(a: f64, b: f64) -> f64 {
    ((a - b + 180.0).rem_euclid(360.0) - 180.0).abs()
}

fn whole(degrees: f64, round: bool) -> f64 {
    match round {
        true => degrees.round().rem_euclid(360.0),
        false => degrees.round(),
    }
}

/// A point of the window in the units of the dial, counted from its middle.
fn within(bounds: Bounds<Pixels>, at: Point<Pixels>) -> (f32, f32) {
    let from = at - bounds.center();
    let scale = f32::from(bounds.size.width.min(bounds.size.height)).max(1.0) / SIDE;
    (f32::from(from.x) / scale, f32::from(from.y) / scale)
}

/// What a point on a dial means.
#[derive(Clone, Copy)]
struct Reading {
    /// The highest elevation, or nothing for the azimuth.
    most: Option<f64>,
    held: [Option<f64>; 2],
}

impl Reading {
    fn degrees(&self, at: (f32, f32)) -> f64 {
        match self.most {
            Some(most) => whole(elevation_of(at, most), false),
            None => whole(direction_of(at), true),
        }
    }

    /// Whether a click there chooses something. The number and what is outside of the dial do not.
    fn takes(&self, (x, y): (f32, f32)) -> bool {
        let r = x.hypot(y);
        // A bit of the ground is easily hit when 0° is meant.
        let ground = self.most.is_some() && y > 14.0;
        (HUB..=RIM).contains(&r) && !ground
    }

    /// Whether a finger there is on the needle or the mark. Elsewhere it may want to move the page.
    fn grips(&self, at: (f32, f32)) -> bool {
        let here = match self.most {
            Some(most) => elevation_of(at, most),
            None => direction_of(at),
        };
        let near = |held: &f64| apart(here, *held) <= REACH;
        self.takes(at) && self.held.iter().flatten().any(near)
    }
}

/// Draws on a dial.
struct Face<'a, 'b> {
    b: &'a mut Brush<'b>,
    colors: DialColors,
}

/// A place on a dial: clockwise from the top.
fn on(radius: f32, degrees: f64) -> (f32, f32) {
    let (sin, cos) = (degrees as f32).to_radians().sin_cos();
    (MIDDLE + radius * sin, MIDDLE - radius * cos)
}

fn arc(radius: f32, from: f64, to: f64) -> Vec<(f32, f32)> {
    let count = ((to - from).abs() / 3.0).ceil().max(1.0) as i32;
    let part = |i| from + (to - from) * f64::from(i) / f64::from(count);
    (0..=count).map(|i| on(radius, part(i))).collect()
}

fn sector(inner: f32, outer: f32, from: f64, to: f64) -> Vec<(f32, f32)> {
    let mut all = arc(outer, from, to);
    all.extend(arc(inner, to, from));
    all
}

impl Face<'_, '_> {
    /// Height of letters that are so many units high, in pixels.
    fn letters(&self, units: f32) -> f32 {
        (units * self.b.scale).max(8.0)
    }

    fn soft(&self, opacity: u32) -> gpui::Rgba {
        clear(self.colors.markings, opacity)
    }

    /// Text around this place.
    fn write(&mut self, text: &str, (x, y): (f32, f32), units: f32, color: u32) {
        let height = self.letters(units);
        let y = y + height * 0.36 / self.b.scale;
        self.b
            .text(&raw(text), (x, y), height, TextAlign::Center, color, None);
    }

    fn ticks(&mut self, degrees: impl Iterator<Item = i32>, at: impl Fn(f64) -> f64) {
        let fine = self.b.scale > 0.8;
        let mut lines = [Vec::new(), Vec::new()];
        for degree in degrees {
            let (long, kind) = match degree {
                d if d % 30 == 0 => (11.0, 0),
                d if d % 10 == 0 => (7.0, 1),
                _ if fine => (4.0, 1),
                _ => continue,
            };
            let turned = at(f64::from(degree));
            lines[kind].push(vec![on(FACE - 3.0, turned), on(FACE - 3.0 - long, turned)]);
        }
        let color = rgb(self.colors.markings);
        let wide = self.b.scale.clamp(0.7, 1.8);
        self.b.shapes(&lines[0], Some(2.0 * wide), None, color);
        self.b.shapes(&lines[1], Some(wide), None, self.soft(0xb0));
    }

    /// The mark of where it turns to: a triangle at the edge that points inwards, and a line to it.
    fn mark(&mut self, degrees: f64) {
        let color = rgb(hue().wanted);
        let line = [vec![on(HUB + 2.0, degrees), on(FACE - 14.0, degrees)]];
        self.b.shapes(&line, Some(1.4), Some(3.5), color);
        let side = |by: f64| on(FACE + 3.0, degrees + by);
        let shape = [on(FACE - 13.0, degrees), side(-5.5), side(5.5)];
        self.b.shape(&shape, None, color);
        let edge = [shape[0], shape[1], shape[2], shape[0]];
        self.b.shape(&edge, Some(1.0), rgb(self.colors.face));
    }

    /// From the number in the middle to the scale. A hollow one belongs to an antenna that looks over the top.
    fn needle(&mut self, degrees: f64, hollow: bool) {
        let color = rgb(self.colors.needle);
        let side = |by: f64| on(HUB + 1.0, degrees + by);
        let tip = on(FACE - 9.0, degrees);
        let shape = [tip, side(14.0), side(-14.0), tip];
        if hollow {
            self.b.shape(&shape, None, rgb(self.colors.face));
            self.b
                .shape(&shape, Some(2.2 * self.b.scale.max(0.7)), color);
        } else {
            self.b.shape(&shape, None, color);
        }
    }

    /// The number, on a disc in the middle or in the lower half.
    fn number(&mut self, degrees: Option<f64>, at: (f32, f32)) {
        let text = degrees.map_or("\u{2013}".into(), |d| format!("{d:.0}°"));
        self.write(&text, at, 19.0, self.colors.markings);
    }

    fn azimuth(&mut self, dial: &AzimuthDial) {
        if let Some((from, to)) = dial.beyond_ends() {
            let area = sector(HUB, FACE, from, to);
            self.b.shape(&area, None, self.soft(0x2c));
            let ends = [from, to].map(|d| vec![on(HUB, d), on(FACE, d)]);
            self.b
                .shapes(&ends, Some(1.6), None, rgb(self.colors.markings));
        }
        if let Some((from, to)) = dial.overlap() {
            let area = sector(FACE - 4.0, FACE, from, to);
            self.b.shape(&area, None, rgb(hue().wanted));
        }
        let looks = dial.looks();
        if let (Some(looks), Some(width)) = (looks, dial.width) {
            let half = width.clamp(1.0, 360.0) / 2.0;
            let color = clear(self.colors.needle, 0x2c);
            let area = sector(HUB, FACE - 4.0, looks - half, looks + half);
            self.b.shape(&area, None, color);
            if dial.both_ways {
                let back = looks + 180.0;
                let area = sector(HUB, FACE - 4.0, back - half, back + half);
                self.b.shape(&area, None, color);
            }
        }
        self.ticks((0..360).step_by(5), |d| d);
        for i in 0..12 {
            let degrees = f64::from(i) * 30.0;
            let (text, units, color) = match i {
                0 => ("N".into(), 16.0, self.colors.needle),
                3 => ("E".into(), 14.0, self.colors.markings),
                6 => ("S".into(), 14.0, self.colors.markings),
                9 => ("W".into(), 14.0, self.colors.markings),
                _ => (format!("{degrees}"), 9.5, self.colors.markings),
            };
            self.write(&text, on(FACE - 24.0, degrees), units, color);
        }
        if let Some(looks) = looks {
            let back = looks + 180.0;
            let color = self.colors.needle;
            if dial.both_ways {
                let line = [on(HUB, back), on(FACE - 9.0, back)];
                self.b
                    .shape(&line, Some(3.0 * self.b.scale.max(0.7)), rgb(color));
            } else {
                // The long way around the earth.
                let side = |by: f64| on(FACE - 4.0, back + by);
                let mark = [on(FACE - 13.0, back), side(-4.0), side(4.0)];
                self.b.shape(&mark, None, clear(color, 0x80));
            }
        }
        if let Some(target) = dial.target {
            self.mark(target);
        }
        if let Some(looks) = looks {
            self.needle(looks, dial.backwards);
        }
        let ring = clear(self.colors.markings, 0x50);
        let middle = (MIDDLE, MIDDLE);
        self.b.circle(middle, HUB, None, rgb(self.colors.face));
        self.b.circle(middle, HUB, Some(1.0), ring);
        self.number(looks.map(|d| whole(d, true)), middle);
    }

    fn elevation(&mut self, dial: &ElevationDial) {
        // The horizon is to the right and what is above is at the top.
        let at = |elevation: f64| 90.0 - elevation;
        let most = dial.most();
        let ground: Vec<_> = arc(FACE, 90.0, 270.0);
        self.b.shape(&ground, None, self.soft(0x20));
        if let Some((low, high)) = dial.ends {
            for (from, to) in [(0.0, low), (high, most)] {
                if to - from > 0.5 {
                    let area = sector(0.0, FACE, at(from), at(to));
                    self.b.shape(&area, None, self.soft(0x2c));
                    let end = if from == 0.0 { to } else { from };
                    let line = [on(0.0, 0.0), on(FACE, at(end))];
                    self.b.shape(&line, Some(1.6), rgb(self.colors.markings));
                }
            }
        }
        let horizon = [on(FACE, 90.0), on(FACE, 270.0)];
        self.b.shape(&horizon, Some(1.2), self.soft(0x90));
        self.ticks((0..=most as i32).step_by(5), at);
        for i in 0..=(most / 30.0) as i32 {
            let degrees = f64::from(i) * 30.0;
            // Above the line of the horizon.
            let up = if i % 6 == 0 { 7.0 } else { 0.0 };
            let (x, y) = on(FACE - 24.0, at(degrees));
            self.write(
                &format!("{degrees}"),
                (x, y - up),
                11.0,
                self.colors.markings,
            );
        }
        if let Some(target) = dial.target {
            self.mark(at(target));
        }
        if let Some(position) = dial.position {
            self.needle(at(position), position > 90.0);
            // The needle begins at the hub, which has no number here.
            let line = [on(0.0, 0.0), on(HUB + 2.0, at(position))];
            let wide = 3.0 * self.b.scale.max(0.7);
            self.b.shape(&line, Some(wide), rgb(self.colors.needle));
        }
        self.b
            .circle((MIDDLE, MIDDLE), 6.0, None, rgb(self.colors.markings));
        self.number(dial.position.map(|d| whole(d, false)), (MIDDLE, 150.0));
    }
}

/// The rim and the face, which are round areas with light from above.
fn paint_body(bounds: Bounds<Pixels>, colors: &DialColors, window: &mut Window) {
    let scale = f32::from(bounds.size.width.min(bounds.size.height)) / SIDE;
    let shine = colors.gloss.clamp(0.0, 100.0) / 100.0;
    let mut disc = |radius: f32, top: u32, bottom: u32| {
        let r = px(radius * scale);
        let place = Bounds {
            origin: bounds.center() - point(r, r),
            size: size(r * 2.0, r * 2.0),
        };
        window.paint_quad(fill(place, shade(top, bottom)).corner_radii(r));
    };
    let (light, dark) = (
        mix(colors.rim, 0xffffff, 0.1 + 0.4 * shine),
        mix(colors.rim, 0x000000, 0.1 + 0.4 * shine),
    );
    disc(RIM, light, dark);
    disc(FACE + 2.0, dark, light);
    let depth = 0.16 * shine;
    disc(
        FACE,
        mix(colors.face, 0x000000, depth),
        mix(colors.face, 0xffffff, depth * 0.6),
    );
}

/// The light on the glass.
fn paint_gloss(bounds: Bounds<Pixels>, gloss: f32, window: &mut Window) {
    let strength = (gloss.clamp(0.0, 100.0) * 1.1) as u32;
    if strength == 0 {
        return;
    }
    let scale = f32::from(bounds.size.width.min(bounds.size.height)) / SIDE;
    let mut path = PathBuilder::fill();
    // The upper part of the glass, cut off by a flat curve.
    let edge = arc(FACE - 2.0, -78.0, 78.0);
    let (left, right) = (edge[0], edge[edge.len() - 1]);
    let curve = (1..24).map(|i| {
        let part = i as f32 / 24.0;
        let x = right.0 + (left.0 - right.0) * part;
        (x, right.1 + 22.0 * (part * std::f32::consts::PI).sin())
    });
    let at = |(x, y): (f32, f32)| {
        bounds.center() + point(px((x - MIDDLE) * scale), px((y - MIDDLE) * scale))
    };
    let points: Vec<_> = edge.iter().copied().chain(curve).map(at).collect();
    path.add_polygon(&points, true);
    if let Ok(path) = path.build() {
        let light = linear_gradient(
            180.0,
            linear_color_stop(clear(0xffffff, strength), 0.0),
            linear_color_stop(clear(0xffffff, strength / 8), 1.0),
        );
        window.paint_path(path, light);
    }
}

thread_local! {
    /// The dial that the mouse or a finger holds.
    static HELD: Cell<Option<&'static str>> = const { Cell::new(None) };
}

type Choose<V> = Rc<dyn Fn(Pick, &mut V, &mut Context<V>)>;

/// Lies over a dial and tells what the mouse or a finger chooses there.
fn hand<V: 'static>(
    id: &'static str,
    reading: Reading,
    on_pick: Choose<V>,
    cx: &mut Context<V>,
) -> impl IntoElement + use<V> {
    let view = cx.entity();
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, _| {
            let is_held = move || HELD.get() == Some(id);
            let pick = move |at: Point<Pixels>, done: bool, cx: &mut gpui::App| {
                let degrees = reading.degrees(within(bounds, at));
                view.update(cx, |this, cx| {
                    on_pick(Pick { degrees, done }, this, cx);
                    cx.notify();
                });
            };
            let (down, moved, up, touched) = (pick.clone(), pick.clone(), pick.clone(), pick);
            let over = hitbox.clone();
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                let here = phase.bubble() && over.is_hovered(window);
                if here
                    && event.button == MouseButton::Left
                    && reading.takes(within(bounds, event.position))
                {
                    HELD.set(Some(id));
                    down(event.position, false, cx);
                }
            });
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase.bubble() && is_held() {
                    let holds = event.pressed_button == Some(MouseButton::Left);
                    if !holds {
                        // It was let go outside of the window.
                        HELD.set(None);
                    }
                    moved(event.position, !holds, cx);
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase.bubble() && event.button == MouseButton::Left && is_held() {
                    HELD.set(None);
                    up(event.position, true, cx);
                }
            });
            window.on_mouse_event(move |event: &TouchDragEvent, phase, window, cx| {
                if !phase.bubble() {
                    return;
                }
                match event.phase {
                    TouchPhase::Started => {
                        let free = !window.default_prevented() && hitbox.is_hovered(window);
                        if free && reading.grips(within(bounds, event.position)) {
                            HELD.set(Some(id));
                            window.prevent_default();
                            touched(event.position, false, cx);
                        }
                    }
                    TouchPhase::Moved if is_held() => touched(event.position, false, cx),
                    TouchPhase::Ended if is_held() => {
                        HELD.set(None);
                        touched(event.position, true, cx);
                    }
                    TouchPhase::Cancelled if is_held() => HELD.set(None),
                    _ => {}
                }
            });
        },
    )
    .absolute()
    .size_full()
}

/// What an arrow key does to a dial, or nothing for other keys.
fn step_of(event: &KeyDownEvent) -> Option<f64> {
    let key = &event.keystroke;
    if key.modifiers.control || key.modifiers.alt || key.modifiers.platform {
        return None;
    }
    let step = if key.modifiers.shift { 10.0 } else { 1.0 };
    match key.key.as_str() {
        "right" | "up" => Some(step),
        "left" | "down" => Some(-step),
        "pageup" => Some(10.0),
        "pagedown" => Some(-10.0),
        _ => None,
    }
}

/// The parts that both dials have.
fn dial<V: 'static>(
    id: &'static str,
    name: &'static str,
    value: String,
    colors: DialColors,
    reading: Reading,
    paint: impl FnOnce(&mut Face) + 'static,
    on_pick: impl Fn(Pick, &mut V, &mut Context<V>) + 'static,
    cx: &mut Context<V>,
) -> Stateful<Div> {
    let on_pick: Choose<V> = Rc::new(on_pick);
    let [target, position] = reading.held;
    let from = target.or(position).unwrap_or(0.0);
    let to = move |degrees: f64| match reading.most {
        Some(most) => degrees.round().clamp(0.0, most),
        None => whole(degrees, true),
    };
    let set = |by: Option<f64>| {
        let on_pick = on_pick.clone();
        cx.listener(move |this, value: &f64, _, cx| {
            let degrees = to(by.map_or(*value, |by| from + by));
            on_pick(
                Pick {
                    degrees,
                    done: true,
                },
                this,
                cx,
            );
            cx.notify();
        })
    };
    let (less, more, exactly) = (set(Some(-1.0)), set(Some(1.0)), set(None));
    let keys = on_pick.clone();
    let layer = || div().absolute().size_full();
    let number = position.unwrap_or(0.0);
    let this = div().id(id).control(Role::Slider).named(name).valued(value);
    // A slider of a screen reader has numbers besides the words.
    use gpui::StatefulInteractiveElement as Gpui;
    let this = Gpui::aria_numeric_value(this, number);
    let this = Gpui::aria_min_numeric_value(this, 0.0);
    let this = Gpui::aria_max_numeric_value(this, reading.most.unwrap_or(359.0));
    Gpui::aria_numeric_value_step(this, 1.0)
        .on_reader(AccessibleAction::Decrement, move |_, window, cx| {
            less(&0.0, window, cx)
        })
        .on_reader(AccessibleAction::Increment, move |_, window, cx| {
            more(&0.0, window, cx)
        })
        .on_reader(AccessibleAction::SetValue, move |data, window, cx| {
            if let Some(ActionData::NumericValue(value)) = &data
                && value.is_finite()
            {
                exactly(value, window, cx)
            }
        })
        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
            let Some(by) = step_of(event) else { return };
            let pick = Pick {
                degrees: to(from + by),
                done: true,
            };
            keys(pick, this, cx);
            cx.stop_propagation();
            cx.notify();
        }))
        .relative()
        .size_full()
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, (), window, _| paint_body(bounds, &colors, window),
            )
            .absolute()
            .size_full(),
        )
        .child(
            layer().child(section((0.0, 0.0, SIDE, SIDE), false, move |b| {
                paint(&mut Face { b, colors })
            })),
        )
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, (), window, _| paint_gloss(bounds, colors.gloss, window),
            )
            .absolute()
            .size_full(),
        )
        .child(hand(id, reading, on_pick, cx))
}

/// The direction of the antenna, as large as there is room. `id` has to differ from other dials on the same screen.
///
/// `on_pick` gets the direction under the mouse or the finger while it moves, then once with `done`, and one degree more
/// or less for an arrow key, ten with Shift. A finger only takes hold close to the needle or the mark; elsewhere it moves
/// the page, and a tap chooses.
pub fn azimuth_dial<V: 'static>(
    id: &'static str,
    show: AzimuthDial,
    on_pick: impl Fn(Pick, &mut V, &mut Context<V>) + 'static,
    cx: &mut Context<V>,
) -> Stateful<Div> {
    let looks = show.looks();
    let value = match looks {
        None => "Unknown".into(),
        Some(looks) if show.backwards => {
            format!("{:.0}°, backwards over the top", whole(looks, true))
        }
        Some(looks) => format!("{:.0}°", whole(looks, true)),
    };
    let reading = Reading {
        most: None,
        held: [show.target, looks],
    };
    let colors = show.colors.unwrap_or_default();
    let paint = move |face: &mut Face| face.azimuth(&show);
    let name = "Direction of the antenna";
    dial(id, name, value, colors, reading, paint, on_pick, cx)
}

/// The elevation of the antenna, from the horizon on the right to straight up, or on to the horizon behind.
pub fn elevation_dial<V: 'static>(
    id: &'static str,
    show: ElevationDial,
    on_pick: impl Fn(Pick, &mut V, &mut Context<V>) + 'static,
    cx: &mut Context<V>,
) -> Stateful<Div> {
    let value = match show.position {
        None => "Unknown".into(),
        Some(p) => format!("{:.0}°", whole(p, false)),
    };
    let reading = Reading {
        most: Some(show.most()),
        held: [show.target, show.position],
    };
    let colors = show.colors.unwrap_or_default();
    let paint = move |face: &mut Face| face.elevation(&show);
    let name = "Elevation of the antenna";
    dial(id, name, value, colors, reading, paint, on_pick, cx)
}

#[cfg(test)]
mod tests {
    use gpui::{Modifiers, Render, TestAppContext, VisualTestContext};

    use super::*;

    #[test]
    fn a_point_is_a_direction() {
        for (at, direction) in [
            ((0.0, -50.0), 0.0),
            ((50.0, -50.0), 45.0),
            ((50.0, 0.0), 90.0),
            ((0.0, 50.0), 180.0),
            ((-50.0, 0.0), 270.0),
        ] {
            assert!((direction_of(at) - direction).abs() < 1e-6);
            let (x, y) = on(50.0, direction);
            assert!((x - MIDDLE - at.0).abs() < 25.0 && (y - MIDDLE - at.1).abs() < 25.0);
        }
        assert_eq!(whole(359.7, true), 0.0);
    }

    #[test]
    fn a_point_is_an_elevation() {
        let near = |at, most, wanted: f64| {
            let got = elevation_of(at, most);
            assert!((got - wanted).abs() < 1e-6, "{at:?}: {got}");
        };
        near((50.0, 0.0), 90.0, 0.0);
        near((50.0, -50.0), 90.0, 45.0);
        near((0.0, -50.0), 90.0, 90.0);
        near((-50.0, -50.0), 90.0, 90.0);
        near((-50.0, -50.0), 180.0, 135.0);
        near((50.0, 10.0), 180.0, 0.0);
        near((-50.0, 10.0), 180.0, 180.0);
    }

    #[test]
    fn knows_the_ends_and_where_they_overlap() {
        let dial = |left, right| AzimuthDial {
            ends: Some((left, right)),
            ..Default::default()
        };
        assert_eq!(dial(0.0, 330.0).beyond_ends(), Some((330.0, 360.0)));
        assert_eq!(dial(-150.0, 150.0).beyond_ends(), Some((150.0, 210.0)));
        assert_eq!(dial(0.0, 360.0).beyond_ends(), None);
        assert_eq!(dial(0.0, 360.0).overlap(), None);
        assert_eq!(dial(0.0, 450.0).overlap(), Some((0.0, 90.0)));
        assert_eq!(dial(180.0, 630.0).overlap(), Some((180.0, 270.0)));
        assert_eq!(dial(0.0, 720.0).overlap(), Some((0.0, 360.0)));
    }

    #[test]
    fn over_the_top_it_looks_the_other_way() {
        let mut dial = AzimuthDial {
            position: Some(400.0),
            ..Default::default()
        };
        assert_eq!(dial.looks(), Some(40.0));
        dial.backwards = true;
        assert_eq!(dial.looks(), Some(220.0));
    }

    #[test]
    fn a_finger_has_to_be_on_the_needle() {
        let azimuth = Reading {
            most: None,
            held: [None, Some(90.0)],
        };
        assert!(azimuth.grips((60.0, 5.0)));
        assert!(!azimuth.grips((0.0, 60.0)));
        assert!(!azimuth.grips((10.0, 0.0)), "that is the number");
        assert!(azimuth.takes((0.0, 60.0)), "a click can be anywhere");
        assert!(!azimuth.takes((80.0, 80.0)), "outside of the dial");
        let elevation = Reading {
            most: Some(90.0),
            held: [None, None],
        };
        assert!(!elevation.takes((0.0, 50.0)));
        assert!(!elevation.grips((50.0, 0.0)));
    }

    /// Two dials beside each other in a window of 400 by 200 pixels.
    struct Shown {
        azimuth: AzimuthDial,
        elevation: ElevationDial,
        picks: Vec<(&'static str, Pick)>,
    }

    impl Render for Shown {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            crate::reader::begin(window, cx);
            let azimuth = azimuth_dial(
                "azimuth",
                self.azimuth,
                |pick, this: &mut Self, _| {
                    this.azimuth.target = Some(pick.degrees);
                    this.picks.push(("azimuth", pick));
                },
                cx,
            );
            let elevation = elevation_dial(
                "elevation",
                self.elevation,
                |pick, this: &mut Self, _| this.picks.push(("elevation", pick)),
                cx,
            );
            let half = || div().relative().w(px(200.0)).h(px(200.0));
            row()
                .size_full()
                .child(half().child(azimuth))
                .child(half().child(elevation))
        }
    }

    fn open(cx: &mut TestAppContext) -> (gpui::Entity<Shown>, &mut VisualTestContext) {
        let (shown, cx) = cx.add_window_view(|_, _| Shown {
            azimuth: AzimuthDial {
                position: Some(100.0),
                ends: Some((0.0, 450.0)),
                width: Some(40.0),
                ..Default::default()
            },
            elevation: ElevationDial {
                position: Some(120.0),
                ends: Some((5.0, 170.0)),
                over_the_top: true,
                ..Default::default()
            },
            picks: Vec::new(),
        });
        cx.simulate_resize(size(px(400.0), px(200.0)));
        cx.run_until_parked();
        (shown, cx)
    }

    fn pick(degrees: f64, done: bool) -> Pick {
        Pick { degrees, done }
    }

    #[gpui::test]
    fn the_mouse_chooses_when_it_lets_go(cx: &mut TestAppContext) {
        let (shown, cx) = open(cx);
        let none = Modifiers::default();
        cx.simulate_mouse_down(point(px(100.0), px(160.0)), MouseButton::Left, none);
        cx.simulate_mouse_move(point(px(40.0), px(100.0)), MouseButton::Left, none);
        // Also outside of the dial.
        cx.simulate_mouse_move(point(px(100.0), px(-50.0)), MouseButton::Left, none);
        cx.simulate_mouse_up(point(px(170.0), px(100.0)), MouseButton::Left, none);
        cx.simulate_mouse_move(point(px(100.0), px(160.0)), None, none);
        // On the number, and beside the dial.
        cx.simulate_click(point(px(100.0), px(100.0)), none);
        cx.simulate_click(point(px(4.0), px(4.0)), none);
        let picks = shown.update(cx, |s, _| std::mem::take(&mut s.picks));
        let wanted = [(180.0, false), (270.0, false), (0.0, false), (90.0, true)];
        assert_eq!(picks, wanted.map(|(d, done)| ("azimuth", pick(d, done))));

        cx.simulate_click(point(px(260.0), px(60.0)), none);
        let picks = shown.update(cx, |s, _| std::mem::take(&mut s.picks));
        let wanted = [(135.0, false), (135.0, true)];
        assert_eq!(picks, wanted.map(|(d, done)| ("elevation", pick(d, done))));
    }

    #[gpui::test]
    fn the_arrow_keys_choose(cx: &mut TestAppContext) {
        let (shown, cx) = open(cx);
        cx.update(|window, cx| window.focus_next(cx));
        cx.run_until_parked();
        cx.simulate_keystrokes("right right shift-left a");
        cx.update(|window, cx| window.focus_next(cx));
        cx.run_until_parked();
        cx.simulate_keystrokes("shift-up");
        let picks = shown.update(cx, |s, _| std::mem::take(&mut s.picks));
        let wanted = [
            ("azimuth", pick(101.0, true)),
            ("azimuth", pick(102.0, true)),
            ("azimuth", pick(92.0, true)),
            ("elevation", pick(130.0, true)),
        ];
        assert_eq!(picks, wanted);
    }

    #[gpui::test]
    fn a_finger_drags_the_needle(cx: &mut TestAppContext) {
        let (shown, cx) = open(cx);
        let mut touch = |phase, x: f32, y: f32| {
            let at = point(px(x), px(y));
            cx.simulate_event(TouchDragEvent {
                phase,
                start_position: at,
                position: at,
            });
        };
        // Not on the needle, so the page can be moved there.
        touch(TouchPhase::Started, 40.0, 100.0);
        touch(TouchPhase::Moved, 100.0, 40.0);
        touch(TouchPhase::Ended, 100.0, 40.0);
        touch(TouchPhase::Started, 160.0, 105.0);
        touch(TouchPhase::Moved, 100.0, 160.0);
        touch(TouchPhase::Ended, 100.0, 160.0);
        let picks = shown.update(cx, |s, _| std::mem::take(&mut s.picks));
        let picks: Vec<_> = picks.iter().map(|p| (p.1.degrees, p.1.done)).collect();
        assert_eq!(picks, [(95.0, false), (180.0, false), (180.0, true)]);
    }
}
