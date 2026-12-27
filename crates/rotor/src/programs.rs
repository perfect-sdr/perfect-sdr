// SPDX-License-Identifier: MPL-2.0

//! Other programs that turn the antenna: rotctld of Hamlib, as its manual page describes it, and PstRotator, as the
//! chapter "UDP Control" of its manual does. Both are programs of their own that are only spoken to.

use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs, UdpSocket};
use std::time::{Duration, Instant};

use perfect_sdr_wait::arrives;

use crate::line::{connect, host_and_port};
use crate::log::Log;
use crate::{Aim, Axes, Error, Link, Reading, Result, lost};

pub const ROTCTLD_PORT: u16 = 4533;
pub const PST_PORT: u16 = 12000;

/// Hamlib itself waits for a slow controller and tries several times.
const TIMEOUT: Duration = Duration::from_secs(6);
/// How long the answer to a typed command may take.
const TYPED: Duration = Duration::from_secs(2);

pub struct Rotctld {
    stream: BufReader<TcpStream>,
    axes: Axes,
    /// Where the direction is, which a command for the elevation has to repeat.
    azimuth: f64,
    log: Log,
}

impl Rotctld {
    pub fn connect(address: &str, axes: Axes, log: Log) -> Result<Self> {
        let stream = connect(address, Some(ROTCTLD_PORT))?;
        stream.set_read_timeout(Some(TIMEOUT)).map_err(lost)?;
        let mut link = Self {
            stream: BufReader::new(stream),
            axes,
            azimuth: 0.0,
            log,
        };
        link.read()?;
        Ok(link)
    }

    fn line(&mut self) -> Result<String> {
        let mut line = String::new();
        let read = self.stream.read_line(&mut line);
        self.log.received(line.as_bytes());
        match read {
            Ok(0) => Err(lost("rotctld has closed the connection")),
            Ok(_) => Ok(line.trim().to_string()),
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                Err(lost("rotctld does not answer"))
            }
            Err(e) => Err(lost(e)),
        }
    }

    /// Whether something has come, or comes in this time.
    fn has_more(&self, wait: Duration) -> bool {
        !self.stream.buffer().is_empty() || arrives(self.stream.get_ref(), wait).is_ok()
    }

    fn send(&mut self, bytes: &[u8]) -> Result<()> {
        // The rest of an answer that nobody waited for.
        while self.has_more(Duration::ZERO) {
            self.line()?;
        }
        self.log.sent(bytes);
        self.stream.get_mut().write_all(bytes).map_err(lost)
    }

    /// Sends a command and returns the first line of the answer.
    fn ask(&mut self, command: &str) -> Result<String> {
        self.send(format!("{command}\n").as_bytes())?;
        let answer = self.line()?;
        match answer.strip_prefix("RPRT ") {
            None | Some("0") => Ok(answer),
            // The codes of Hamlib for a rotator that is off or not plugged in: IO error, timeout, broken bus.
            Some("-5" | "-6" | "-13" | "-14") => {
                Err(lost("rotctld runs, but the rotator does not answer it"))
            }
            Some(_) => Err(Error::Rejected),
        }
    }
}

impl Link for Rotctld {
    fn read(&mut self) -> Result<Option<Reading>> {
        let first = match self.ask("p") {
            // Some rotators can only be turned.
            Err(Error::Rejected) => return Ok(None),
            other => other?,
        };
        let second = self.line()?;
        let number = |text: &str| {
            let number: Option<f64> = text.parse().ok();
            number
                .filter(|n| n.is_finite())
                .ok_or_else(|| lost("this is no rotctld"))
        };
        self.azimuth = number(&first)?;
        Ok(Some(Reading {
            azimuth: self.azimuth,
            elevation: match self.axes {
                Axes::Azimuth => None,
                _ => Some(number(&second)?),
            },
            fault: None,
        }))
    }

    fn turn(&mut self, to: Aim) -> Result<()> {
        let elevation = to.elevation.unwrap_or(0.0);
        let azimuth = match self.axes {
            Axes::Elevation => self.azimuth,
            _ => to.azimuth,
        };
        self.ask(&format!("P {azimuth:.1} {elevation:.1}"))
            .map(|_| ())
    }

    fn stop(&mut self) -> Result<()> {
        self.ask("S").map(|_| ())
    }

    fn park(&mut self) -> Result<()> {
        self.ask("K").map(|_| ())
    }

    fn raw(&mut self, bytes: &[u8]) -> Result<()> {
        self.send(bytes)?;
        let mut wait = TYPED;
        while self.has_more(wait) {
            self.line()?;
            wait = Duration::from_millis(100);
        }
        Ok(())
    }
}

pub struct PstRotator {
    socket: UdpSocket,
    there: SocketAddr,
    axes: Axes,
    log: Log,
}

impl PstRotator {
    pub fn connect(address: &str, axes: Axes, log: Log) -> Result<Self> {
        let (host, port) = host_and_port(address, Some(PST_PORT))?;
        let back = port
            .checked_add(1)
            .ok_or_else(|| Error::Refused("This port is not possible".into()))?;
        // It answers to the port behind its own.
        let socket = UdpSocket::bind(("0.0.0.0", back)).map_err(|_| {
            lost(format!(
                "port {back} of this device is used by another program"
            ))
        })?;
        // The socket above cannot reach the newer kind of address.
        let there = (host.as_str(), port).to_socket_addrs().ok();
        let there = there.and_then(|mut all| all.find(SocketAddr::is_ipv4));
        let there = there.ok_or_else(|| lost(format!("{host} is unknown")))?;
        let mut link = Self {
            socket,
            there,
            axes,
            log,
        };
        link.read()?;
        Ok(link)
    }

    fn tell(&self, content: &str) -> Result<()> {
        self.send(format!("<PST>{content}</PST>").as_bytes())
    }

    fn send(&self, bytes: &[u8]) -> Result<()> {
        self.log.sent(bytes);
        let sent = self.socket.send_to(bytes, self.there);
        sent.map(|_| ()).map_err(|_| Self::silent())
    }

    /// The next answer, if one comes in this time.
    fn hear(&self, wait: Duration) -> Option<String> {
        let mut bytes = [0; 512];
        // An error only means that nothing listens there at the moment.
        let come = arrives(&self.socket, wait);
        let (count, _) = come
            .and_then(|()| self.socket.recv_from(&mut bytes))
            .ok()
            .filter(|(_, from)| from.ip() == self.there.ip())?;
        self.log.received(&bytes[..count]);
        Some(String::from_utf8_lossy(&bytes[..count]).into_owned())
    }

    fn silent() -> Error {
        lost("PstRotator does not answer. Its setting UDP Control must be on")
    }

    fn ask(&self, name: &str) -> Result<f64> {
        for _ in 0..3 {
            self.tell(&format!("{name}?"))?;
            let end = Instant::now() + Duration::from_millis(700);
            while Instant::now() < end {
                let Some(text) = self.hear(Duration::from_millis(100)) else {
                    continue;
                };
                let value = text.split(['\r', '\n']).find_map(|l| {
                    l.trim()
                        .strip_prefix(name)?
                        .strip_prefix(':')?
                        .trim()
                        .parse()
                        .ok()
                });
                if let Some(value) = value.filter(|v: &f64| v.is_finite()) {
                    return Ok(value);
                }
            }
        }
        Err(Self::silent())
    }
}

impl Link for PstRotator {
    fn read(&mut self) -> Result<Option<Reading>> {
        Ok(Some(Reading {
            azimuth: match self.axes {
                Axes::Elevation => 0.0,
                _ => self.ask("AZ")?,
            },
            elevation: match self.axes {
                Axes::Azimuth => None,
                _ => Some(self.ask("EL")?),
            },
            fault: None,
        }))
    }

    fn turn(&mut self, to: Aim) -> Result<()> {
        let mut content = String::from("<TRACK>0</TRACK>");
        if self.axes != Axes::Elevation {
            // It finds the way around the stop by itself.
            let azimuth = to.azimuth.rem_euclid(360.0);
            content += &format!("<AZIMUTH>{azimuth:.1}</AZIMUTH>");
        }
        if let Some(e) = to.elevation {
            content += &format!("<ELEVATION>{e:.1}</ELEVATION>");
        }
        self.tell(&content)
    }

    fn stop(&mut self) -> Result<()> {
        self.tell("<STOP>1</STOP>")
    }

    fn park(&mut self) -> Result<()> {
        self.tell("<PARK>1</PARK>")
    }

    fn raw(&mut self, bytes: &[u8]) -> Result<()> {
        self.send(bytes)?;
        let mut wait = TYPED;
        while self.hear(wait).is_some() {
            wait = Duration::from_millis(100);
        }
        Ok(())
    }
}
