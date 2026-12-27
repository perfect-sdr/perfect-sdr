// SPDX-License-Identifier: MPL-2.0

//! The bytes to and from a controller, on a serial port or through a device in the network that has one.

use std::io::{ErrorKind, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

use perfect_sdr_wait::Patient;

use crate::log::Log;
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

pub struct Line {
    wire: Box<dyn Wire>,
    log: Log,
}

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
fn open_serial(name: &str, baud: u32, serial: &Serial) -> Result<Box<dyn Wire>> {
    use serial2::{CharSize, SerialPort, Settings, StopBits};
    let settings = |mut settings: Settings| {
        settings.set_raw();
        settings.set_baud_rate(baud)?;
        settings.set_char_size(match serial.data_bits {
            7 => CharSize::Bits7,
            _ => CharSize::Bits8,
        });
        settings.set_parity(match serial.parity {
            Parity::None => serial2::Parity::None,
            Parity::Even => serial2::Parity::Even,
            Parity::Odd => serial2::Parity::Odd,
        });
        settings.set_stop_bits(match serial.stop_bits {
            2 => StopBits::Two,
            _ => StopBits::One,
        });
        Ok(settings)
    };
    let mut port = SerialPort::open(name, settings).map_err(|e| match e.kind() {
        ErrorKind::PermissionDenied => lost(format!("{name} may not be used by you or is in use")),
        ErrorKind::NotFound => lost(format!("{name} is not there")),
        _ => lost(format!("{name}: {e}")),
    })?;
    // Not every port has these two wires, and most controllers do without them.
    let _ = port.set_dtr(serial.dtr);
    let _ = port.set_rts(serial.rts);
    port.set_read_timeout(WAIT).map_err(lost)?;
    port.set_write_timeout(Duration::from_secs(3))
        .map_err(lost)?;
    Ok(Box::new(port))
}

#[cfg(any(target_os = "ios", target_os = "android"))]
fn open_serial(_: &str, _: u32, _: &Serial) -> Result<Box<dyn Wire>> {
    Err(Error::Refused(
        "This device has no serial ports. Use the address of a rotator in the network".into(),
    ))
}

impl Line {
    /// Opens a serial port, or the network if the address looks like that.
    pub fn open(
        address: &str,
        baud: u32,
        serial: &Serial,
        usual: Option<u16>,
        log: Log,
    ) -> Result<Self> {
        let address = address.trim();
        let wire = match is_serial(address) {
            true => open_serial(address, baud, serial)?,
            false => {
                let stream = connect(address, usual)?;
                Box::new(Patient { stream, wait: WAIT })
            }
        };
        Ok(Self { wire, log })
    }

    pub fn send(&mut self, bytes: &[u8]) -> Result<()> {
        self.log.sent(bytes);
        self.wire
            .write_all(bytes)
            .and_then(|()| self.wire.flush())
            .map_err(lost)
    }

    /// Adds what has arrived. Returns whether there was something.
    fn receive(&mut self, into: &mut Vec<u8>) -> Result<bool> {
        let mut part = [0; 256];
        match self.wire.read(&mut part) {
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
    fn clear(&mut self) -> Result<()> {
        let mut old = Vec::new();
        // Something that never stops talking must not hold this forever.
        let end = Instant::now() + Duration::from_millis(300);
        let mut more = Ok(true);
        while more == Ok(true) && old.len() < 4096 && Instant::now() < end {
            more = self.receive(&mut old);
        }
        self.log.received(&old);
        more.map(|_| ())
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
        let mut result = Ok(None);
        while matches!(result, Ok(None)) && Instant::now() < end && answer.len() < 4096 {
            result = match self.receive(&mut answer) {
                Ok(true) => Ok(read(&answer)),
                Ok(false) => Ok(None),
                Err(e) => Err(e),
            };
        }
        self.log.received(&answer);
        result
    }

    /// Sends a command that may be refused. Not all controllers say that it worked, so silence is good enough.
    pub fn tell(&mut self, command: &[u8], refused: impl Fn(&[u8]) -> bool) -> Result<()> {
        let wait = Duration::from_millis(150);
        match self.ask(command, wait, |a| refused(a).then_some(()))? {
            Some(()) => Err(Error::Rejected),
            None => Ok(()),
        }
    }

    /// Sends what a person has typed, and waits for the answer only to have it in the record.
    pub fn raw(&mut self, bytes: &[u8]) -> Result<()> {
        self.clear()?;
        self.send(bytes)?;
        let end = Instant::now() + Duration::from_millis(1000);
        let mut answer = Vec::new();
        let mut last = Ok(false);
        while Instant::now() < end && answer.len() < 4096 {
            last = self.receive(&mut answer);
            // Nothing more comes after a pause.
            if last.is_err() || (last == Ok(false) && !answer.is_empty()) {
                break;
            }
        }
        self.log.received(&answer);
        last.map(|_| ())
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
