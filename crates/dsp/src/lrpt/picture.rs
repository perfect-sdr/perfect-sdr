// SPDX-License-Identifier: MPL-2.0

//! From frames to packets, from packets to strips of the picture, and from those to something to look at.

use std::sync::Arc;

use super::jpeg::{self, PIXELS, SIDE};

/// Pixels beside each other, as the satellite sends them.
pub const WIDE: usize = 1568;
/// Lines in a strip.
pub const HIGH: usize = SIDE;
/// Squares in a packet, and packets beside each other in a strip.
pub(super) const SQUARES: usize = 14;
pub(super) const PACKETS: usize = WIDE / SIDE / SQUARES;
/// The packets of a strip: three channels and one about the satellite.
pub(super) const ROUND: i64 = 3 * PACKETS as i64 + 1;
/// The number of the first channel among all kinds of packets.
pub(super) const FIRST_KIND: u16 = 64;
/// More than any pass has.
const MOST_STRIPS: usize = 2_000;
/// Where the packets begin in a frame.
pub(super) const HEAD: usize = 10;
/// Bytes of a packet before the squares.
pub(super) const PACKET_HEAD: usize = 20;

/// The scanner looks this far to each side, in degrees.
const SCAN: f32 = 54.0;
/// How high Meteor flies, and the radius of the earth, in km.
const HEIGHT: f32 = 820.0;
const EARTH: f32 = 6371.0;
/// How far the satellite gets while the scanner makes a line, in km over ground.
const LINE: f32 = 1.02;

/// What the scanner sees, 1 to 6.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Channel(pub u8);

impl Channel {
    pub const ALL: [Channel; 6] = [
        Channel(1),
        Channel(2),
        Channel(3),
        Channel(4),
        Channel(5),
        Channel(6),
    ];

    pub fn label(self) -> &'static str {
        match self.0 {
            1 => "Visible light",
            2 => "Near infrared",
            3 => "Snow and ice (1.7 µm)",
            4 => "Infrared (3.8 µm)",
            5 => "Heat (11 µm)",
            _ => "Heat (12 µm)",
        }
    }

    /// It shows warmth and not the light of the sun, so it works at night too.
    pub fn is_heat(self) -> bool {
        self.0 > 3
    }

    fn index(self) -> usize {
        self.0 as usize - 1
    }
}

/// Eight lines of all channels.
#[derive(Clone, Debug, Default)]
pub struct Strip {
    /// [`WIDE`] times [`HIGH`] pixels each.
    pixels: [Option<Vec<u8>>; 6],
    /// Which of the packets arrived, as bits.
    known: [u16; 6],
}

#[cfg(test)]
impl Strip {
    pub(super) fn pixels(&self, channel: Channel) -> Option<&[u8]> {
        self.pixels[channel.index()].as_deref()
    }

    pub(super) fn has(&self, channel: Channel, place: usize) -> bool {
        self.known[channel.index()] >> place & 1 == 1
    }
}

/// Everything received of a pass. Copies share what they have in common.
#[derive(Clone, Debug, Default)]
pub struct Picture {
    strips: Vec<Arc<Strip>>,
    /// The number of the packet that begins the first strip, and its channel.
    origin: Option<(i64, u8)>,
    /// The number of the last packet, goes on after 16383.
    last: Option<i64>,
    /// The packet that goes on in the next frame, with the number of that frame.
    open: Vec<u8>,
    next: Option<u32>,
}

/// What can be seen of a picture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    /// Colors by day, warmth at night.
    #[default]
    Auto,
    Color,
    Only(Channel),
}

/// A picture for a screen or a file.
#[derive(Clone, Debug)]
pub struct Drawn {
    pub width: usize,
    pub height: usize,
    /// Red, green and blue.
    pub pixels: Arc<Vec<u8>>,
}

impl Picture {
    /// Takes a frame without its checks.
    pub(super) fn frame(&mut self, frame: &[u8]) {
        // Frames without a content are sent too.
        if frame[1] & 0x3f == 0x3f {
            return;
        }
        let number = u32::from_be_bytes([0, frame[2], frame[3], frame[4]]);
        if self.next != Some(number) {
            self.open.clear();
        }
        self.next = Some((number + 1) & 0xff_ffff);
        let first = usize::from(frame[8] & 7) << 8 | usize::from(frame[9]);
        let data = &frame[HEAD..];
        if self.open.is_empty() {
            // The end of a packet whose beginning is missing.
            match data.get(first..) {
                Some(rest) => self.open.extend(rest),
                None => return,
            }
        } else {
            self.open.extend(data);
        }
        let mut open = std::mem::take(&mut self.open);
        let mut at = 0;
        while let Some(head) = open.get(at..at + 6) {
            let length = 7 + usize::from(u16::from_be_bytes([head[4], head[5]]));
            let Some(packet) = open.get(at..at + length) else {
                break;
            };
            self.packet(packet);
            at += length;
        }
        open.drain(..at);
        self.open = open;
    }

    fn packet(&mut self, packet: &[u8]) {
        let kind = u16::from_be_bytes([packet[0] & 7, packet[1]]);
        let is_picture = (FIRST_KIND..FIRST_KIND + 6).contains(&kind);
        if packet.len() <= PACKET_HEAD || !is_picture {
            return;
        }
        let place = usize::from(packet[14]) / SQUARES;
        if place >= PACKETS {
            return;
        }
        let channel = (kind - FIRST_KIND) as u8;
        let counter = i64::from(u16::from_be_bytes([packet[2] & 0x3f, packet[3]]));
        let number = match self.last {
            Some(last) => last + (counter - last).rem_euclid(1 << 14),
            None => counter,
        };
        self.last = Some(number);
        // The packets of a strip begin with the lowest channel, so another one began before or after the first.
        let begin = number - place as i64;
        let (origin, first) = *self.origin.get_or_insert((begin, channel));
        let mut strip = match channel >= first {
            true => (begin - origin).div_euclid(ROUND),
            false => -(origin - begin).div_euclid(ROUND),
        };
        if strip < 0 {
            // The first packet belonged to the end of a strip.
            strip = 0;
            self.origin = Some((origin - ROUND, first));
            self.strips.insert(0, Arc::default());
        }
        let strip = strip as usize;
        if strip >= MOST_STRIPS {
            return;
        }
        if self.strips.len() <= strip {
            self.strips.resize_with(strip + 1, Arc::default);
        }
        let squares = jpeg::unpack(&packet[PACKET_HEAD..], packet[19], SQUARES);
        if squares.is_empty() {
            return;
        }
        let strip = Arc::make_mut(&mut self.strips[strip]);
        let pixels = strip.pixels[channel as usize].get_or_insert_with(|| vec![0; WIDE * HIGH]);
        for (i, square) in squares.iter().enumerate() {
            let left = (place * SQUARES + i) * SIDE;
            for (y, row) in square.chunks(SIDE).enumerate() {
                let from = y * WIDE + left;
                pixels[from..from + SIDE].copy_from_slice(row);
            }
        }
        debug_assert_eq!(squares[0].len(), PIXELS);
        strip.known[channel as usize] |= 1 << place;
    }

    #[cfg(test)]
    pub(super) fn strips(&self) -> &[Arc<Strip>] {
        &self.strips
    }

    pub fn is_empty(&self) -> bool {
        self.strips.is_empty()
    }

    /// Lines, with those that are missing between others.
    pub fn lines(&self) -> usize {
        self.strips.len() * HIGH
    }

    /// The part of the picture that arrived, 0 to 1.
    pub fn part(&self) -> f32 {
        let channels = self.channels().len();
        let known: u32 = self
            .strips
            .iter()
            .flat_map(|s| s.known)
            .map(u16::count_ones)
            .sum();
        known as f32 / (self.strips.len() * channels * PACKETS).max(1) as f32
    }

    /// The channels that the satellite sends at the moment.
    pub fn channels(&self) -> Vec<Channel> {
        let all = Channel::ALL.into_iter();
        all.filter(|c| self.strips.iter().any(|s| s.known[c.index()] != 0))
            .collect()
    }

    /// How dark and how bright a channel is, without the few pixels that stand out.
    fn range(&self, channel: Channel) -> (f32, f32) {
        let mut counts = [0u32; 256];
        for strip in &self.strips {
            let Some(pixels) = &strip.pixels[channel.index()] else {
                continue;
            };
            for place in (0..PACKETS).filter(|p| strip.known[channel.index()] >> p & 1 == 1) {
                let from = place * SQUARES * SIDE;
                // Not every pixel is needed.
                for x in (from..from + SQUARES * SIDE).step_by(3) {
                    counts[pixels[2 * WIDE + x] as usize] += 1;
                }
            }
        }
        let all: u32 = counts.iter().sum();
        let level = |part: f32| {
            let mut left = (all as f32 * part) as u32;
            let found = counts.iter().position(|count| {
                let is_here = left < *count;
                left = left.saturating_sub(*count);
                is_here
            });
            found.unwrap_or(255) as f32
        };
        (level(0.005), level(0.995))
    }

    /// The channels for red, green and blue.
    fn mixture(&self, view: View) -> Option<[Channel; 3]> {
        let channels = self.channels();
        let has = |n: u8| channels.contains(&Channel(n));
        let color = match (has(1) && has(2), has(3)) {
            (true, true) => Some([Channel(3), Channel(2), Channel(1)]),
            (true, false) => Some([Channel(2), Channel(2), Channel(1)]),
            _ => None,
        };
        match view {
            View::Only(channel) => has(channel.0).then_some([channel; 3]),
            View::Color => color,
            View::Auto => {
                let heat = channels.iter().rev().find(|c| c.is_heat()).map(|c| [*c; 3]);
                // At night there is no light to see.
                let is_dark = color.is_some_and(|_| {
                    let (low, high) = self.range(Channel(1));
                    high - low < 12.0
                });
                let first = channels.first().map(|c| [*c; 3]);
                if is_dark {
                    heat.or(color)
                } else {
                    color.or(heat).or(first)
                }
            }
        }
    }

    /// Whether there is something to see in this way.
    pub fn has(&self, view: View) -> bool {
        self.mixture(view).is_some()
    }

    /// Draws it as if seen from straight above everywhere, with so many km for a pixel. `turned` is for a satellite that
    /// flies north, which sends the picture upside down.
    pub fn draw(&self, view: View, km: f32, turned: bool) -> Option<Drawn> {
        let mixture = self.mixture(view)?;
        let scan = SCAN.to_radians();
        // From the angle at the satellite to the one at the middle of the earth.
        let side = (((EARTH + HEIGHT) / EARTH * scan.sin()).asin() - scan) * EARTH;
        let width = (2.0 * side / km) as usize;
        let height = (self.lines() as f32 * LINE / km).max(1.0) as usize;
        let columns: Vec<(usize, f32)> = (0..width)
            .map(|x| {
                let ground = ((x as f32 + 0.5) / width as f32 * 2.0 - 1.0) * side / EARTH;
                let angle = (EARTH * ground.sin()).atan2(EARTH + HEIGHT - EARTH * ground.cos());
                let place = (angle / scan + 1.0) / 2.0 * WIDE as f32 - 0.5;
                let place = place.clamp(0.0, WIDE as f32 - 1.001);
                (place as usize, place.fract())
            })
            .collect();
        let tables = mixture.map(|channel| {
            let (low, high) = self.range(channel);
            let span = (high - low).max(8.0);
            let table: [u8; 256] = std::array::from_fn(|i| {
                let level = ((i as f32 - low) / span).clamp(0.0, 1.0);
                // Clouds are cold and should be white. Light gets lighter shadows.
                let shown = if channel.is_heat() {
                    1.0 - level
                } else {
                    level.powf(0.8)
                };
                (4.0 + shown * 251.0) as u8
            });
            table
        });
        let mut pixels = vec![0u8; width * height * 3];
        // Several lines may fall into one.
        let lines = (km / LINE).round().max(1.0) as usize;
        for (y, row) in pixels.chunks_mut(width * 3).enumerate() {
            let from = ((y as f32 * km / LINE) as usize).min(self.lines() - 1);
            let from = from..(from + lines).min(self.lines());
            for (color, channel) in mixture.iter().enumerate() {
                // The same channel twice need not be computed twice.
                if let Some(same) = mixture[..color].iter().position(|c| c == channel) {
                    for pixel in row.chunks_mut(3) {
                        pixel[color] = pixel[same];
                    }
                    continue;
                }
                let index = channel.index();
                for (x, (place, between)) in columns.iter().enumerate() {
                    let (mut sum, mut count) = (0.0, 0.0);
                    for line in from.clone() {
                        let strip = &self.strips[line / HIGH];
                        let is_known = strip.known[index] >> (place / (SQUARES * SIDE)) & 1 == 1;
                        if let Some(all) = strip.pixels[index].as_ref().filter(|_| is_known) {
                            let at = line % HIGH * WIDE + place;
                            let (a, b) = (f32::from(all[at]), f32::from(all[at + 1]));
                            sum += a + (b - a) * between;
                            count += 1.0;
                        }
                    }
                    if count > 0.0 {
                        row[x * 3 + color] = tables[color][(sum / count) as usize];
                    }
                }
            }
        }
        if turned {
            pixels.reverse();
            pixels.chunks_mut(3).for_each(<[u8]>::reverse);
        }
        Some(Drawn {
            width,
            height,
            pixels: Arc::new(pixels),
        })
    }
}
