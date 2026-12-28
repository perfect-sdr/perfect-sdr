// SPDX-License-Identifier: MPL-2.0

//! Where the owner of the radio and the programs that use it meet.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use perfect_sdr_rig::{Connection, RadioMode, Said, Status, like};

/// How long a program waits until the owner has taken its wish. After that nobody may take it any more.
const ANSWER: Duration = Duration::from_secs(3);
/// A question that comes right after a change waits this long for the radio to have done it.
const SETTLE: Duration = Duration::from_millis(600);
/// From then on the wish counts as answered, until this time is over.
const HOLD: Duration = Duration::from_secs(3);
/// How often a waiting program looks whether its connection still counts.
const LOOK: Duration = Duration::from_millis(50);

/// What the radio is doing.
#[derive(Clone, Default)]
pub struct Radio {
    /// The same for a receiver of the app, which then has no key and few controls.
    pub status: Status,
    /// Whether the person lets programs transmit.
    pub allowed: bool,
}

impl Radio {
    pub fn is_connected(&self) -> bool {
        self.status.connection == Connection::Connected
    }
}

/// What a program wants from the radio.
#[derive(Clone, PartialEq, Debug)]
pub enum Wish {
    /// In Hz.
    Frequency(f64),
    /// One of the modes of the radio, by its name.
    Mode(String),
    /// One of its controls, among them `b` for the second frequency and `split`.
    Set(String, f64),
    /// With `sound` the radio takes the sound of the computer, if it knows the difference.
    Key {
        on: bool,
        sound: bool,
    },
    Morse(String),
    StopMorse,
    /// A command of the radio itself. It is answered.
    Raw(String),
}

impl Wish {
    /// Whether a question right after it has to wait, so that it is not answered with what was before.
    fn changes(&self) -> bool {
        matches!(
            self,
            Wish::Frequency(_) | Wish::Mode(_) | Wish::Key { .. } | Wish::Set(..)
        )
    }

    /// Whether it is done once and leaves no value of its own.
    fn is_once(&self) -> bool {
        const ONCE: [&str; 6] = ["swap", "equal", "band_up", "band_down", "rit_clear", "tune"];
        matches!(self, Wish::Set(name, _) if ONCE.contains(&name.as_str()))
    }

    fn is_same_kind(&self, other: &Wish) -> bool {
        match (self, other) {
            (Wish::Set(a, _), Wish::Set(b, _)) => a == b,
            _ => std::mem::discriminant(self) == std::mem::discriminant(other),
        }
    }
}

/// A wish on its way. Whoever takes it has to answer with [`Hub::answer`].
pub struct Order {
    pub wish: Wish,
    /// Who wants it, in words.
    pub who: String,
    number: u64,
    since: Instant,
    reply: Sender<Said<String>>,
}

/// Something that was asked for and may not show in the status yet.
struct Pending {
    wish: Wish,
    number: u64,
    since: Instant,
    /// How often the status had been published when the owner did it.
    done: Option<u64>,
}

struct Keyer {
    client: u64,
    done: Option<u64>,
}

#[derive(Default)]
struct State {
    radio: Radio,
    published: u64,
    pending: Vec<Pending>,
    keyer: Option<Keyer>,
    orders: VecDeque<Order>,
}

#[derive(Default)]
pub struct Hub {
    state: Mutex<State>,
    news: Condvar,
    number: AtomicU64,
}

impl Hub {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn number(&self) -> u64 {
        self.number.fetch_add(1, Ordering::Relaxed)
    }

    /// Tells the programs how the radio is now. Belongs before [`Hub::take`], again and again.
    pub fn publish(&self, radio: Radio) {
        let mut state = self.lock();
        state.published += 1;
        let (count, settled) = (state.published, radio.status.settled);
        let shows = |done: Option<u64>| settled && done.is_some_and(|d| d < count);
        state
            .pending
            .retain(|p| !shows(p.done) && p.since.elapsed() < HOLD);
        // The radio was let go by somebody else, for example because it took too long.
        let over = shows(state.keyer.as_ref().and_then(|k| k.done)) && !radio.status.sending;
        if over || !radio.is_connected() {
            state.keyer = None;
        }
        state.radio = radio;
        drop(state);
        self.news.notify_all();
    }

    /// What the programs want by now.
    pub fn take(&self) -> Vec<Order> {
        let mut state = self.lock();
        state.orders.drain(..).collect()
    }

    /// Says what came of a wish.
    pub fn answer(&self, order: &Order, result: Said<String>) {
        let mut state = self.lock();
        let done = Some(state.published);
        if result.is_err() {
            state.pending.retain(|p| p.number != order.number);
            if matches!(order.wish, Wish::Key { on: true, .. }) {
                state.keyer = None;
            }
        } else {
            for pending in &mut state.pending {
                if pending.number == order.number {
                    pending.done = done;
                }
            }
            if let (Wish::Key { on: true, .. }, Some(keyer)) = (&order.wish, &mut state.keyer) {
                keyer.done = done;
            }
        }
        drop(state);
        // Whoever asked may be gone.
        let _ = order.reply.send(result);
    }

    /// Whether one of the programs holds the key.
    pub fn is_keyed(&self) -> bool {
        self.lock().keyer.is_some()
    }

    /// How the radio is, with what was just asked for.
    pub fn radio(&self) -> Radio {
        let mut state = self.lock();
        loop {
            let left = state.pending.iter().map(|p| p.since.elapsed()).min();
            let left = left.and_then(|age| SETTLE.checked_sub(age));
            let Some(left) = left.filter(|l| !l.is_zero()) else {
                break;
            };
            state = match self.news.wait_timeout(state, left) {
                Ok(woken) => woken.0,
                Err(e) => e.into_inner().0,
            };
        }
        let mut radio = state.radio.clone();
        if radio.is_connected() {
            for pending in &state.pending {
                match &pending.wish {
                    Wish::Frequency(hz) => radio.status.frequency = Some(*hz),
                    Wish::Mode(name) => {
                        radio.status.mode = Some(RadioMode {
                            like: like(name),
                            name: name.clone(),
                        })
                    }
                    Wish::Set(name, value) if !pending.wish.is_once() => {
                        radio.status.values.insert(name.clone(), *value);
                    }
                    Wish::Key { on, .. } => radio.status.sending = *on,
                    _ => {}
                }
            }
        }
        radio
    }

    fn put(&self, state: &mut State, wish: Wish, who: &str, reply: Sender<Said<String>>) -> u64 {
        let number = self.number();
        let since = Instant::now();
        if wish.changes() {
            // After the frequencies have changed places, what was asked for before says nothing any more.
            let moves = wish.is_once();
            let place = |w: &Wish| match w {
                Wish::Frequency(_) | Wish::Mode(_) => true,
                Wish::Set(name, _) => name == "b",
                _ => false,
            };
            state
                .pending
                .retain(|p| !p.wish.is_same_kind(&wish) && !(moves && place(&p.wish)));
            state.pending.push(Pending {
                wish: wish.clone(),
                number,
                since,
                done: None,
            });
        }
        let order = Order {
            wish,
            who: who.into(),
            number,
            since,
            reply,
        };
        match order.wish {
            // Nothing is more urgent.
            Wish::Key { on: false, .. } | Wish::StopMorse => state.orders.push_front(order),
            _ => state.orders.push_back(order),
        }
        number
    }

    /// Asks for something and waits until the owner says what came of it, or until `closed` says that there is no point.
    pub(crate) fn ask(
        &self,
        client: u64,
        who: &str,
        wish: Wish,
        closed: impl Fn() -> bool,
    ) -> Said<String> {
        let mut state = self.lock();
        match &wish {
            Wish::Key { on: true, .. } => match &state.keyer {
                Some(keyer) if keyer.client == client => return Ok(String::new()),
                Some(_) => return Err("Another program is transmitting".into()),
                None if !state.radio.allowed => {
                    return Err("Switch on Allow transmitting first".into());
                }
                None => state.keyer = Some(Keyer { client, done: None }),
            },
            // What the app itself sends is not theirs to end.
            Wish::Key { on: false, .. } => {
                if state.keyer.take().is_none() {
                    return Ok(String::new());
                }
            }
            _ => {}
        }
        let keys = matches!(wish, Wish::Key { on: true, .. });
        let (reply, answer) = channel();
        let number = self.put(&mut state, wish, who, reply);
        drop(state);
        let end = Instant::now() + ANSWER;
        while Instant::now() < end && !closed() {
            match answer.recv_timeout(LOOK) {
                Ok(result) => return result,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        let mut state = self.lock();
        state.orders.retain(|o| o.number != number);
        state.pending.retain(|p| p.number != number);
        drop(state);
        if keys {
            // Perhaps it was done just now.
            self.let_go(client, who);
        }
        Err("The app does not answer".into())
    }

    /// Lets the radio go if this program holds the key. Waits for nobody.
    pub(crate) fn let_go(&self, client: u64, who: &str) {
        let mut state = self.lock();
        if state.keyer.as_ref().is_some_and(|k| k.client == client) {
            state.keyer = None;
            let off = Wish::Key {
                on: false,
                sound: false,
            };
            // The wish to key may not have been taken yet.
            state
                .orders
                .retain(|o| !matches!(o.wish, Wish::Key { on: true, .. }));
            self.put(&mut state, off, who, channel().0);
        }
    }
}

impl Order {
    /// Whether it still makes sense to do it.
    pub fn is_fresh(&self) -> bool {
        self.since.elapsed() < ANSWER || matches!(self.wish, Wish::Key { on: false, .. })
    }
}
