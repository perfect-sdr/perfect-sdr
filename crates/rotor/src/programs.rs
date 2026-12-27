// SPDX-License-Identifier: MPL-2.0

//! Other programs that turn the antenna: rotctld of Hamlib, as its manual page describes it, and PstRotator, as the
//! chapter "UDP Control" of its manual does. Both are programs of their own that are only spoken to.

use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs, UdpSocket};
use std::time::{Duration, Instant};

use perfect_sdr_wait::arrives;

use crate::line::{connect, host_and_port};
use crate::{Aim, Error, Link, Reading, Result, lost};

pub const ROTCTLD_PORT: u16 = 4533;
pub const PST_PORT: u16 = 12000;

/// Hamlib itself waits for a slow controller and tries several times.
const TIMEOUT: Duration = Duration::from_secs(6);

pub struct Rotctld {
    stream: BufReader<TcpStream>,
    elevation: bool,
}

impl Rotctld {
    pub fn connect(address: &str, elevation: bool) -> Result<Self> {
        let stream = connect(address, Some(ROTCTLD_PORT))?;
        stream.set_read_timeout(Some(TIMEOUT)).map_err(lost)?;
        let mut link = Self {
            stream: BufReader::new(stream),
            elevation,
        };
        link.read()?;
        Ok(link)
    }

    fn line(&mut self) -> Result<String> {
        let mut line = String::new();
        match self.stream.read_line(&mut line) {
            Ok(0) => Err(lost("rotctld has closed the connection")),
            Ok(_) => Ok(line.trim().to_string()),
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                Err(lost("rotctld does not answer"))
            }
            Err(e) => Err(lost(e)),
        }
    }

    /// Sends a command and returns the first line of the answer.
    fn ask(&mut self, command: &str) -> Result<String> {
        let stream = self.stream.get_mut();
        stream
            .write_all(format!("{command}\n").as_bytes())
            .map_err(lost)?;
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
        Ok(Some(Reading {
            azimuth: number(&first)?,
            elevation: self.elevation.then_some(number(&second)?),
            fault: None,
        }))
    }

    fn turn(&mut self, to: Aim) -> Result<()> {
        let elevation = to.elevation.unwrap_or(0.0);
        self.ask(&format!("P {:.1} {elevation:.1}", to.azimuth))
            .map(|_| ())
    }

    fn stop(&mut self) -> Result<()> {
        self.ask("S").map(|_| ())
    }

    fn park(&mut self) -> Result<()> {
        self.ask("K").map(|_| ())
    }
}

pub struct PstRotator {
    socket: UdpSocket,
    there: SocketAddr,
    elevation: bool,
}

impl PstRotator {
    pub fn connect(address: &str, elevation: bool) -> Result<Self> {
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
            elevation,
        };
        link.read()?;
        Ok(link)
    }

    fn tell(&self, content: &str) -> Result<()> {
        let sent = self
            .socket
            .send_to(format!("<PST>{content}</PST>").as_bytes(), self.there);
        sent.map(|_| ()).map_err(|_| Self::silent())
    }

    fn silent() -> Error {
        lost("PstRotator does not answer. Its setting UDP Control must be on")
    }

    fn ask(&self, name: &str) -> Result<f64> {
        for _ in 0..3 {
            self.tell(&format!("{name}?"))?;
            let end = Instant::now() + Duration::from_millis(700);
            while Instant::now() < end {
                let mut bytes = [0; 512];
                // An error only means that nothing listens there at the moment.
                let come = arrives(&self.socket, Duration::from_millis(100));
                let Ok((count, from)) = come.and_then(|()| self.socket.recv_from(&mut bytes))
                else {
                    continue;
                };
                if from.ip() != self.there.ip() {
                    continue;
                }
                let text = String::from_utf8_lossy(&bytes[..count]);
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
            azimuth: self.ask("AZ")?,
            elevation: match self.elevation {
                true => Some(self.ask("EL")?),
                false => None,
            },
            fault: None,
        }))
    }

    fn turn(&mut self, to: Aim) -> Result<()> {
        // It finds the way around the stop by itself.
        let azimuth = to.azimuth.rem_euclid(360.0);
        let up = to
            .elevation
            .map(|e| format!("<ELEVATION>{e:.1}</ELEVATION>"));
        self.tell(&format!(
            "<TRACK>0</TRACK><AZIMUTH>{azimuth:.1}</AZIMUTH>{}",
            up.unwrap_or_default()
        ))
    }

    fn stop(&mut self) -> Result<()> {
        self.tell("<STOP>1</STOP>")
    }

    fn park(&mut self) -> Result<()> {
        self.tell("<PARK>1</PARK>")
    }
}
