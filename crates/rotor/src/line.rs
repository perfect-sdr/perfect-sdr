// SPDX-License-Identifier: MPL-2.0

//! The bytes to and from a controller, on a serial port or through a device in the network that has one.

use std::io::{ErrorKind, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

use perfect_sdr_wait::Patient;

use crate::{Error, Result, lost};

/// How long one attempt to read waits.
const WAIT: Duration = Duration::from_millis(40);

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Parity {
    #[default]
    None,
    Even,
    Odd,
}

/// How a serial port is used, beside its speed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Serial {
    /// 7 or 8.
    pub data_bits: u8,
    pub parity: Parity,
    /// 1 or 2.
    pub stop_bits: u8,
    pub dtr: bool,
    pub rts: bool,
}

impl Default for Serial {
    fn default() -> Self {
        Self {
            data_bits: 8,
            parity: Parity::None,
            stop_bits: 1,
            dtr: true,
            rts: true,
        }
    }
}

trait Wire: Read + Write + Send {}
impl<T: Read + Write + Send> Wire for T {}

pub struct Line(Box<dyn Wire>);

/// Whether an address means a serial port of this computer and not one in the network.
pub fn is_serial(address: &str) -> bool {
    let address = address.trim();
    let number = address.get(3..).unwrap_or("");
    let com = address
        .get(..3)
        .is_some_and(|c| c.eq_ignore_ascii_case("com"));
    address.starts_with('/')
        || address.starts_with(r"\\")
        || (com && !number.is_empty() && number.chars().all(|c| c.is_ascii_digit()))
}

/// The serial ports of this computer, those of USB adapters first.
pub fn serial_ports() -> Vec<String> {
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    {
        let found = serial2::SerialPort::available_ports().unwrap_or_default();
        let mut names: Vec<String> = found
            .into_iter()
            .map(|p| p.to_string_lossy().into_owned())
            // On a Mac every port has a second name, which waits for a modem to call.
            .filter(|p| !p.starts_with("/dev/tty."))
            .collect();
        names.sort_by_key(|p| {
            let p = p.to_lowercase();
            (!(p.contains("usb") || p.contains("acm")), p.len(), p)
        });
        names
    }
    #[cfg(any(target_os = "ios", target_os = "android"))]
    Vec::new()
}

/// Splits an address into host and port.
pub fn host_and_port(address: &str, usual: Option<u16>) -> Result<(String, u16)> {
    let address = address.trim();
    let wrong = || Error::Refused(format!("\"{address}\" is no address"));
    let (host, port) = match address.rsplit_once(':') {
        // More than one colon without brackets is an IPv6 address without a port.
        Some((host, port)) if !host.contains(':') || host.ends_with(']') => {
            (host, port.parse().map_err(|_| wrong())?)
        }
        _ => {
            let missing = || {
                Error::Refused(format!(
                    "The port is missing in \"{address}\", such as {address}:4001"
                ))
            };
            let usual = match address.is_empty() {
                true => return Err(Error::Refused("The address is missing".into())),
                false => usual.ok_or_else(missing)?,
            };
            (address, usual)
        }
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    if host.is_empty() || host.contains(char::is_whitespace) || port == 0 {
        return Err(wrong());
    }
    Ok((host.into(), port))
}

/// Connects to a program or device in the network.
pub fn connect(address: &str, usual: Option<u16>) -> Result<TcpStream> {
    let (host, port) = host_and_port(address, usual)?;
    let mut last = lost(format!("{host} is unknown"));
    let places = (host.as_str(), port)
        .to_socket_addrs()
        .map_err(|_| last.clone())?;
    for place in places {
        match TcpStream::connect_timeout(&place, Duration::from_secs(3)) {
            Ok(stream) => {
                stream.set_nodelay(true).map_err(lost)?;
                stream
                    .set_write_timeout(Some(Duration::from_secs(3)))
                    .map_err(lost)?;
                return Ok(stream);
            }
            Err(e) if e.kind() == ErrorKind::ConnectionRefused => {
                last = lost(format!("nothing answers on {host}, port {port}"));
            }
            Err(e) => last = lost(e),
        }
    }
    Err(last)
}

#[cfg(not(any(target_os = "ios", target_os = "android")))]
fn open_serial(name: &str, baud: u32) -> Result<Line> {
    let mut port = serial2::SerialPort::open(name, baud).map_err(|e| match e.kind() {
        ErrorKind::PermissionDenied => lost(format!("{name} may not be used by you or is in use")),
        ErrorKind::NotFound => lost(format!("{name} is not there")),
        _ => lost(format!("{name}: {e}")),
    })?;
    port.set_read_timeout(WAIT).map_err(lost)?;
    port.set_write_timeout(Duration::from_secs(3))
        .map_err(lost)?;
    Ok(Line(Box::new(port)))
}

#[cfg(any(target_os = "ios", target_os = "android"))]
fn open_serial(_: &str, _: u32) -> Result<Line> {
    Err(Error::Refused(
        "This device has no serial ports. Use the address of a rotator in the network".into(),
    ))
}

impl Line {
    /// Opens a serial port, or the network if the address looks like that.
    pub fn open(address: &str, baud: u32, usual: Option<u16>) -> Result<Self> {
        let address = address.trim();
        if is_serial(address) {
            return open_serial(address, baud);
        }
        let stream = connect(address, usual)?;
        Ok(Self(Box::new(Patient { stream, wait: WAIT })))
    }

    pub fn send(&mut self, bytes: &[u8]) -> Result<()> {
        self.0
            .write_all(bytes)
            .and_then(|()| self.0.flush())
            .map_err(lost)
    }

    /// Adds what has arrived. Returns whether there was something.
    fn receive(&mut self, into: &mut Vec<u8>) -> Result<bool> {
        let mut part = [0; 256];
        match self.0.read(&mut part) {
            Ok(0) => Err(lost("the connection was closed")),
            Ok(n) => {
                into.extend(&part[..n]);
                Ok(true)
            }
            Err(e)
                if matches!(
                    e.kind(),
                    ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
                ) =>
            {
                Ok(false)
            }
            Err(e) => Err(lost(e)),
        }
    }

    /// Takes everything that is still on its way from before.
    pub fn clear(&mut self) -> Result<Vec<u8>> {
        let mut old = Vec::new();
        // Something that never stops talking must not hold this forever.
        while old.len() < 4096 && self.receive(&mut old)? {}
        Ok(old)
    }

    /// Asks and waits until `read` understands what has come. `None` if it does not in this time.
    pub fn ask<T>(
        &mut self,
        question: &[u8],
        patience: Duration,
        read: impl Fn(&[u8]) -> Option<T>,
    ) -> Result<Option<T>> {
        self.clear()?;
        self.send(question)?;
        let end = Instant::now() + patience;
        let mut answer = Vec::new();
        while Instant::now() < end && answer.len() < 4096 {
            if self.receive(&mut answer)?
                && let Some(result) = read(&answer)
            {
                return Ok(Some(result));
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_serial_ports_from_hosts() {
        for serial in [
            "COM3",
            "com12",
            "/dev/ttyUSB0",
            " /dev/cu.usbserial-1",
            r"\\.\COM10",
        ] {
            assert!(is_serial(serial), "{serial}");
        }
        for host in [
            "comet:4001",
            "com",
            "192.168.1.5:23",
            "rotor.local",
            "",
            "ü",
        ] {
            assert!(!is_serial(host), "{host}");
        }
    }

    #[test]
    fn addresses() {
        let read = |text, usual| host_and_port(text, usual).ok();
        assert_eq!(read("shack", Some(4533)), Some(("shack".into(), 4533)));
        assert_eq!(read(" 10.0.0.2:23 ", None), Some(("10.0.0.2".into(), 23)));
        assert_eq!(read("[::1]:23", None), Some(("::1".into(), 23)));
        assert_eq!(read("::1", Some(23)), Some(("::1".into(), 23)));
        for wrong in ["", ":4532", "a:b", "a b", "a:0", "a:99999", "shack"] {
            assert_eq!(read(wrong, None), None, "{wrong}");
        }
    }
}
