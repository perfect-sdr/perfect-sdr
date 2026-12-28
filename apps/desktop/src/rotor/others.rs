// SPDX-License-Identifier: MPL-2.0

//! Other programs that turn the antenna: those that ask this app as if it was rotctld, PstRotator or N1MM Rotor, and the
//! trackers that tell over DDE where their satellite is.

use perfect_sdr_rotor::{Order, Seen, Server, Speaks, dde};

use super::*;

/// The switch, the port, and what it speaks.
const WAYS: [(&str, &str, Speaks); 3] = [
    (FOR_HAMLIB, HAMLIB_AT, Speaks::Rotctld),
    (FOR_PST, PST_AT, Speaks::PstRotator),
    (FOR_N1MM, N1MM_AT, Speaks::N1mm),
];

/// What a door was opened with: its port, and whether other computers may come in.
type Wanted = (u16, bool);

#[derive(Default)]
pub struct Others {
    /// One for each of [`WAYS`], or why it cannot be.
    servers: [Option<(Wanted, Result<Server, String>)>; 3],
    tracker: Option<(dde::Tracker, Result<dde::Listener, String>)>,
    /// The satellite the other program follows.
    satellite: Option<String>,
}

impl Station {
    fn server_port(&self, name: &'static str, speaks: Speaks) -> Result<u16, String> {
        match self.text(name).trim() {
            "" => Ok(speaks.usual_port()),
            text => {
                let port = text.parse().ok().filter(|p| *p > 0);
                port.ok_or(format!("{name}: \"{text}\" is no port"))
            }
        }
    }

    pub(super) fn follow_other_programs(&mut self) {
        let mut orders = Vec::new();
        let others = self.is_on(OTHERS);
        let place = self.antenna.place().filter(|_| self.can_turn_antenna());
        let seen = Seen {
            position: place.map(|p| (p.looks().0.rem_euclid(360.0), p.looks().1)),
            moving: self.antenna.status.moving,
        };
        for (i, (switch, port, speaks)) in WAYS.into_iter().enumerate() {
            if !self.is_on(switch) {
                self.others.servers[i] = None;
                continue;
            }
            if self.editing == Some(port) {
                continue;
            }
            let port = self.server_port(port, speaks);
            let wanted = (*port.as_ref().unwrap_or(&0), others);
            let same = self.others.servers[i].as_ref().map(|s| s.0) == Some(wanted);
            if !same {
                // The old one has to let go of the port first.
                self.others.servers[i] = None;
                let server = port.and_then(|p| Server::start(speaks, p, others));
                if let Err(e) = &server {
                    self.say(e.clone());
                }
                self.others.servers[i] = Some((wanted, server));
            }
            if let Some((_, Ok(server))) = &self.others.servers[i] {
                server.show(seen);
                orders.extend(server.orders());
            }
        }
        for order in orders {
            let done = match order {
                Order::Turn { azimuth, elevation } => self.turn_antenna(azimuth, elevation),
                Order::Stop => self.stop_antenna(),
                Order::Park => self.park_antenna_now(),
            };
            self.or_say(done);
        }
        self.follow_tracker();
    }

    /// Turns the antenna to where another program sees its satellite.
    fn follow_tracker(&mut self) {
        let Some(tracker) = settings::tracker(self.option(TRACKER)) else {
            (self.others.tracker, self.others.satellite) = (None, None);
            return;
        };
        if self.others.tracker.as_ref().map(|t| t.0) != Some(tracker) {
            let listener = dde::Listener::start(tracker);
            if let Err(e) = &listener {
                self.say(e.clone());
                self.set_option(TRACKER, NOBODY);
                return;
            }
            self.others.tracker = Some((tracker, listener));
        }
        if !self.ticks.is_multiple_of(LOOK) {
            return;
        }
        let sight = match &self.others.tracker {
            Some((_, Ok(listener))) => listener.sight(),
            _ => None,
        };
        self.others.satellite = sight.as_ref().map(|s| s.satellite.clone());
        let Some(sight) = sight.filter(|s| s.elevation >= 0.0) else {
            return;
        };
        self.turn_after(sight.azimuth, sight.elevation);
    }

    /// Goes there if it is a step away.
    pub(super) fn turn_after(&mut self, azimuth: f64, elevation: f64) {
        if self.is_on(FOLLOW) {
            self.toggle(FOLLOW);
        }
        let from = self.antenna.sent.or(self.antenna.place());
        let aim = self.rotator_limits();
        let aim = aim.and_then(|l| l.aim(azimuth, Some(elevation), from));
        self.go_with_antenna(aim);
    }

    /// What the door for other programs is doing, or what is wrong. `None` if it is closed.
    pub fn door_words(&self, switch: &str) -> Option<String> {
        let i = WAYS.iter().position(|w| w.0 == switch)?;
        match &self.others.servers[i].as_ref()?.1 {
            Ok(server) => Some(format!("Open at {}", server.address())),
            Err(e) => Some(e.clone()),
        }
    }

    pub fn doors(&self) -> [(&'static str, Option<String>); 3] {
        WAYS.map(|w| (w.0, self.door_words(w.0)))
    }

    /// What the other program follows.
    pub fn tracker_words(&self) -> String {
        match (&self.others.tracker, &self.others.satellite) {
            (None, _) => "Off".into(),
            (_, Some(satellite)) => format!("Follows {satellite}"),
            _ => format!("Waits for {}", self.option(TRACKER)),
        }
    }
}
