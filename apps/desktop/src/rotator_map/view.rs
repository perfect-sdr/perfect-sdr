// SPDX-License-Identifier: MPL-2.0

//! From places on the earth to pixels of the two maps of the rotator and back.

use perfect_sdr_orbit::Location;

use crate::card::art;
use crate::rotor::bearing;

/// Pixels around the great-circle map for the names of the directions.
const RIM: f64 = 24.0;
/// The radius of the earth in km, as in the logbook.
const EARTH: f64 = 6371.0;
/// Ten times as large as the whole world is the most.
pub const LARGEST: f64 = 10.0;

pub type Spot = (f64, f64);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Kind {
    /// The whole world, twice as wide as high.
    #[default]
    World,
    /// Every direction and distance from the own station is right.
    GreatCircle,
}

pub fn place(latitude: f64, longitude: f64) -> Location {
    Location {
        latitude,
        longitude: (longitude + 180.0).rem_euclid(360.0) - 180.0,
        height: 0.0,
    }
}

/// How far it is from one place to another in degrees of the earth, of which 180 lead to the other side.
pub fn far(from: &Location, to: &Location) -> f64 {
    art::way(pair(from), pair(to)).0.to_degrees()
}

pub fn km(degrees: f64) -> f64 {
    degrees.to_radians() * EARTH
}

/// The place so many degrees of the earth away in this direction.
pub fn beyond(from: &Location, far: f64, direction: f64) -> Location {
    let (sin, cos) = from.latitude.to_radians().sin_cos();
    let (away, back) = far.to_radians().sin_cos();
    let (east, north) = direction.to_radians().sin_cos();
    let latitude = (sin * back + cos * away * north).clamp(-1.0, 1.0).asin();
    // Also right at the poles.
    let turn = (east * away).atan2(cos * back - sin * away * north);
    place(latitude.to_degrees(), from.longitude + turn.to_degrees())
}

fn pair(place: &Location) -> (f64, f64) {
    (place.longitude, place.latitude)
}

/// The place on the opposite side of the earth.
pub fn other_side(of: &Location) -> Location {
    place(-of.latitude, of.longitude + 180.0)
}

/// Where the sun stands straight above at a time in seconds since 1970, to a twentieth of a degree. The short formulas
/// for the sun from the Astronomical Almanac.
pub fn sun(time: f64) -> Location {
    // Days since noon of 1 January 2000.
    let days = time / 86_400.0 - 10_957.5;
    let mean = 280.460 + 0.985_647_4 * days;
    let anomaly = (357.528 + 0.985_600_3 * days).to_radians();
    let along = mean + 1.915 * anomaly.sin() + 0.020 * (2.0 * anomaly).sin();
    let along = along.to_radians();
    let tilt = (23.439 - 0.000_000_4 * days).to_radians();
    let ascension = (tilt.cos() * along.sin()).atan2(along.cos()).to_degrees();
    let latitude = (tilt.sin() * along.sin()).asin().to_degrees();
    // How far the earth has turned.
    let turned = 280.460_618_37 + 360.985_647_366_29 * days;
    place(latitude, ascension - turned)
}

/// Where something is on the great-circle map: to the right and down, in parts of the radius.
pub fn on_disc(home: &Location, turn: f64, to: &Location) -> Spot {
    let r = far(home, to) / 180.0;
    let (sin, cos) = (bearing(home, to) + turn).to_radians().sin_cos();
    (r * sin, -r * cos)
}

/// What the map shows. Everything that turns a pointer into a place is here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub kind: Kind,
    /// Width and height of the area in pixels.
    pub size: (f64, f64),
    pub home: Location,
    /// How far the great-circle map is turned clockwise, in degrees.
    pub turn: f64,
    /// 1 is the whole world, up to [`LARGEST`].
    pub zoom: f64,
    /// What is in the middle of the area: longitude and latitude on the world map, and parts of the radius to the right
    /// and down on the great-circle map.
    pub middle: Spot,
}

impl View {
    /// Pixels for a degree at the middle of the map.
    pub fn scale(&self) -> f64 {
        let (w, h) = self.size;
        match self.kind {
            Kind::World => (w / 360.0).min(h / 180.0).max(1e-3) * self.zoom,
            Kind::GreatCircle => self.radius() / 180.0,
        }
    }

    /// Radius of the great-circle map in pixels.
    pub fn radius(&self) -> f64 {
        (self.size.0.min(self.size.1) / 2.0 - RIM).max(1.0) * self.zoom
    }

    /// The own station on the great-circle map.
    pub fn center(&self) -> Spot {
        let r = self.radius();
        let (w, h) = self.size;
        (w / 2.0 - self.middle.0 * r, h / 2.0 - self.middle.1 * r)
    }

    /// A place of the world map in pixels. The longitude can be beyond 180°, for lines around the earth.
    pub fn flat(&self, longitude: f64, latitude: f64) -> Spot {
        let scale = self.scale();
        (
            self.size.0 / 2.0 + (longitude - self.middle.0) * scale,
            self.size.1 / 2.0 + (self.middle.1 - latitude) * scale,
        )
    }

    /// A part of the great-circle map in pixels, see [`on_disc`].
    pub fn round(&self, (x, y): Spot) -> Spot {
        let ((cx, cy), r) = (self.center(), self.radius());
        (cx + x * r, cy + y * r)
    }

    /// Where a place is in the area. On the world map this is the one that is closest to the middle.
    pub fn spot(&self, to: &Location) -> Spot {
        match self.kind {
            Kind::World => {
                let turn = (to.longitude - self.middle.0 + 180.0).rem_euclid(360.0) - 180.0;
                self.flat(self.middle.0 + turn, to.latitude)
            }
            Kind::GreatCircle => self.round(on_disc(&self.home, self.turn, to)),
        }
    }

    /// The part of the area with the map in it: left, top, right and bottom.
    pub fn edges(&self) -> [f64; 4] {
        let (w, h) = self.size;
        if self.kind == Kind::GreatCircle {
            return [0.0, 0.0, w, h];
        }
        let scale = self.scale();
        let half = ((180.0 * scale).min(w / 2.0), (90.0 * scale).min(h / 2.0));
        [
            w / 2.0 - half.0,
            h / 2.0 - half.1,
            w / 2.0 + half.0,
            h / 2.0 + half.1,
        ]
    }

    /// The place on the earth at this place of the area.
    pub fn place(&self, (x, y): Spot) -> Option<Location> {
        let [left, top, right, bottom] = self.edges();
        if !(left..=right).contains(&x) || !(top..=bottom).contains(&y) {
            return None;
        }
        match self.kind {
            Kind::World => {
                let scale = self.scale();
                let longitude = self.middle.0 + (x - self.size.0 / 2.0) / scale;
                let latitude = self.middle.1 - (y - self.size.1 / 2.0) / scale;
                (latitude.abs() <= 90.0 + 1e-9)
                    .then(|| place(latitude.clamp(-90.0, 90.0), longitude))
            }
            Kind::GreatCircle => {
                let ((cx, cy), r) = (self.center(), self.radius());
                let (x, y) = ((x - cx) / r, (y - cy) / r);
                let far = x.hypot(y);
                let direction = x.atan2(-y).to_degrees() - self.turn;
                (far <= 1.0).then(|| beyond(&self.home, far * 180.0, direction))
            }
        }
    }

    /// Keeps the map in the area.
    pub fn fit(mut self) -> Self {
        self.zoom = self.zoom.clamp(1.0, LARGEST);
        let (w, h) = self.size;
        match self.kind {
            Kind::World => {
                let room = (90.0 - h / 2.0 / self.scale()).max(0.0);
                self.middle.0 = (self.middle.0 + 180.0).rem_euclid(360.0) - 180.0;
                self.middle.1 = self.middle.1.clamp(-room, room);
            }
            Kind::GreatCircle => {
                let r = self.radius();
                let room = |size: f64| (1.0 - (size / 2.0 - RIM) / r).max(0.0);
                let (across, down) = (room(w), room(h));
                self.middle.0 = self.middle.0.clamp(-across, across);
                self.middle.1 = self.middle.1.clamp(-down, down);
            }
        }
        self
    }

    /// Moves the map along with the pointer by so many pixels.
    pub fn pan(mut self, (dx, dy): Spot) -> Self {
        match self.kind {
            Kind::World => {
                let scale = self.scale();
                self.middle.0 -= dx / scale;
                self.middle.1 += dy / scale;
            }
            Kind::GreatCircle => {
                let r = self.radius();
                self.middle.0 -= dx / r;
                self.middle.1 -= dy / r;
            }
        }
        self.fit()
    }

    /// Makes the map larger or smaller. What is at this place of the area stays there.
    pub fn zoom_to(self, zoom: f64, at: Spot) -> Self {
        let new = Self {
            zoom: zoom.clamp(1.0, LARGEST),
            ..self
        };
        let grown = new.radius_or_scale() / self.radius_or_scale();
        let (x, y) = (at.0 - self.size.0 / 2.0, at.1 - self.size.1 / 2.0);
        // As if the map had been moved by what the place under the pointer would have gone away.
        new.pan((x - x * grown, y - y * grown))
    }

    fn radius_or_scale(&self) -> f64 {
        match self.kind {
            Kind::World => self.scale(),
            Kind::GreatCircle => self.radius(),
        }
    }
}

/// Points of a curve from `from` to `to`, close enough together that it looks round. `at` gives the point for a number
/// between them; `step` is how far apart two points may be.
pub fn bend(from: f64, to: f64, step: f64, at: &impl Fn(f64) -> Spot, out: &mut Vec<Spot>) {
    fn halve(
        (a, start): (f64, Spot),
        (b, end): (f64, Spot),
        step: f64,
        left: u8,
        at: &impl Fn(f64) -> Spot,
        out: &mut Vec<Spot>,
    ) {
        if left > 0 && (end.0 - start.0).hypot(end.1 - start.1) > step {
            let middle = (a + b) / 2.0;
            let point = at(middle);
            halve((a, start), (middle, point), step, left - 1, at, out);
            halve((middle, point), (b, end), step, left - 1, at, out);
        } else {
            out.push(end);
        }
    }
    let start = at(from);
    if out.is_empty() {
        out.push(start);
    }
    halve((from, start), (to, at(to)), step, 14, at, out);
}

/// Longitudes that go on beyond 180° instead of jumping to the other edge of the map.
pub fn unrolled(places: impl IntoIterator<Item = Location>) -> Vec<Spot> {
    let mut all: Vec<Spot> = Vec::new();
    for to in places {
        let near = |last: &Spot| to.longitude + ((last.0 - to.longitude) / 360.0).round() * 360.0;
        all.push((all.last().map_or(to.longitude, near), to.latitude));
    }
    all
}

/// The area between two great circles from a place to the other side of the earth, as longitudes and latitudes that go on
/// beyond 180°. It is what an antenna with this opening angle covers.
pub fn lobe(home: &Location, direction: f64, width: f64) -> Vec<Spot> {
    let side = |by: f64| (0..=180).map(move |i| beyond(home, f64::from(i), direction + by));
    let half = width.clamp(1.0, 179.0) / 2.0;
    let mut ring = unrolled(side(-half).chain(side(half).rev()));
    // Once around the earth there is a pole inside.
    let (start, end) = (ring[0], ring[ring.len() - 1]);
    if (end.0 - start.0).abs() > 180.0 {
        let pole = 90.0f64.copysign(direction.to_radians().cos());
        ring.extend([(end.0, pole), (start.0, pole)]);
    }
    ring
}

/// The dark half of the world map from -180° to 180°, with the sun above this place. The first and the last point are
/// at the pole where it is night.
pub fn night(sun: &Location) -> Vec<Spot> {
    // Twice a year both poles are at the edge.
    let tilt = sun.latitude.abs().max(0.01).copysign(sun.latitude);
    let tilt = tilt.to_radians().tan();
    let pole = -90.0f64.copysign(tilt);
    let edge = |longitude: f64| {
        let away = (longitude - sun.longitude).to_radians().cos();
        (longitude, (-away / tilt).atan().to_degrees())
    };
    let mut ring = vec![(-180.0, pole)];
    ring.extend((0..=360).map(|i| edge(f64::from(i) - 180.0)));
    ring.push((180.0, pole));
    ring
}

#[cfg(test)]
mod tests {
    use std::f64::consts::PI;

    use super::*;

    const ISTANBUL: (f64, f64) = (41.0, 29.0);
    const CITIES: [(f64, f64); 9] = [
        (50.1, 8.7),
        (40.7, -74.0),
        (35.7, 139.7),
        (-33.9, 151.2),
        (-34.6, -58.4),
        (64.1, -21.9),
        // Beside the date line, on both sides.
        (-18.1, 178.4),
        (-13.8, -171.8),
        // Close to the other side of the earth.
        (-40.5, -150.0),
    ];

    fn at((latitude, longitude): (f64, f64)) -> Location {
        place(latitude, longitude)
    }

    fn view(kind: Kind) -> View {
        View {
            kind,
            size: (900.0, 620.0),
            home: at(ISTANBUL),
            turn: 0.0,
            zoom: 1.0,
            middle: (0.0, 0.0),
        }
    }

    fn views() -> Vec<View> {
        let round = view(Kind::GreatCircle);
        vec![
            view(Kind::World),
            view(Kind::World).zoom_to(1.6, (600.0, 200.0)),
            view(Kind::World).pan((-700.0, 0.0)),
            round,
            View {
                turn: 150.0,
                ..round
            },
            View {
                home: at((-45.0, 170.0)),
                turn: 180.0,
                ..round
            },
        ]
    }

    #[test]
    fn there_and_back_is_the_same_place() {
        for view in views() {
            for city in CITIES.map(at) {
                let spot = view.spot(&city);
                let Some(back) = view.place(spot) else {
                    let [left, top, right, bottom] = view.edges();
                    let (x, y) = spot;
                    assert!(x < left || x > right || y < top || y > bottom, "{view:?}");
                    continue;
                };
                assert!(far(&city, &back) < 1e-5, "{view:?} {city:?} {back:?}");
            }
        }
    }

    #[test]
    fn a_click_gives_the_direction_the_rotator_turns_to() {
        for view in views().into_iter().filter(|v| v.zoom == 1.0) {
            for city in CITIES.map(at) {
                let (x, y) = view.spot(&city);
                // As exact as a mouse.
                let clicked = view.place((x.round(), y.round())).unwrap();
                let (wanted, got) = (bearing(&view.home, &city), bearing(&view.home, &clicked));
                let off = (got - wanted + 180.0).rem_euclid(360.0) - 180.0;
                let distance = far(&view.home, &city);
                // The same pixel is a large angle close to the station and close to the other side.
                let most = 1.2 / distance.to_radians().sin().max(0.02);
                assert!(off.abs() < most, "{view:?} {city:?}: {got} is not {wanted}");
            }
        }
    }

    #[test]
    fn directions_from_the_middle_are_right() {
        let mut view = view(Kind::GreatCircle);
        for turn in [0.0, 30.0, 270.0] {
            view.turn = turn;
            let (cx, cy) = view.center();
            assert_eq!((cx, cy), (450.0, 310.0));
            for city in CITIES.map(at) {
                let (x, y) = view.spot(&city);
                let seen = (x - cx).atan2(cy - y).to_degrees() - turn;
                let off = (seen - bearing(&view.home, &city) + 180.0).rem_euclid(360.0) - 180.0;
                assert!(off.abs() < 1e-6);
                let part = (x - cx).hypot(y - cy) / view.radius();
                assert!((part - far(&view.home, &city) / 180.0).abs() < 1e-9);
            }
        }
    }

    #[test]
    fn knows_the_poles_the_date_line_and_the_other_side() {
        let round = view(Kind::GreatCircle);
        let north = round.spot(&place(90.0, 0.0));
        assert!((north.0 - 450.0).abs() < 1e-6 && north.1 < 310.0);
        let back = round.place(north).unwrap();
        assert!(back.latitude > 89.999);
        let other = other_side(&round.home);
        assert!((other.latitude + 41.0).abs() < 1e-9 && (other.longitude + 151.0).abs() < 1e-9);
        let (x, y) = round.spot(&other);
        let edge = (x - 450.0).hypot(y - 310.0);
        assert!((edge - round.radius()).abs() < 1e-3);
        // Outside of the earth.
        assert_eq!(round.place((450.0 + round.radius() + 2.0, 310.0)), None);

        let world = view(Kind::World);
        assert_eq!(world.spot(&place(0.0, 0.0)), (450.0, 310.0));
        assert_eq!(world.spot(&place(90.0, 0.0)), (450.0, 85.0));
        assert_eq!(world.place((450.0, 84.0)), None);
        // Moved so that the date line is in the middle.
        let moved = world.pan((-450.0, 0.0));
        let (west, east) = (
            moved.spot(&place(0.0, 179.0)),
            moved.spot(&place(0.0, -179.0)),
        );
        assert!((east.0 - west.0 - 5.0).abs() < 1e-6, "{west:?} {east:?}");
        let there = moved.place(east).unwrap();
        assert!((there.longitude + 179.0).abs() < 1e-6);
    }

    #[test]
    fn a_station_at_a_pole_has_a_map_too() {
        let mut view = view(Kind::GreatCircle);
        view.home = place(-90.0, 0.0);
        for city in CITIES.map(at) {
            let back = view.place(view.spot(&city)).unwrap();
            assert!(far(&city, &back) < 1e-5, "{city:?} {back:?}");
        }
    }

    #[test]
    fn what_is_under_the_pointer_stays_there() {
        for view in views() {
            let pointer = view.spot(&at((50.1, 8.7)));
            let Some(before) = view.place(pointer) else {
                continue;
            };
            let large = view.zoom_to(6.0, pointer);
            assert_eq!(large.zoom, 6.0);
            let after = large.place(pointer).unwrap();
            assert!(far(&before, &after) < 1e-6, "{before:?} {after:?}");
        }
    }

    #[test]
    fn stays_in_the_area_and_between_the_smallest_and_the_largest() {
        for kind in [Kind::World, Kind::GreatCircle] {
            let view = view(kind);
            assert_eq!(view.zoom_to(99.0, (0.0, 0.0)).zoom, LARGEST);
            let small = view.zoom_to(5.0, (30.0, 40.0)).zoom_to(0.1, (700.0, 80.0));
            assert_eq!(small.zoom, 1.0);
            assert_eq!(small.middle.1, 0.0);
            let down = view.zoom_to(4.0, (450.0, 310.0)).pan((0.0, -1e6));
            let south = match kind {
                Kind::World => down.flat(0.0, -90.0).1,
                Kind::GreatCircle => down.center().1 + down.radius() + RIM,
            };
            assert!((south - 620.0).abs() < 1e-6, "{kind:?} {south}");
        }
    }

    #[test]
    fn knows_where_the_sun_is() {
        // Equinox of 20 March 2026, 14:46 UTC: above the equator.
        let equinox = sun(1_774_017_960.0);
        assert!(equinox.latitude.abs() < 0.02, "{equinox:?}");
        // At noon in Greenwich on 21 June 2026 it is as far north as it gets, and 1.9 minutes late.
        let summer = sun(1_782_043_200.0);
        assert!((summer.latitude - 23.436).abs() < 0.02, "{summer:?}");
        assert!((summer.longitude - 0.47).abs() < 0.1, "{summer:?}");
        // On 3 November 2026 it is 16.4 minutes early.
        let early = sun(1_793_707_200.0);
        assert!((early.longitude + 4.1).abs() < 0.1, "{early:?}");
    }

    #[test]
    fn the_night_is_the_half_without_the_sun() {
        for time in [1_782_043_200.0, 1_774_017_960.0, 1_798_100_000.0] {
            let sun = sun(time);
            for (longitude, latitude) in &night(&sun)[1..362] {
                let away = far(&sun, &place(*latitude, *longitude));
                assert!((away - 90.0).abs() < 0.05, "{away}");
            }
            let (_, pole) = night(&sun)[0];
            assert!(far(&sun, &place(pole, 0.0)) >= 90.0);
        }
    }

    #[test]
    fn the_beam_goes_over_the_pole_and_around_the_earth() {
        let home = at(ISTANBUL);
        // To the west nothing special is in the way.
        let west = lobe(&home, 270.0, 30.0);
        assert_eq!(west.len(), 362);
        // With the pole inside, the area reaches to the upper edge of the map.
        let north = lobe(&home, 5.0, 40.0);
        assert_eq!(north.len(), 364);
        assert_eq!((north[362].1, north[363].1), (90.0, 90.0));
        assert!((north[362].0 - north[363].0).abs() > 359.0);
        let south = lobe(&home, 180.0, 40.0);
        assert_eq!(south[363].1, -90.0);
        for ring in [west, north, south] {
            for pair in ring[..362].windows(2) {
                assert!((pair[0].0 - pair[1].0).abs() <= 180.0);
            }
        }
    }

    #[test]
    fn a_curve_gets_points_where_it_needs_them() {
        let circle = |t: f64| {
            let (sin, cos) = t.sin_cos();
            (sin, cos)
        };
        let mut points = Vec::new();
        bend(0.0, PI, 0.1, &circle, &mut points);
        assert!(points.len() > 31);
        for pair in points.windows(2) {
            assert!((pair[0].0 - pair[1].0).hypot(pair[0].1 - pair[1].1) <= 0.1);
        }
    }
}
