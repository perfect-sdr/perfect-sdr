// SPDX-License-Identifier: MPL-2.0

//! The rotator of the antenna at the station, for the apps that use the station.
//!
//! It is connected as long as the station runs, because some controllers forget where they are with every new
//! connection. Nothing turns by itself, only when an app says so and a person at the station lets it. A turn that is
//! under way when the line to the app breaks goes on to its end: that is the place that was asked for, and it is between
//! the ends of the rotator. What has not begun by then never does.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use perfect_sdr_remote::{Message, Mouth, Move, Rotator};
use perfect_sdr_rotor::{Connection, Limits, Rotor, Status};

use crate::config;

/// How the rotator is, is told at least so often.
const NEWS: Duration = Duration::from_secs(1);
/// It needs a moment from the order until it moves.
const BEGINS: Duration = Duration::from_secs(3);

/// A rotator that the program around the station has connected itself.
#[derive(Clone, Debug, PartialEq)]
pub struct LentRotator {
    pub name: String,
    pub status: Status,
    pub limits: Limits,
}

/// Stands beside all radios of the station. Whoever may move the band may turn the antenna too, as both change what the
/// others hear.
pub(crate) struct Mast {
    may_turn: AtomicBool,
    next: AtomicU64,
    inside: Mutex<Inside>,
}

struct Inside {
    own: Option<(Rotor, config::Rotator)>,
    lent: Lent,
    /// Who has moved it last, with the number of the order. Nobody any more if that app is gone.
    last: Option<(u64, u64)>,
    /// When it was moved, as long as it may still be on the way.
    moved: Option<Instant>,
    /// Why the rotator did not do what an app wanted, for the app and its order.
    refused: Option<(u64, u64, String)>,
    /// How the connection was, as far as that is in the log.
    logged: Connection,
}

/// What goes between the station and the program around it.
#[derive(Default)]
struct Lent {
    rotator: Option<LentRotator>,
    /// Only the last of several quick ones matters.
    wish: Option<Move>,
    refusal: Option<String>,
}

/// What one app knows about the antenna.
#[derive(Default)]
pub(crate) struct Watch {
    /// 0 until the first order.
    id: u64,
    refused: Option<(u64, String)>,
    /// What the app was told last, and when.
    told: Option<(Option<Rotator>, Instant)>,
}

impl Mast {
    pub fn new(config: Option<&config::Rotator>) -> Self {
        Self {
            may_turn: AtomicBool::new(config.is_some_and(|r| r.others_may_turn)),
            next: AtomicU64::new(1),
            inside: Mutex::new(Inside {
                own: config.map(|c| (Rotor::connect(c.setup.clone()), c.clone())),
                lent: Lent::default(),
                last: None,
                moved: None,
                refused: None,
                logged: Connection::Connecting,
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inside> {
        crate::lock(&self.inside)
    }

    pub fn allow(&self, allowed: bool) {
        self.may_turn.store(allowed, Ordering::Relaxed);
    }

    pub fn allows(&self) -> bool {
        self.may_turn.load(Ordering::Relaxed)
    }

    pub fn lend(&self, rotator: Option<LentRotator>) {
        self.lock().lent.rotator = rotator;
    }

    pub fn take_move(&self) -> Option<Move> {
        self.lock().lent.wish.take()
    }

    pub fn refuse(&self, why: String) {
        self.lock().lent.refusal = Some(why);
    }

    /// Does what an app wants. `right` is whether the person who uses it may do that.
    pub fn take(&self, watch: &mut Watch, number: u64, what: Move, right: bool) {
        if watch.id == 0 {
            watch.id = self.next.fetch_add(1, Ordering::Relaxed);
        }
        let mut inside = self.lock();
        let done = match (self.allows(), right) {
            (true, true) => inside.act(what),
            (false, _) => {
                Err("Nobody at the remote station has allowed to turn the antenna".into())
            }
            (_, false) => Err("You may not turn the antenna of this station".into()),
        };
        watch.refused = match done {
            Ok(()) => {
                inside.moved = (what != Move::Stop).then(Instant::now);
                inside.last = Some((watch.id, number));
                inside.refused = None;
                None
            }
            Err(why) => Some((number, why)),
        };
    }

    /// Looks after it, whether somebody is there or not.
    pub fn follow(&self) {
        self.lock().follow(self.allows());
    }

    /// Tells an app how it is, if that is new or a while ago.
    pub fn tell(&self, watch: &mut Watch, mouth: &Mouth, right: bool) {
        let mut inside = self.lock();
        if let Some((_, number, why)) = inside.refused.take_if(|r| r.0 == watch.id) {
            watch.refused = Some((number, why));
        }
        let rotator = inside.rotator().map(|r| Rotator {
            name: r.name,
            status: r.status,
            limits: r.limits,
            may_turn: right && self.allows(),
            refused: watch.refused.clone(),
        });
        drop(inside);
        let is_old = |told: &(Option<Rotator>, Instant)| {
            told.0 != rotator || (rotator.is_some() && told.1.elapsed() > NEWS)
        };
        if watch.told.as_ref().is_none_or(is_old) {
            mouth.say(Message::Rotator(rotator.clone()));
            watch.told = Some((rotator, Instant::now()));
        }
    }

    /// The app is gone.
    pub fn leave(&self, watch: &Watch) {
        let mut inside = self.lock();
        if inside.last.is_some_and(|l| l.0 == watch.id) {
            inside.last = None;
            // What nobody has begun yet does not begin any more, but to stop is always right.
            inside.lent.wish.take_if(|w| *w != Move::Stop);
        }
    }

    pub fn close(&self) {
        let own = self.lock().own.take();
        if let Some((rotor, _)) = own {
            rotor.close();
        }
    }
}

impl Inside {
    fn rotator(&self) -> Option<LentRotator> {
        match &self.own {
            Some((rotor, config)) => Some(LentRotator {
                name: config.name.clone(),
                status: rotor.status(),
                limits: config.setup.limits,
            }),
            None => self.lent.rotator.clone(),
        }
    }

    fn act(&mut self, what: Move) -> Result<(), String> {
        let Some((rotor, config)) = &self.own else {
            let rotator = self.lent.rotator.as_ref();
            let rotator = rotator.ok_or("The remote station has no rotator")?;
            if rotator.status.connection != Connection::Connected {
                return Err("The rotator is not connected".into());
            }
            self.lent.wish = Some(what);
            return Ok(());
        };
        match (what, config.parking) {
            (Move::Turn { azimuth, elevation }, _) => rotor.turn(azimuth, elevation).map(|_| ()),
            (Move::Go(aim), _) => rotor.go(aim),
            (Move::Stop, _) => rotor.stop(),
            (Move::Park, Some((azimuth, elevation))) => rotor.turn(azimuth, elevation).map(|_| ()),
            (Move::Park, None) => rotor.park(),
        }
    }

    fn follow(&mut self, allowed: bool) {
        let refusal = match &self.own {
            Some((rotor, _)) => rotor.take_rejected(),
            None => self.lent.refusal.take(),
        };
        if let Some((why, (id, number))) = refusal.zip(self.last) {
            self.refused = Some((id, number, why));
        }
        self.log();
        let Some(moved) = self.moved else { return };
        if !allowed {
            // The permission was taken back, maybe because somebody goes to the mast.
            let _ = self.act(Move::Stop);
            self.moved = None;
        } else if moved.elapsed() > BEGINS && !self.rotator().is_some_and(|r| r.status.moving) {
            self.moved = None;
        }
    }

    fn log(&mut self) {
        let Some((rotor, config)) = &self.own else {
            return;
        };
        let now = rotor.status().connection;
        if now != self.logged {
            match &now {
                Connection::Connecting => {}
                Connection::Connected => log::info!("The rotator {} is connected", config.name),
                Connection::Retrying(why) | Connection::Refused(why) => {
                    log::info!("The rotator {} is not connected: {why}", config.name);
                }
            }
            self.logged = now;
        }
    }
}
