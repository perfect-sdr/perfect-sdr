// SPDX-License-Identifier: MPL-2.0

//! The rotator of the antenna: connecting it, turning it by hand, and letting it follow a satellite.
//!
//! The switch "Rotator" and the settings say what should be; [`Station::follow_rotator`] makes it so. The antenna only
//! moves after somebody asked for it in this run of the app: following a satellite is off at every start, because
//! somebody may stand at the mast.

mod command;
mod look;
mod others;
mod places;
mod settings;
mod several;

use std::time::Duration;

use gpui::{Context, Div, Stateful, div, px, rgb};
use perfect_sdr_engine::{Move, is_remote};
use perfect_sdr_orbit::Location;
use perfect_sdr_rotor::{
    Aim, Connection, Errand, Limits, Parity, Protocol, Rotor, Route, Setup, Sight, Status, Way,
    is_serial,
};

use perfect_sdr_station::LentRotator;

use crate::orbit::{Outlook, SATELLITES};
use crate::ribbon::{Action::*, Entry};
use crate::station::*;
use crate::theme::*;
use crate::words::prelude::*;

pub use look::{CALIBRATING, CALIBRATION_STEPS, Looks, View};
pub use others::Others;
pub use places::bearing;
pub use settings::*;
use settings::{AS_IT_IS, EVEN, FIELDS, FLAT, ODD, protocol};
pub use several::Rotators;

/// The antenna waits at the place of the rise from so many seconds before it. Slow rotators need two minutes for a turn.
const EARLY: f64 = 180.0;
/// It looks so far ahead, in seconds, because it is always a little late.
const AHEAD: f64 = 1.5;
/// What can be typed as a place, shown in the empty field.
pub const PLACE_EXAMPLE: &str = "245 30, JN58, call or country";
/// Ticks between two looks at a satellite.
const LOOK: u64 = 10;

/// One or two numbers in degrees, such as "245" or "245 30".
fn degrees(text: &str) -> Option<(f64, Option<f64>)> {
    let text = text.replace('\u{2212}', "-").replace(',', ".");
    let mut words = text
        .split(|c: char| c.is_whitespace() || c == '/' || c == '°')
        .filter(|w| !w.is_empty())
        .map(|w| w.parse::<f64>().ok().filter(|n| n.is_finite()));
    let first = words.next()??;
    let second = match words.next() {
        Some(second) => Some(second?),
        None => None,
    };
    let whole = words.next().is_none() && (-360.0..=720.0).contains(&first);
    whole.then_some((first, second))
}

/// How the antenna goes through a pass.
struct Plan {
    satellite: usize,
    /// The number of the pass, and when it begins and ends. New orbits change these a little.
    pass: usize,
    times: (f64, f64),
    limits: Limits,
    route: Route,
}

#[derive(Default)]
pub struct Antenna {
    rotor: Option<(Setup, Rotor)>,
    pub status: Status,
    /// What is wrong with the settings.
    wrong: Option<String>,
    plan: Option<Plan>,
    /// Where it was sent last while it follows.
    sent: Option<Aim>,
    /// The satellite it follows is up until then.
    until: Option<f64>,
    /// Why it cannot follow, as far as that was said.
    said: Option<String>,
    /// The speed the motor was set to since the controller is connected.
    sent_speed: Option<u8>,
    /// Another time than now, to follow a pass that comes later.
    #[cfg(test)]
    pub clock: Option<f64>,
}

impl Antenna {
    /// Ends the connection, which takes a moment.
    pub fn close(&mut self) {
        self.sent_speed = None;
        if let Some((_, rotor)) = self.rotor.take() {
            rotor.close();
        }
    }

    fn rotor(&self) -> Result<&Rotor, String> {
        let there = self.status.connection == Connection::Connected;
        let rotor = self.rotor.as_ref().filter(|_| there);
        rotor
            .map(|r| &r.1)
            .ok_or("The rotator is not connected".into())
    }

    /// Where it turns to, also if that was said only just now, or where it is.
    fn goal(&self) -> Option<Aim> {
        let turning = self.rotor().ok().and_then(|r| r.status().target);
        turning.or(self.place())
    }

    /// Where the antenna is, or should be if the controller does not tell.
    fn place(&self) -> Option<Aim> {
        self.status.position.or(self.status.target)
    }
}

/// Reads the settings of one rotator. `get` has the text, the choice or `true` for each name.
fn limits_of(get: &dyn Fn(&'static str) -> String) -> Result<Limits, String> {
    let end = |name: &'static str, usual: f64| number(get, name, usual);
    let limits = Limits {
        left: end(LEFT, 0.0)?,
        right: end(RIGHT, 360.0)?,
        elevation: match get(AXES).as_str() {
            FLAT => None,
            _ => Some((end(LOWEST, 0.0)?, end(HIGHEST, 90.0)?)),
        },
    };
    limits.check()?;
    Ok(limits)
}

/// The degrees that are typed there, or the usual ones if nothing is.
fn number(
    get: &dyn Fn(&'static str) -> String,
    name: &'static str,
    usual: f64,
) -> Result<f64, String> {
    match get(name).trim() {
        "" => Ok(usual),
        text => match degrees(text) {
            Some((number, None)) => Ok(number),
            _ => Err(format!("{name}: \"{text}\" is no number of degrees")),
        },
    }
}

fn setup_of(get: &dyn Fn(&'static str) -> String) -> Result<Setup, String> {
    let protocol = protocol(&get(TYPE));
    let (address, second) = (get(ADDRESS), get(SECOND));
    let address = match address.trim() {
        "" if protocol.is_program() => "localhost",
        address => address,
    };
    let mut setup = Setup::new(protocol, address, limits_of(get)?);
    // What is not a number is Usual.
    setup.baud = get(BAUD).parse().unwrap_or(setup.baud);
    let serial = &mut setup.serial;
    serial.data_bits = get(DATA_BITS).parse().unwrap_or(serial.data_bits);
    serial.stop_bits = get(STOP_BITS).parse().unwrap_or(serial.stop_bits);
    serial.parity = match get(PARITY).as_str() {
        ODD => Parity::Odd,
        EVEN => Parity::Even,
        _ => serial.parity,
    };
    serial.dtr &= get(DTR_OFF) != "true";
    serial.rts &= get(RTS_OFF) != "true";
    let second = second.trim();
    setup.elevation_address =
        (!second.is_empty() && !protocol.is_program()).then(|| second.to_string());
    setup.offset = (number(get, OFFSET, 0.0)?, number(get, OFFSET_UP, 0.0)?);
    let poll = get(POLL).trim_end_matches(" s").parse();
    setup.poll = poll.map_or(setup.poll, Duration::from_secs_f64);
    for (name, speed) in [(SPEED, &mut setup.speed.0), (SPEED_UP, &mut setup.speed.1)] {
        *speed = number(get, name, *speed)?;
        if !(0.05..=90.0).contains(speed) {
            return Err(format!("{name}: a rotator makes 0.05° to 90° in a second"));
        }
    }
    setup.both_ways = get(BOTH_WAYS) == "true";
    Ok(setup)
}

impl Antenna {
    /// Makes the connection what it should be. Returns what the person should know.
    fn tend(
        &mut self,
        setup: Result<Setup, String>,
        speed: Option<u8>,
    ) -> (Option<String>, Option<String>) {
        match setup {
            Err(wrong) => {
                if self.wrong.as_ref() != Some(&wrong) {
                    *self = Self {
                        wrong: Some(wrong),
                        ..Default::default()
                    };
                }
                return (None, None);
            }
            Ok(setup) if self.rotor.as_ref().map(|r| &r.0) != Some(&setup) => {
                *self = Self {
                    rotor: Some(match is_remote(&setup.address) {
                        true => (setup.clone(), Rotor::relay(&setup)),
                        false => (setup.clone(), Rotor::connect(setup)),
                    }),
                    ..Default::default()
                };
            }
            Ok(_) => {}
        }
        self.listen(speed)
    }

    /// Takes the news of the controller: what it refused, and what is wrong with it.
    fn listen(&mut self, speed: Option<u8>) -> (Option<String>, Option<String>) {
        let Some((_, rotor)) = &self.rotor else {
            return (None, None);
        };
        let rejected = rotor.take_rejected();
        let before = std::mem::replace(&mut self.status, rotor.status());
        let fault = self.status.fault.clone();
        let fault = fault.filter(|f| before.fault.as_ref() != Some(f));
        if self.status.connection != Connection::Connected {
            // It may have been turned by hand until it is back, and have forgotten its speed.
            (self.sent, self.sent_speed) = (None, None);
        } else if let Some(speed) = speed.filter(|s| self.sent_speed != Some(*s)) {
            self.sent_speed = Some(speed);
            if let Err(e) = rotor.set_speed(speed) {
                return (Some(e), fault);
            }
        }
        (rejected, fault)
    }
}

impl Station {
    /// A setting of the chosen rotator as text.
    fn rotator_value(&self, name: &'static str) -> String {
        if self.options.contains_key(name) {
            self.option(name).into()
        } else if self.texts.contains_key(name) {
            self.text(name).into()
        } else {
            self.is_on(name).to_string()
        }
    }

    fn rotator_limits(&self) -> Result<Limits, String> {
        if self.option(TYPE) == FAR {
            return self.far_setup().map(|s| s.limits);
        }
        limits_of(&|name| self.rotator_value(name))
    }

    fn motor_speed(way: &str, value: &str) -> Option<u8> {
        let most = protocol(way).speeds();
        let step = value.parse::<u8>().ok().filter(|_| value != AS_IT_IS);
        // A number from another type of controller can be too high.
        step.filter(|_| most > 0).map(|s| s.min(most))
    }

    /// How the rotator at the remote station is reached.
    fn far_setup(&self) -> Result<Setup, String> {
        let far = self.station_rotor();
        let far = far.ok_or("Connect to a remote station that has a rotator first")?;
        let address = self.address(far.device);
        Ok(Setup::new(Protocol::Rotctld, address, far.rotator.limits))
    }

    /// Brings the orders for the rotator at a remote station there, and what is said about it back.
    fn carry_to_station(&self, antenna: &Antenna) {
        let Some((setup, rotor)) = &antenna.rotor else {
            return;
        };
        let far = self.station_rotors().into_iter();
        let Some(far) = far
            .into_iter()
            .find(|f| self.address(f.device) == setup.address)
        else {
            return;
        };
        if let Some(why) = self.take_station_refusal(far.device) {
            rotor.refuse(why);
        }
        rotor.report(far.rotator.status);
        let done = rotor.take_errand().map(|order| match order {
            Errand::Turn(aim) => Move::Go(aim),
            Errand::Stop => Move::Stop,
            Errand::Park => Move::Park,
        });
        if let Some(Err(why)) = done.map(|order| self.tell_rotor_of(far.device, order)) {
            rotor.refuse(why);
        }
    }

    /// Whether the rotator at the remote station could be used instead of none.
    pub fn offers_far_rotator(&self) -> bool {
        !self.can_turn_antenna() && self.option(TYPE) != FAR && self.station_rotor().is_some()
    }

    /// Takes the rotator at the remote station, beside one that is set up here already.
    pub fn use_far_rotator(&mut self) -> Result<(), String> {
        if self.is_on(SWITCH) || !self.text(ADDRESS).trim().is_empty() {
            let name = self.station_rotor().map(|f| f.rotator.name);
            self.add_rotator(&name.unwrap_or_default())?;
        }
        self.set_option(TYPE, FAR);
        if !self.is_on(SWITCH) {
            self.toggle(SWITCH);
        }
        Ok(())
    }

    /// Lets other devices see and turn the antenna while a radio of this app is shared with them.
    fn lend_rotator(&mut self) {
        if let Some(order) = self.distant.sharing.rotor.order.take() {
            let done = match order {
                Move::Turn { azimuth, elevation } => self.turn_antenna(azimuth, elevation),
                Move::Go(aim) => self.turn_antenna(aim.azimuth, aim.elevation),
                Move::Stop => self.stop_antenna(),
                Move::Park => self.park_antenna_now(),
            };
            self.distant.sharing.rotor.refusal = done.err();
        }
        // One at another station is not ours to give away.
        let mine = self.is_on(SWITCH) && self.option(TYPE) != FAR;
        let limits = self.rotator_limits().ok().filter(|_| mine);
        let all = self.rotators().into_iter();
        let name = all.filter(|r| r.chosen).map(|r| r.name).next();
        let name = name.unwrap_or_else(|| self.option(TYPE).into());
        self.distant.sharing.rotor.rotator = limits.map(|limits| LentRotator {
            name,
            status: self.antenna.status.clone(),
            limits,
        });
    }

    /// Connects or disconnects as the switch says, and turns the antenna after the satellite. Runs all the time.
    pub fn follow_rotator(&mut self) {
        self.follow_other_rotators();
        self.follow_other_programs();
        self.choose_rotator_by_band();
        self.follow_looks();
        self.lend_rotator();
        if !self.is_on(SWITCH) {
            if self.antenna.rotor.is_some() || self.antenna.wrong.is_some() {
                self.antenna = Antenna::default();
            }
            return;
        }
        let speed = Self::motor_speed(self.option(TYPE), self.option(MOTOR));
        self.carry_to_station(&self.antenna);
        let (rejected, fault) = match self.editing.is_some_and(|f| FIELDS.contains(&f)) {
            true => self.antenna.listen(speed),
            false => {
                let setup = match self.option(TYPE) {
                    FAR => self.far_setup(),
                    _ => setup_of(&|name| self.rotator_value(name)),
                };
                self.antenna.tend(setup, speed)
            }
        };
        if let Some(text) = rejected {
            self.notice = Some((text, self.ticks));
        }
        if let Some(fault) = fault {
            self.complain("rotator", format!("The rotator says that {fault}"));
        }
        if self.antenna.status.connection != Connection::Connected {
            return;
        }
        if !self.is_on(FOLLOW) && self.option(TRACKER) == NOBODY {
            (self.antenna.sent, self.antenna.until) = (None, None);
            (self.antenna.plan, self.antenna.said) = (None, None);
        } else if self.is_on(FOLLOW) && self.ticks.is_multiple_of(LOOK) {
            #[cfg(test)]
            let now = self.antenna.clock.unwrap_or_else(now);
            #[cfg(not(test))]
            let now = now();
            self.follow_with_antenna(now);
        }
    }

    /// Turns the antenna to where the tracked satellite is or will rise.
    pub fn follow_with_antenna(&mut self, now: f64) {
        if self.antenna.until.is_some_and(|until| now > until) {
            (self.antenna.until, self.antenna.sent) = (None, None);
            if self.is_on(PARK_AFTER)
                && let Err(e) = self.park_antenna()
            {
                self.notice = Some((e, self.ticks));
            }
        }
        let satellite = self.tracked;
        let aim = match self.sky.outlook(satellite, now) {
            Outlook::Fixed(true) => {
                let limits = self.rotator_limits();
                let view = self.sky.view(satellite, now);
                self.antenna.until = None;
                match (limits, view) {
                    (Ok(limits), Some(view)) => {
                        let from = self.antenna.sent.or(self.antenna.place());
                        limits.aim(view.azimuth, Some(view.elevation), from)
                    }
                    _ => return,
                }
            }
            Outlook::Pass(pass) => {
                let (number, times) = (pass.number, (pass.rise, pass.set));
                if now < times.0 - EARLY {
                    return;
                }
                let Some(aim) = self.aim_at_pass(satellite, number, times, now) else {
                    return;
                };
                if now >= times.0 {
                    self.antenna.until = Some(times.1);
                }
                Ok(aim)
            }
            _ => return,
        };
        self.go_with_antenna(aim);
    }

    /// Turns it there if that is a step away. What stands in the way is only said once.
    fn go_with_antenna(&mut self, aim: Result<Aim, String>) {
        let step = self.option(STEP).trim_end_matches('°');
        let step = step.parse::<f64>().unwrap_or(2.0);
        let done = aim.and_then(|aim| {
            if self.antenna.sent.is_some_and(|s| aim.is_near(&s, step)) {
                return Ok(());
            }
            self.antenna.rotor()?.go(aim)?;
            self.antenna.sent = Some(aim);
            Ok(())
        });
        // Only once, not four times a second.
        let wrong = done.err();
        if wrong != self.antenna.said {
            if let Some(text) = &wrong {
                self.notice = Some((text.clone(), self.ticks));
            }
            self.antenna.said = wrong;
        }
    }

    fn aim_at_pass(
        &mut self,
        satellite: usize,
        pass: usize,
        times: (f64, f64),
        now: f64,
    ) -> Option<Aim> {
        let limits = self.rotator_limits().ok()?;
        let close = |a: f64, b: f64| (a - b).abs() < 1.0;
        let fits = |p: &&Plan| {
            let same = p.satellite == satellite && p.pass == pass && p.limits == limits;
            same && close(p.times.0, times.0) && close(p.times.1, times.1)
        };
        if self.antenna.plan.as_ref().filter(fits).is_none() {
            // A satellite far away stays for hours, and moves slowly.
            let count = ((times.1 - times.0) as usize).clamp(2, 1500);
            let step = (times.1 - times.0) / count as f64;
            let sights: Vec<Sight> = (0..=count)
                .filter_map(|i| {
                    let time = times.0 + i as f64 * step;
                    let view = self.sky.view(satellite, time)?;
                    Some(Sight {
                        time,
                        azimuth: view.azimuth,
                        elevation: view.elevation.max(0.0),
                    })
                })
                .collect();
            self.antenna.plan = Some(Plan {
                satellite,
                pass,
                times,
                limits,
                route: Route::plan(
                    &sights,
                    &limits,
                    self.antenna
                        .rotor
                        .as_ref()
                        .map_or((3.0, 2.0), |r| r.0.speed),
                )?,
            });
        }
        Some(self.antenna.plan.as_ref()?.route.at(now + AHEAD))
    }

    /// The antenna belongs to the person now.
    fn take_antenna(&mut self) {
        if self.is_on(FOLLOW) {
            self.toggle(FOLLOW);
        }
        if self.option(TRACKER) != NOBODY {
            self.set_option(TRACKER, NOBODY);
        }
        (self.antenna.sent, self.antenna.until) = (None, None);
        (self.antenna.plan, self.antenna.said) = (None, None);
    }

    /// Turns the antenna to a direction, by hand or for a station that was heard there.
    pub fn turn_antenna(&mut self, azimuth: f64, elevation: Option<f64>) -> Result<(), String> {
        self.antenna.rotor()?.turn(azimuth, elevation)?;
        self.take_antenna();
        Ok(())
    }

    /// Whether a rotator could turn now.
    pub fn can_turn_antenna(&self) -> bool {
        self.antenna.status.connection == Connection::Connected
    }

    /// Turns it by so many degrees, without going beyond an end.
    pub fn nudge_antenna(&mut self, across: f64, up: f64) -> Result<(), String> {
        let limits = self.rotator_limits()?;
        let place = self.antenna.goal();
        let place = place.ok_or("The rotator does not tell where it is. Type a direction")?;
        let aim = Aim {
            azimuth: (place.azimuth + across).clamp(limits.left, limits.right),
            elevation: place.elevation.map(|e| e + up),
        };
        self.antenna.rotor()?.go(aim)?;
        self.take_antenna();
        Ok(())
    }

    /// Alt and the arrow keys turn the antenna on the Rotator screen, with Shift only a degree.
    pub fn rotator_key(&mut self, key: &gpui::Keystroke) -> bool {
        let held = &key.modifiers;
        let (across, up) = match key.key.as_str() {
            "left" => (-1.0, 0.0),
            "right" => (1.0, 0.0),
            "up" => (0.0, 1.0),
            "down" => (0.0, -1.0),
            _ => return false,
        };
        if !held.alt || held.control || held.platform || self.place() != Screen::Rotator {
            return false;
        }
        let (across, up) = match held.shift {
            true => (across, up),
            false => (across * 10.0, up * 5.0),
        };
        let done = self.nudge_antenna(across, up);
        self.or_say(done);
        true
    }

    pub fn stop_antenna(&mut self) -> Result<(), String> {
        // First, so that it does not go on by itself whatever happens.
        self.take_antenna();
        self.antenna.rotor()?.stop()
    }

    fn park_antenna(&mut self) -> Result<(), String> {
        let rotor = self.antenna.rotor()?;
        match self.text(PARKING).trim() {
            _ if self.option(TYPE) == FAR => rotor.park(),
            "" => rotor.park(),
            text => {
                let place = degrees(text);
                let (azimuth, elevation) =
                    place.ok_or(format!("{PARKING}: \"{text}\" is no direction"))?;
                rotor.turn(azimuth, elevation).map(|_| ())
            }
        }
    }

    /// Parks it now. A satellite is not followed any more.
    pub fn park_antenna_now(&mut self) -> Result<(), String> {
        self.park_antenna()?;
        self.take_antenna();
        Ok(())
    }

    /// The other way around the earth.
    pub fn turn_antenna_around(&mut self) -> Result<(), String> {
        let place = self.antenna.goal();
        let place = place.ok_or("The rotator does not tell where it is. Type a direction")?;
        let (azimuth, elevation) = place.looks();
        let elevation = place.elevation.map(|_| elevation);
        self.turn_antenna(azimuth + 180.0, elevation)
    }

    /// The address for the log, if it says something about the network of the person.
    pub fn rotator_host(&self) -> Option<&str> {
        let address = self.text(ADDRESS).trim();
        (!address.is_empty() && !is_serial(address)).then_some(address)
    }

    /// Where the antenna points, such as "245°, 30° up".
    pub fn antenna_place(&self) -> Option<String> {
        self.antenna.words()
    }

    /// What it is doing, in a few words.
    pub fn rotator_words(&self) -> String {
        if !self.is_on(SWITCH) {
            return "Not connected".into();
        }
        if let Some(wrong) = &self.antenna.wrong {
            return wrong.clone();
        }
        let status = &self.antenna.status;
        match &status.connection {
            Connection::Connecting => return "Connecting".into(),
            Connection::Retrying(reason) => return format!("Trying again: {reason}"),
            Connection::Refused(reason) => return reason.clone(),
            Connection::Connected => {}
        }
        if let Some(fault) = &status.fault {
            return format!("The rotator says that {fault}");
        }
        if self.is_on(FOLLOW) {
            return self.following_words(now());
        }
        match status.target {
            Some(to) if status.moving => format!("Turns to {:.0}°", to.looks().0),
            _ if status.moving => "Turns".into(),
            _ => "Connected".into(),
        }
    }

    fn following_words(&self, now: f64) -> String {
        let name = SATELLITES[self.tracked].name;
        if let Some(reason) = &self.antenna.said {
            return reason.clone();
        }
        let how = match self.antenna.plan.as_ref().map(|p| p.route.way) {
            Some(Way::Flipped) => ", backwards over the top",
            Some(Way::Over) => ", over the top",
            _ => "",
        };
        match self.sky.outlook(self.tracked, now) {
            Outlook::Fixed(true) => format!("Points to {name}"),
            Outlook::Pass(p) if p.rise <= now => format!("Follows {name}{how}"),
            Outlook::Pass(p) if p.rise - now < EARLY => {
                format!("Waits where {name} rises{how}")
            }
            Outlook::Pass(_) => format!("Waits for {name}"),
            Outlook::NoData => format!("No orbit data of {name}"),
            Outlook::NoLocation => "Enter the grid locator of your station".into(),
            _ => format!("{name} does not come by"),
        }
    }

    /// The tab Rotator, from which a phone and the search take their buttons.
    pub fn rotator_ribbon(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let entry = |name, picture, help, action| -> Entry { (name, picture, help, action) };
        let place = self.antenna_place();
        let now = column()
            .w(px(270.0))
            .gap(px(4.0))
            .justify_center()
            .children(place.map(|p| bold(p).text_size(px(17.0)).line_height(px(22.0))))
            .child(
                div()
                    .text_color(rgb(hue().text_soft))
                    .line_clamp(3)
                    .child(self.rotator_words()),
            );
        let typed = row()
            .w(px(270.0))
            .gap(px(6.0))
            .child(self.field(TURN, PLACE_EXAMPLE, cx))
            .child(button("turn there", "Turn", false).on_click(self.does(
                cx,
                "Turn the antenna as typed",
                TURN,
                crate::search::Kind::Do,
                Self::turn_antenna_as_typed,
            )));
        vec![
            self.pictures(
                "Rotator connection",
                vec![
                    entry("Connect", "own", SWITCH, Switch(SWITCH)),
                    entry(
                        "Settings",
                        "dsp",
                        "Rotator settings",
                        Do(|s| s.open_settings(PAGE)),
                    ),
                ],
                cx,
            ),
            self.group("Rotator now", now, cx),
            self.group(TURN, typed, cx),
            self.pictures(
                "Move the antenna",
                DEEDS
                    .into_iter()
                    .filter(|d| self.option(AXES) == BOTH || !UP_AND_DOWN.contains(&d.0))
                    .map(|(name, picture, run)| entry(name, picture, name, Do(run)))
                    .collect(),
                cx,
            ),
            self.pictures(
                "Follow with the antenna",
                vec![
                    entry("Satellite", "sat", FOLLOW, Switch(FOLLOW)),
                    entry("Park after it", "home", PARK_AFTER, Switch(PARK_AFTER)),
                ],
                cx,
            ),
        ]
    }
}

const UP_AND_DOWN: [&str; 2] = ["Raise antenna", "Lower antenna"];

/// A button that moves it: name, picture and what it does.
type Deed = (&'static str, &'static str, fn(&mut Station));

pub const DEEDS: [Deed; 8] = [
    ("Turn left", "back", |s| {
        let done = s.nudge_antenna(-10.0, 0.0);
        s.or_say(done);
    }),
    ("Turn right", "fwd", |s| {
        let done = s.nudge_antenna(10.0, 0.0);
        s.or_say(done);
    }),
    (UP_AND_DOWN[0], "plus", |s| {
        let done = s.nudge_antenna(0.0, 5.0);
        s.or_say(done);
    }),
    (UP_AND_DOWN[1], "down", |s| {
        let done = s.nudge_antenna(0.0, -5.0);
        s.or_say(done);
    }),
    ("Turn around", "loop", |s| {
        let done = s.turn_antenna_around();
        s.or_say(done);
    }),
    ("Turn to the contact", "log", |s| {
        let done = s.turn_antenna_to_contact();
        s.or_say(done);
    }),
    ("Park the rotator", "home", |s| {
        let done = s.park_antenna_now();
        s.or_say(done);
    }),
    ("Stop the rotator", "stop", |s| {
        let done = s.stop_antenna();
        s.or_say(done);
    }),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_directions() {
        assert_eq!(degrees("245"), Some((245.0, None)));
        assert_eq!(degrees(" 245° 30° "), Some((245.0, Some(30.0))));
        assert_eq!(degrees("12,5/3"), Some((12.5, Some(3.0))));
        assert_eq!(degrees("\u{2212}90"), Some((-90.0, None)));
        for wrong in ["", "JN58", "1 2 3", "1 x", "999", "nan", "inf"] {
            assert_eq!(degrees(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn finds_the_direction_of_a_place() {
        let place = |grid| Location::from_grid(grid).unwrap();
        // From Istanbul to Frankfurt, and to New York over the north.
        let west = bearing(&place("KN41"), &place("JO40"));
        assert!((west - 310.0).abs() < 5.0, "{west}");
        let america = bearing(&place("KN41"), &place("FN30"));
        assert!((america - 309.0).abs() < 6.0, "{america}");
        assert!(bearing(&place("JO40"), &place("JO30")) > 260.0);
    }
}
