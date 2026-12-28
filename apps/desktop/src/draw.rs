// SPDX-License-Identifier: MPL-2.0

//! Drawing in the units of the design, whatever size the area has.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

use gpui::{
    App, Bounds, ContentMask, Corners, FontWeight, Hsla, Path, PathBuilder, Pixels, Point,
    RenderImage, TextAlign, TextRun, Window, canvas, fill, font, point, px, rgb, size,
};

use crate::themes::theme;
use crate::words::{prelude::*, t};

pub struct Brush<'a> {
    /// Where 0, 0 is, in pixels. Exact, because it is far away on a map that shows single streets.
    origin: (f64, f64),
    pub scale: f32,
    /// Size of the area in pixels.
    pub size: (f32, f32),
    /// The upper left corner of the area.
    corner: Point<Pixels>,
    /// The whole earth is drawn several times beside each other.
    around: bool,
    window: &'a mut Window,
    cx: &'a mut App,
}

/// An element that is drawn `width` units wide.
pub fn drawing(width: f32, paint: impl FnOnce(&mut Brush) + 'static) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, cx| {
            let area = (f32::from(bounds.size.width), f32::from(bounds.size.height));
            paint(&mut Brush {
                origin: (
                    f64::from(f32::from(bounds.origin.x)),
                    f64::from(f32::from(bounds.origin.y)),
                ),
                scale: area.0 / width,
                size: area,
                corner: bounds.origin,
                around: false,
                window,
                cx,
            });
        },
    )
    .size_full()
}

/// An element that shows this part (x, y, width, height) of a larger picture completely, whatever shape it has. Space
/// that is left over shows more of the picture, or stays empty if `only` this part is wanted.
pub fn section(
    view: (f32, f32, f32, f32),
    only: bool,
    paint: impl FnOnce(&mut Brush) + 'static,
) -> impl IntoElement {
    drawing(1.0, move |b| {
        let (w, h) = b.size;
        b.scale = (w / view.2).min(h / view.3);
        b.origin.0 += f64::from((w - view.2 * b.scale) / 2.0 - view.0 * b.scale);
        b.origin.1 += f64::from((h - view.3 * b.scale) / 2.0 - view.1 * b.scale);
        let origin = b.at((view.0, view.1));
        let mask = Bounds {
            origin,
            size: size(px(view.2 * b.scale), px(view.3 * b.scale)),
        };
        let Brush {
            origin,
            scale,
            size,
            corner,
            around,
            ref mut window,
            ref mut cx,
        } = *b;
        window.with_content_mask(only.then_some(ContentMask { bounds: mask }), |window| {
            paint(&mut Brush {
                origin,
                scale,
                size,
                corner,
                around,
                window,
                cx,
            })
        });
    })
}

/// A map of the world. `view` says which place is in the middle of an area of this size, and how many pixels a degree has.
/// It goes on where it ends, so that it can be moved around the whole earth.
/// One that is `alone` does not.
pub fn globe(
    alone: bool,
    view: impl FnOnce((f32, f32)) -> ((f64, f64), f32) + 'static,
    paint: impl Fn(&mut Brush) + 'static,
) -> impl IntoElement {
    drawing(1.0, move |b| {
        let (w, h) = b.size;
        let (center, scale) = view(b.size);
        let exact = f64::from(scale);
        let wide = f64::from(w) / exact;
        let left = center.0 - wide / 2.0;
        let middle = b.origin;
        b.scale = scale;
        b.around = !alone;
        b.origin.1 += f64::from(h) / 2.0 - center.1 * exact;
        for shift in [-360.0, 0.0, 360.0] {
            // Areas that lie across an edge are drawn in one piece, up to half around the earth.
            if alone && shift != 0.0 {
                continue;
            }
            if !alone && (left > shift + 540.0 || left + wide < shift - 180.0) {
                continue;
            }
            b.origin.0 = middle.0 + (shift - left) * exact;
            paint(b);
        }
    })
}

impl Brush<'_> {
    /// So many units of a small map in units of this one, for marks that do not grow with a large map.
    pub fn mark(&self, units: f32) -> f32 {
        units * (2.5 / self.scale).min(1.0)
    }

    /// Size of names on a world map: they grow a little with a large one.
    pub fn letters(&self) -> f32 {
        12.5 * (self.scale / 3.4).clamp(1.0, 1.7)
    }

    pub fn at(&self, (x, y): (f32, f32)) -> Point<Pixels> {
        self.exactly((f64::from(x), f64::from(y)))
    }

    fn exactly(&self, (x, y): (f64, f64)) -> Point<Pixels> {
        let scale = f64::from(self.scale);
        point(
            px((self.origin.0 + x * scale) as f32),
            px((self.origin.1 + y * scale) as f32),
        )
    }

    /// A square picture with its upper left corner at this place.
    pub fn image(&mut self, (x, y): (f64, f64), side: f64, image: Arc<RenderImage>) {
        // Whole pixels, or there would be lines between pictures side by side.
        let whole = |p: Point<Pixels>| p.map(|v| v.round());
        let from = whole(self.exactly((x, y)));
        let to = whole(self.exactly((x + side, y + side)));
        let place = Bounds::from_corners(from, to);
        let _ = self
            .window
            .paint_image(place, place, Corners::default(), image, 0, false);
    }

    /// The mountains of the whole earth, light and shade over the land.
    pub fn relief(&mut self) {
        let from = self.exactly((0.0, 0.0)).map(|v| v.round());
        let to = self.exactly((360.0, 180.0)).map(|v| v.round());
        let place = Bounds::from_corners(from, to);
        if let Some(image) = relief() {
            let _ = self
                .window
                .paint_image(place, place, Corners::default(), image, 0, false);
        }
    }

    /// A picture with its upper left corner at this place, so many units wide and high.
    pub fn picture(&mut self, from: (f32, f32), size: (f32, f32), image: Arc<RenderImage>) {
        let to = self.at((from.0 + size.0, from.1 + size.1));
        let place = Bounds::from_corners(self.at(from), to);
        let _ = self
            .window
            .paint_image(place, place, Corners::default(), image, 0, false);
    }

    /// Gives back the memory of a picture that is not shown again.
    pub fn forget(&mut self, image: Arc<RenderImage>) {
        let _ = self.window.drop_image(image);
    }

    /// Areas in one color. What an even number of them covers is left out.
    pub fn areas(&mut self, parts: &[Vec<(f32, f32)>], color: impl Into<Hsla>) {
        if let Some(path) = self.area_path(parts) {
            self.window.paint_path(path, color.into());
        }
    }

    fn area_path(&self, parts: &[Vec<(f32, f32)>]) -> Option<Path> {
        let mut path = PathBuilder::fill();
        for part in parts.iter().filter(|p| p.len() > 2) {
            let points: Vec<_> = part.iter().map(|p| self.at(*p)).collect();
            path.add_polygon(&points, true);
        }
        path.build().ok()
    }

    /// The same for many corners that stay as they are: they are only prepared again when the map moves.
    pub fn kept_areas(&mut self, parts: &Rc<Vec<Vec<(f32, f32)>>>, color: impl Into<Hsla>) {
        type Key = (Rc<Vec<Vec<(f32, f32)>>>, Point<Pixels>, u32);
        thread_local! {
            static READY: RefCell<Vec<(Key, Path)>> = const { RefCell::new(Vec::new()) };
        }
        let (origin, scale) = (self.at((0.0, 0.0)), self.scale.to_bits());
        let same = |k: &Key| Rc::ptr_eq(&k.0, parts) && k.1 == origin && k.2 == scale;
        let path = READY.with_borrow_mut(|ready| {
            if let Some((_, path)) = ready.iter().find(|r| same(&r.0)) {
                return Some(path.clone());
            }
            let path = self.area_path(parts)?;
            if ready.len() > 3 {
                ready.remove(0);
            }
            ready.push(((parts.clone(), origin, scale), path.clone()));
            Some(path)
        });
        if let Some(path) = path {
            self.window.paint_path(path, color.into());
        }
    }

    /// Lines that were cut by [`crate::world::Face::line`], this wide in pixels.
    pub fn lines(&mut self, parts: &[Vec<(f32, f32)>], width: f32, color: impl Into<Hsla>) {
        self.shapes(parts, Some(width), None, color);
    }

    /// Where the mouse or the last finger is, if it is over this area.
    pub fn pointer(&self) -> Option<(f32, f32)> {
        let at = self.window.mouse_position() - self.corner;
        let (x, y) = (f32::from(at.x), f32::from(at.y));
        let inside = (0.0..self.size.0).contains(&x) && (0.0..self.size.1).contains(&y);
        inside.then_some((x / self.scale, y / self.scale))
    }

    /// What can be seen, in units: left, top, right and bottom.
    pub fn seen(&self) -> [f32; 4] {
        let left =
            ((f64::from(f32::from(self.corner.x)) - self.origin.0) / f64::from(self.scale)) as f32;
        let top =
            ((f64::from(f32::from(self.corner.y)) - self.origin.1) / f64::from(self.scale)) as f32;
        let (w, h) = self.size;
        [left, top, left + w / self.scale, top + h / self.scale]
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: impl Into<Hsla>) {
        let bounds = Bounds {
            origin: self.at((x, y)),
            size: size(px(w * self.scale), px(h * self.scale)),
        };
        self.window.paint_quad(fill(bounds, color.into()));
    }

    /// Straight lines between points; filled, or as a line of this width in pixels.
    pub fn shape(&mut self, points: &[(f32, f32)], line: Option<f32>, color: impl Into<Hsla>) {
        self.shapes(&[points.to_vec()], line, None, color);
    }

    pub fn shapes(
        &mut self,
        parts: &[Vec<(f32, f32)>],
        line: Option<f32>,
        dash: Option<f32>,
        color: impl Into<Hsla>,
    ) {
        let whole;
        let parts = match (self.around && parts.len() > 1, line) {
            (false, _) => parts,
            (true, Some(_)) => {
                whole = stitched(parts);
                &whole
            }
            (true, None) => {
                whole = vec![unrolled(parts)];
                &whole
            }
        };
        let mut path = line.map_or_else(PathBuilder::fill, |w| PathBuilder::stroke(px(w)));
        if let Some(dash) = dash {
            path = path.dash_array(&[px(dash), px(dash)]);
        }
        for part in parts.iter().filter(|p| p.len() > 1) {
            for (i, p) in part.iter().enumerate() {
                let p = self.at(*p);
                if i == 0 {
                    path.move_to(p)
                } else {
                    path.line_to(p)
                }
            }
        }
        if let Ok(path) = path.build() {
            self.window.paint_path(path, color.into());
        }
    }

    pub fn circle(
        &mut self,
        center: (f32, f32),
        radius: f32,
        line: Option<f32>,
        color: impl Into<Hsla>,
    ) {
        self.ellipse(center, (radius, radius), 0.0, line, color);
    }

    pub fn ellipse(
        &mut self,
        center: (f32, f32),
        radius: (f32, f32),
        turn: f32,
        line: Option<f32>,
        color: impl Into<Hsla>,
    ) {
        let points: Vec<_> = (0..=96)
            .map(|i| {
                let (sin, cos) = (i as f32 * std::f32::consts::TAU / 96.0).sin_cos();
                let (x, y) = (radius.0 * cos, radius.1 * sin);
                (
                    center.0 + x * turn.cos() - y * turn.sin(),
                    center.1 + x * turn.sin() + y * turn.cos(),
                )
            })
            .collect();
        self.shape(&points, line, color);
    }

    /// `at` is where the letters stand, `height` their size in pixels. `edge` is a color around them.
    pub fn text(
        &mut self,
        text: &str,
        at: (f32, f32),
        height: f32,
        align: TextAlign,
        color: u32,
        edge: Option<u32>,
    ) {
        let at = self.at(at);
        let text = t(text.to_string());
        let shape = |color: u32| {
            let run = TextRun {
                len: text.len(),
                font: gpui::Font {
                    weight: FontWeight::NORMAL,
                    ..font(theme().font.clone())
                },
                color: rgb(color).into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            self.window
                .text_system()
                .shape_line(text.clone(), px(height), &[run], None)
        };
        let line = shape(color);
        let x = match align {
            TextAlign::Left => at.x,
            TextAlign::Center => at.x - line.width() / 2.0,
            TextAlign::Right => at.x - line.width(),
        };
        let origin = point(x, at.y - px(height));
        let around = edge.map(shape);
        if let Some(around) = around {
            for (dx, dy) in [
                (-1.5, 0.0),
                (1.5, 0.0),
                (0.0, -1.5),
                (0.0, 1.5),
                (-1.0, -1.0),
                (1.0, 1.0),
                (-1.0, 1.0),
                (1.0, -1.0),
            ] {
                let _ = around.paint(
                    origin + point(px(dx), px(dy)),
                    px(height * 4.0 / 3.0),
                    TextAlign::Left,
                    None,
                    self.window,
                    self.cx,
                );
            }
        }
        let _ = line.paint(
            origin,
            px(height * 4.0 / 3.0),
            TextAlign::Left,
            None,
            self.window,
            self.cx,
        );
    }

    /// The continents. One unit is one degree, with 180° west and the north pole at 0, 0.
    pub fn land(&mut self, color: u32, coast: Option<u32>) {
        let origin = self.exactly((0.0, 0.0));
        type Key = (Point<Pixels>, u32);
        /// Lines that begin outside of the window may still reach into it.
        const EDGE: f32 = 8.0;
        /// Asia is in the outline once more, left of the edge. Beside another copy of the earth it would lie over that.
        const AGAIN: f32 = -20.0;
        thread_local! {
            // Preparing the outline takes a while, and the maps rarely move.
            static READY: RefCell<Vec<(Key, Path, Option<Path>)>> = const { RefCell::new(Vec::new()) };
        }
        let key = (origin, self.scale.to_bits());
        READY.with_borrow_mut(|ready| {
            if !ready
                .iter()
                .any(|r| r.0 == key && r.2.is_some() == coast.is_some())
            {
                // Enlarged, most of the earth is outside.
                let seen = |part: &&Vec<(f32, f32)>| {
                    let within = |low: f32, high: f32, start: Pixels, whole: f32| {
                        let start = f32::from(start);
                        start + high * self.scale > -EDGE && start + low * self.scale < whole + EDGE
                    };
                    let range = |pick: fn(&(f32, f32)) -> f32| {
                        part.iter()
                            .map(pick)
                            .fold((f32::MAX, f32::MIN), |r, v| (r.0.min(v), r.1.max(v)))
                    };
                    let ((left, right), (top, bottom)) = (range(|p| p.0), range(|p| p.1));
                    let window = self.window.viewport_size();
                    !(self.around && left < AGAIN)
                        && within(left, right, origin.x, f32::from(window.width))
                        && within(top, bottom, origin.y, f32::from(window.height))
                };
                let build = |mut path: PathBuilder| {
                    for part in outline().iter().filter(seen) {
                        path.add_polygon(
                            &part.iter().map(|p| self.at(*p)).collect::<Vec<_>>(),
                            true,
                        );
                    }
                    path.build().ok()
                };
                let Some(area) = build(PathBuilder::fill()) else {
                    return;
                };
                let line = coast.and_then(|_| build(PathBuilder::stroke(px(0.7))));
                // Two maps at most are on a screen, one of them three times beside itself; the rest are old sizes.
                if ready.len() > 5 {
                    ready.remove(0);
                }
                ready.push((key, area, line));
            }
            if let Some((_, area, line)) = ready
                .iter()
                .find(|r| r.0 == key && r.2.is_some() == coast.is_some())
            {
                self.window.paint_path(area.clone(), rgb(color));
                if let (Some(line), Some(coast)) = (line, coast) {
                    self.window.paint_path(line.clone(), rgb(coast));
                }
            }
        });
    }
}

/// Lines that were cut where the map ends, each one longer by a piece so that they meet the other side.
fn stitched(parts: &[Vec<(f32, f32)>]) -> Vec<Vec<(f32, f32)>> {
    let mut all = parts.to_vec();
    for i in 1..parts.len() {
        let (Some(end), Some(start)) = (parts[i - 1].last(), parts[i].first()) else {
            continue;
        };
        let shift = if end.0 > start.0 { 360.0 } else { -360.0 };
        // Others only end there and have nothing to do with each other.
        if (start.0 + shift - end.0).abs() > 30.0 || (start.1 - end.1).abs() > 30.0 {
            continue;
        }
        all[i - 1].push((start.0 + shift, start.1));
        all[i].insert(0, (end.0 - shift, end.1));
    }
    all
}

/// An area that was cut where the map ends as one piece, which may reach over the edge.
fn unrolled(parts: &[Vec<(f32, f32)>]) -> Vec<(f32, f32)> {
    let mut all: Vec<(f32, f32)> = Vec::new();
    for &(x, y) in parts.iter().flatten() {
        let near = |last: &(f32, f32)| x + ((last.0 - x) / 360.0).round() * 360.0;
        all.push((all.last().map_or(x, near), y));
    }
    // Once around the earth there is a pole inside.
    if let (Some(start), Some(end)) = (all.first().copied(), all.last().copied())
        && (end.0 - start.0).abs() > 180.0
    {
        let pole = if start.1 < 90.0 { 0.0 } else { 180.0 };
        all.extend([(end.0, pole), (start.0, pole)]);
    }
    all
}

/// The picture has this gray where the ground is flat.
const FLAT: f32 = 206.0;

/// The mountains as light and shade that fits to land of any color. Prepared at the first use.
fn relief() -> Option<Arc<RenderImage>> {
    static RELIEF: OnceLock<Option<Arc<RenderImage>>> = OnceLock::new();
    let load = || {
        let picture = image::load_from_memory(include_bytes!("../assets/relief.jpg")).ok()?;
        let shade = |gray: u8| {
            let slope = f32::from(gray) - FLAT;
            // The picture was pressed together, which leaves traces beside the coasts.
            let strong = ((slope.abs() - 2.0).max(0.0) * 3.0).min(190.0) as u8;
            let tone = if slope > 0.0 { 255 } else { 0 };
            image::Rgba([tone, tone, tone, strong])
        };
        let gray = picture.into_luma8();
        let shades = image::RgbaImage::from_fn(gray.width(), gray.height(), |x, y| {
            shade(gray.get_pixel(x, y).0[0])
        });
        Some(Arc::new(RenderImage::new(vec![image::Frame::new(shades)])))
    };
    RELIEF.get_or_init(load).clone()
}

/// The land without Antarctica.
pub fn outline() -> &'static [Vec<(f32, f32)>] {
    static LAND: OnceLock<Vec<Vec<(f32, f32)>>> = OnceLock::new();
    LAND.get_or_init(|| rings(include_str!("../assets/land.txt")))
}

/// Reads one polygon per line, in tenths of a degree.
pub fn rings(text: &str) -> Vec<Vec<(f32, f32)>> {
    let number = |text: &str| text.parse::<f32>().map(|n| n / 10.0).ok();
    let corner = |text: &str| {
        let (x, y) = text.split_once(',')?;
        Some((number(x)?, number(y)?))
    };
    let ring = |line: &str| line.split(' ').filter_map(corner).collect();
    text.lines().map(ring).collect()
}

#[cfg(test)]
mod tests {
    use super::{stitched, unrolled};
    #[test]
    fn reads_the_whole_map() {
        let land = super::outline();
        assert_eq!(land.len(), 119);
        assert!(land.iter().all(|p| p.len() > 2));
        // Land that crosses 180° is there twice, once at each edge, and is cut off when it is drawn.
        assert!(
            land.iter()
                .flatten()
                .all(|p| (-200.0..=380.0).contains(&p.0) && (0.0..=180.0).contains(&p.1))
        );
    }

    #[test]
    fn has_a_picture_of_the_mountains() {
        let relief = super::relief().unwrap();
        let size = relief.size(0);
        assert_eq!((size.width.0, size.height.0), (2048, 1024));
        let bytes = relief.as_bytes(0).unwrap();
        let shade = |east: usize, north: usize| {
            let (x, y) = ((180 + east) * 2048 / 360, (90 - north) * 1024 / 180);
            let part = (0..100).map(|i| (y + i / 10) * 2048 + x + i % 10);
            part.map(|p| u32::from(bytes[p * 4 + 3])).sum::<u32>()
        };
        // The Himalayas, and the sea south of India.
        assert!(shade(86, 28) > 1000 && shade(80, 0) == 0);
    }

    #[test]
    fn a_line_goes_on_at_the_other_side_of_the_map() {
        let parts = [
            vec![(350.0, 40.0), (358.0, 41.0)],
            vec![(4.0, 42.0), (12.0, 43.0)],
        ];
        let whole = stitched(&parts);
        assert_eq!(whole[0].last(), Some(&(364.0, 42.0)));
        assert_eq!(whole[1].first(), Some(&(-2.0, 41.0)));
        // These two do not belong together.
        let apart = [vec![(100.0, 40.0)], vec![(120.0, 42.0)]];
        assert_eq!(stitched(&apart), apart);
    }

    #[test]
    fn an_area_across_the_edge_is_one_piece() {
        let parts = [vec![(350.0, 40.0), (358.0, 60.0)], vec![(4.0, 50.0)]];
        let whole = [(350.0, 40.0), (358.0, 60.0), (364.0, 50.0)];
        assert_eq!(unrolled(&parts), whole);
        // With the north pole inside.
        let first = vec![(10.0, 20.0), (130.0, 20.0), (250.0, 20.0), (359.0, 20.0)];
        let around = [first, vec![(10.0, 20.0)]];
        assert_eq!(unrolled(&around)[5..], [(370.0, 0.0), (10.0, 0.0)]);
    }
}
