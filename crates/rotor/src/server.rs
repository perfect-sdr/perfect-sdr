// SPDX-License-Identifier: MPL-2.0

//! Lets other programs turn the antenna and see where it is, in the ways they already know.

mod messages;
mod rotctld;

use std::io::ErrorKind;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::{PST_PORT, ROTCTLD_PORT};

/// N1MM Logger+ always sends to this one.
pub const N1MM_PORT: u16 = 12040;

/// How long it takes at most until a thread notices that it should end.
const WAIT: Duration = Duration::from_millis(50);

/// What another program speaks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Speaks {
    /// As rotctld of Hamlib, over TCP.
    Rotctld,
    /// As the UDP control of PstRotator.
    PstRotator,
    /// The messages of N1MM Logger+ to its program for rotators, over UDP.
    N1mm,
}

impl Speaks {
    pub const ALL: [Self; 3] = [Self::Rotctld, Self::PstRotator, Self::N1mm];

    /// The port where other programs look for it if nobody changed it.
    pub fn usual_port(self) -> u16 {
        match self {
            Self::Rotctld => ROTCTLD_PORT,
            Self::PstRotator => PST_PORT,
            Self::N1mm => N1MM_PORT,
        }
    }
}

/// What another program wants.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Order {
    Turn {
        /// Compass direction from 0 to 360.
        azimuth: f64,
        /// From -90 to 180.
        elevation: Option<f64>,
    },
    Stop,
    Park,
}

/// What other programs are told about the antenna.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Seen {
    /// Compass direction and elevation. `None` if no rotator is connected.
    pub position: Option<(f64, f64)>,
    pub moving: bool,
}

/// Why an order was not taken.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Refusal {
    NoDirection,
    NoRotator,
}

/// What the app and the other programs have in common.
#[derive(Default)]
struct Board {
    seen: Seen,
    /// Never more than a stop and one other order, because only the last one matters.
    orders: Vec<Order>,
    /// Where another program has sent the antenna, until it has got there.
    target: Option<(f64, Option<f64>)>,
}

impl Board {
    /// What is left out stays as it is.
    fn turn(&mut self, azimuth: Option<f64>, elevation: Option<f64>) -> Result<(), Refusal> {
        // Not a number is in no range.
        if azimuth.is_some_and(|a| !(-180.0..=450.0).contains(&a))
            || elevation.is_some_and(|e| !(-90.0..=180.0).contains(&e))
        {
            return Err(Refusal::NoDirection);
        }
        let position = self.seen.position.ok_or(Refusal::NoRotator)?;
        let before = self.target;
        let azimuth = azimuth
            .or(before.map(|b| b.0))
            .unwrap_or(position.0)
            .rem_euclid(360.0);
        let elevation = elevation.or(before.and_then(|b| b.1));
        self.orders.retain(|o| *o == Order::Stop);
        self.orders.push(Order::Turn { azimuth, elevation });
        self.target = Some((azimuth, elevation));
        Ok(())
    }

    /// Is always taken, and nothing from before is done any more.
    fn stop(&mut self) {
        self.orders = vec![Order::Stop];
        self.target = None;
    }

    fn park(&mut self) -> Result<(), Refusal> {
        self.seen.position.ok_or(Refusal::NoRotator)?;
        self.orders.retain(|o| *o == Order::Stop);
        self.orders.push(Order::Park);
        self.target = None;
        Ok(())
    }

    fn show(&mut self, mut seen: Seen) {
        seen.position = seen
            .position
            .filter(|(a, e)| a.is_finite() && e.is_finite())
            .map(|(a, e)| (a.rem_euclid(360.0), e));
        if seen.position.is_none() {
            // Nothing begins to turn when the rotator is back much later.
            self.orders.retain(|o| *o == Order::Stop);
        }
        if seen.position.is_none() || self.seen.moving && !seen.moving {
            self.target = None;
        }
        self.seen = seen;
    }
}

#[derive(Default)]
struct Shared {
    board: Mutex<Board>,
    stop: AtomicBool,
}

impl Shared {
    fn board(&self) -> MutexGuard<'_, Board> {
        self.board.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn ends(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

/// Answers other programs until it is dropped. The port is free then.
pub struct Server {
    shared: Arc<Shared>,
    address: SocketAddr,
    thread: Option<JoinHandle<()>>,
}

impl Server {
    /// With `others` it also answers other computers. Port 0 takes any free one.
    pub fn start(speaks: Speaks, port: u16, others: bool) -> Result<Self, String> {
        let host = match others {
            true => Ipv4Addr::UNSPECIFIED,
            false => Ipv4Addr::LOCALHOST,
        };
        let place = SocketAddr::new(IpAddr::V4(host), port);
        let wrong = |e: std::io::Error| match e.kind() {
            ErrorKind::AddrInUse => format!("Port {port} is used by another program"),
            ErrorKind::PermissionDenied => format!("The system does not allow port {port}"),
            _ => format!("Port {port} cannot be used: {e}"),
        };
        let shared = Arc::new(Shared::default());
        let board = shared.clone();
        let (address, thread) = match speaks {
            Speaks::Rotctld => {
                let listener = TcpListener::bind(place).map_err(wrong)?;
                listener.set_nonblocking(true).map_err(wrong)?;
                let address = listener.local_addr().map_err(wrong)?;
                let thread = std::thread::spawn(move || rotctld::serve(&listener, &board));
                (address, thread)
            }
            Speaks::PstRotator | Speaks::N1mm => {
                let socket = UdpSocket::bind(place).map_err(wrong)?;
                socket.set_nonblocking(true).map_err(wrong)?;
                let address = socket.local_addr().map_err(wrong)?;
                let back = address.port().checked_add(1);
                let back = back.ok_or("This port is not possible")?;
                let thread = std::thread::spawn(move || messages::serve(&socket, back, &board));
                (address, thread)
            }
        };
        Ok(Self {
            shared,
            address,
            thread: Some(thread),
        })
    }

    /// Where it really listens.
    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// Tells it where the antenna is. Meant to be called often. Without a position other programs hear that there is no
    /// rotator, and only a stop is taken from them. For a rotator that never tells where it is, show where it was sent.
    pub fn show(&self, seen: Seen) {
        self.shared.board().show(seen);
    }

    /// The orders that came since the last call, the oldest first. Only the last turn is among them, and nothing from
    /// before a stop.
    pub fn orders(&self) -> Vec<Order> {
        std::mem::take(&mut self.shared.board().orders)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(azimuth: f64, elevation: Option<f64>) -> Order {
        Order::Turn { azimuth, elevation }
    }

    fn there() -> Board {
        let mut board = Board::default();
        board.show(Seen {
            position: Some((10.0, 5.0)),
            moving: false,
        });
        board
    }

    #[test]
    fn only_the_last_turn_after_a_stop_matters() {
        let mut board = there();
        for azimuth in 0..200 {
            board.turn(Some(f64::from(azimuth)), None).unwrap();
        }
        assert_eq!(board.orders, [turn(199.0, None)]);
        board.stop();
        assert_eq!(board.orders, [Order::Stop]);
        board.turn(Some(20.0), Some(30.0)).unwrap();
        board.park().unwrap();
        board.turn(Some(-90.0), None).unwrap();
        assert_eq!(board.orders, [Order::Stop, turn(270.0, None)]);
    }

    #[test]
    fn one_axis_leaves_the_other_alone() {
        let mut board = there();
        board.turn(None, Some(40.0)).unwrap();
        assert_eq!(board.orders, [turn(10.0, Some(40.0))]);
        board.turn(Some(90.0), None).unwrap();
        assert_eq!(board.orders, [turn(90.0, Some(40.0))]);
    }

    #[test]
    fn refuses_what_is_no_direction() {
        let mut board = there();
        for wrong in [f64::NAN, f64::INFINITY, -181.0, 450.1, 1e300] {
            assert_eq!(board.turn(Some(wrong), None), Err(Refusal::NoDirection));
            assert_eq!(board.turn(None, Some(wrong)), Err(Refusal::NoDirection));
        }
        assert!(board.orders.is_empty());
    }

    #[test]
    fn nothing_waits_for_a_rotator_that_is_gone() {
        let mut board = there();
        board.turn(Some(90.0), None).unwrap();
        board.show(Seen::default());
        assert!(board.orders.is_empty());
        assert_eq!(board.turn(Some(90.0), None), Err(Refusal::NoRotator));
        assert_eq!(board.park(), Err(Refusal::NoRotator));
        board.stop();
        assert_eq!(board.orders, [Order::Stop]);
    }
}
