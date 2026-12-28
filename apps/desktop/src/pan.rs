// SPDX-License-Identifier: MPL-2.0

//! Dragging in the spectrum and in the waterfall: the selected receiver goes along with the mouse, everything beside it
//! moves the band. A click without a drag tunes.

use gpui::{Pixels, Point};

use crate::measure::STILL;
use crate::station::Station;

/// So close to the edges of the picture, as a part of its width, a receiver takes the band along.
const EDGE: f64 = 0.06;
/// How much of the picture moves by each time then, at the edge itself.
const PACE: f64 = 0.012;
/// Least width a channel can be taken at, in pixels to both sides.
const REACH: f64 = 6.0;

/// What the mouse holds.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Held {
    pub device: usize,
    /// Where it was taken, and where the mouse is now.
    from: Point<Pixels>,
    at: Point<Pixels>,
    /// Center the picture had, or should have by now. It can be ahead of the radio, which moves in larger steps.
    center: f64,
    /// Distance from the frequency of the receiver to the mouse, if a receiver is held and not the band.
    beside: Option<f64>,
    /// Until then it may be a click.
    pub moved: bool,
}

impl Station {
    /// Whether the position is on the channel of the selected receiver, so that it can be dragged.
    pub fn on_channel(&self, device: usize, position: Point<Pixels>) -> bool {
        self.channel_at(device, position).is_some()
    }

    /// Distance from the frequency of the selected receiver, if its channel is at this position.
    fn channel_at(&self, device: usize, position: Point<Pixels>) -> Option<f64> {
        if self.measuring.on || self.is_on("Frequency lock") {
            return None;
        }
        let rx = self.receiver().filter(|r| r.device == device)?;
        let radio = self.radio(device)?;
        let scope = radio.scope.borrow();
        if scope.on_axis(position) || scope.on_level_scale(position) {
            return None;
        }
        let (hz, _) = scope.frequency_at(position, radio.center, radio.span)?;
        let (low, high) = rx.edges();
        let reach = scope.hz_per_pixel(radio.span) * REACH;
        let from = hz - rx.received();
        ((low.min(-reach))..=(high.max(reach)))
            .contains(&from)
            .then_some(hz - rx.frequency)
    }

    /// Takes the receiver or the band at this position.
    pub fn grab_band(&self, device: usize, position: Point<Pixels>) -> Option<Held> {
        self.frequency_at(device, position)?;
        Some(Held {
            device,
            from: position,
            at: position,
            center: self.radio(device)?.center,
            beside: self.channel_at(device, position),
            moved: false,
        })
    }

    pub fn pull_band(&mut self, mut held: Held, position: Point<Pixels>) {
        let moved = position.x - held.from.x;
        held.at = position;
        held.moved |= f32::from(moved).abs() >= STILL;
        self.hold_band(held);
        if !held.moved {
            return;
        }
        if held.beside.is_some() {
            return self.pull_receiver(held);
        }
        let Some(radio) = self.radio(held.device) else {
            return;
        };
        let scope = radio.scope.borrow();
        let stretch = f64::from(scope.stretch(held.from));
        let hz = f64::from(f32::from(moved)) * scope.hz_per_pixel(radio.span) * stretch;
        drop(scope);
        // Every move interrupts the reception for a moment, so not for each pixel.
        let least = radio.rate() / 50.0;
        self.show_center(held.device, held.center - hz, least);
    }

    /// Tunes the receiver to where the mouse is.
    fn pull_receiver(&mut self, held: Held) {
        let (Some(beside), Some(radio)) = (held.beside, self.radio(held.device)) else {
            return;
        };
        let scope = radio.scope.borrow();
        let side = (scope.across(held.at) - 0.5) * f64::from(scope.stretch(held.at));
        drop(scope);
        // Further out the picture would jump to the receiver.
        let most = radio.span * 0.47;
        let place = (side * radio.span - beside).clamp(-most, most);
        let raster = self.receiver().map_or(2.5e3, |r| r.mode.raster());
        let hz = ((radio.center + place) / raster).round() * raster;
        let selected = self.receiver().filter(|r| r.device == held.device);
        if selected.is_some_and(|r| r.frequency != hz) {
            self.tune(hz);
        }
    }

    /// While a receiver is held at the edge of the picture, the band moves on below it.
    pub fn follow_band(&mut self) {
        let Some(mut held) = self
            .held_band()
            .filter(|h| h.moved && h.beside.is_some() && !self.is_on("Center lock"))
        else {
            return;
        };
        let Some(radio) = self.radio(held.device) else {
            return;
        };
        let across = radio.scope.borrow().across(held.at);
        let beyond = if across < EDGE {
            across - EDGE
        } else if across > 1.0 - EDGE {
            across - 1.0 + EDGE
        } else {
            // Next time it begins where the picture is then.
            held.center = radio.center;
            return self.hold_band(held);
        };
        let step = radio.span * PACE * (beyond / EDGE).clamp(-3.0, 3.0);
        // Not further ahead of the picture than a step of the radio.
        let least = radio.rate() / 50.0;
        let ahead = least + step.abs();
        held.center = (held.center + step).clamp(radio.center - ahead, radio.center + ahead);
        self.hold_band(held);
        self.show_center(held.device, held.center, least);
        self.pull_receiver(held);
    }

    /// The mouse button is up. If it was only clicked, it tunes.
    pub fn drop_band(&mut self, held: Held) {
        if !held.moved
            && let Some(hz) = self.frequency_at(held.device, held.from)
            && let Some(hz) = self.pick_digital(held.device, hz)
        {
            self.tune_radio(held.device, hz);
        }
    }
}
