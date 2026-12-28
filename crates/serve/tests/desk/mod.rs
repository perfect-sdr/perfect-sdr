// SPDX-License-Identifier: MPL-2.0

//! A made-up radio with somebody who takes care of it, as the app does.

#![allow(dead_code)]

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use perfect_sdr_rig::{Address, Rig, Status, definition};
use perfect_sdr_serve::{Hub, Radio, Server, Setup, Way, Wish};
use perfect_sdr_wait::arrives;

pub struct Station {
    pub hub: Arc<Hub>,
    pub allowed: Arc<AtomicBool>,
    pub status: Arc<Mutex<Status>>,
    /// Every wish that arrived.
    pub wishes: Arc<Mutex<Vec<Wish>>>,
    stop: Arc<AtomicBool>,
}

impl Drop for Station {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Station {
    pub fn new(model: &str) -> Self {
        let station = Self {
            hub: Arc::default(),
            allowed: Arc::default(),
            status: Arc::default(),
            wishes: Arc::default(),
            stop: Arc::default(),
        };
        let rig = Rig::connect(Address::Pretend(definition(model).unwrap()));
        let (hub, allowed) = (station.hub.clone(), station.allowed.clone());
        let (status, wishes) = (station.status.clone(), station.wishes.clone());
        let stop = station.stop.clone();
        std::thread::spawn(move || {
            let mut raw = Vec::new();
            while !stop.load(Ordering::Relaxed) {
                let allowed = allowed.load(Ordering::Relaxed);
                rig.allow_sending(allowed);
                let now = rig.status();
                *status.lock().unwrap() = now.clone();
                hub.publish(Radio {
                    status: now,
                    allowed,
                });
                for order in hub.take() {
                    wishes.lock().unwrap().push(order.wish.clone());
                    let done = match &order.wish {
                        Wish::Frequency(hz) => {
                            rig.set_frequency(*hz);
                            Ok(())
                        }
                        Wish::Mode(name) => {
                            rig.set_mode_named(name);
                            Ok(())
                        }
                        Wish::Set(name, value) => rig.set(name, *value),
                        Wish::Key { on, sound } => rig.key(*on, *sound),
                        Wish::Morse(text) => rig.send_morse(text),
                        Wish::StopMorse => {
                            rig.stop_sending();
                            Ok(())
                        }
                        Wish::Raw(command) => {
                            let answer = rig.raw(command);
                            raw.push((order, answer));
                            continue;
                        }
                    };
                    hub.answer(&order, done.map(|()| String::new()));
                }
                raw.retain(|(order, answer)| match answer.try_recv() {
                    Ok(answer) => {
                        hub.answer(order, answer);
                        false
                    }
                    Err(_) => true,
                });
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        station.until("connected", |s| s.frequency.is_some());
        station
    }

    pub fn allow(&self) {
        self.allowed.store(true, Ordering::Relaxed);
        // It has to be published before a program may count on it.
        let end = Instant::now() + Duration::from_secs(5);
        while !self.hub.radio().allowed {
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[track_caller]
    pub fn until(&self, what: &str, done: impl Fn(&Status) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            let status = self.status.lock().unwrap().clone();
            if done(&status) {
                return;
            }
            assert!(Instant::now() < end, "{what}: {status:?}");
            std::thread::sleep(Duration::from_millis(3));
        }
    }

    pub fn serve(&self, way: Way) -> Server {
        let setup = Setup {
            way,
            port: 0,
            open: false,
        };
        Server::start(&setup, self.hub.clone()).unwrap()
    }
}

/// A program that is connected.
pub struct Program {
    pub stream: TcpStream,
    heard: Vec<u8>,
}

impl Program {
    pub fn connect(server: &Server) -> Self {
        let stream = TcpStream::connect(("127.0.0.1", server.about().port)).unwrap();
        stream.set_nodelay(true).unwrap();
        Self {
            stream,
            heard: Vec::new(),
        }
    }

    pub fn send(&mut self, bytes: impl AsRef<[u8]>) {
        self.stream.write_all(bytes.as_ref()).unwrap();
    }

    /// Everything up to and with this end.
    #[track_caller]
    pub fn hear(&mut self, ends: impl Fn(&[u8]) -> Option<usize>) -> Vec<u8> {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            if let Some(count) = ends(&self.heard) {
                return self.heard.drain(..count).collect();
            }
            assert!(Instant::now() < end, "only {:?}", self.heard);
            if arrives(&self.stream, Duration::from_millis(50)).is_ok() {
                let mut buffer = [0; 8192];
                let count = self.stream.read(&mut buffer).unwrap();
                assert!(count > 0, "closed after {:?}", self.heard);
                self.heard.extend(&buffer[..count]);
            }
        }
    }

    /// Up to a certain text.
    #[track_caller]
    pub fn until(&mut self, last: &str) -> String {
        let last = last.as_bytes();
        let heard = self.hear(|h| {
            let mut places = h.windows(last.len());
            Some(places.position(|w| w == last)? + last.len())
        });
        String::from_utf8(heard).unwrap()
    }

    /// Whether the other side has ended the connection.
    pub fn is_closed(&mut self) -> bool {
        arrives(&self.stream, Duration::from_secs(10)).is_ok()
            && matches!(self.stream.read(&mut [0; 16]), Ok(0) | Err(_))
    }
}
