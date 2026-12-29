// SPDX-License-Identifier: MPL-2.0

//! The bytes to and from a radio: a serial port, which a programming cable looks like, or a small box in the network that
//! has one.

use std::collections::VecDeque;
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

use perfect_sdr_wait::Patient;

/// How long one attempt to read waits.
const WAIT: Duration = Duration::from_millis(30);
const LIMIT: Duration = Duration::from_secs(3);

trait Wire: Read + Write + Send {
    /// Another speed, for what has one.
    fn speed(&mut self, _: u32) -> std::io::Result<()> {
        Ok(())
    }
    /// A ninth bit that makes the number of ones in every byte even, for what has bits.
    fn even(&mut self) -> std::io::Result<()> {
        Ok(())
    }
    /// Two bits of rest after every byte, for what has bits.
    fn pause(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Wire for Patient {}

#[cfg(not(any(target_os = "ios", target_os = "android")))]
impl Wire for serial2::SerialPort {
    fn speed(&mut self, baud: u32) -> std::io::Result<()> {
        let mut settings = self.get_configuration()?;
        settings.set_baud_rate(baud)?;
        self.set_configuration(&settings)
    }

    fn even(&mut self) -> std::io::Result<()> {
        let mut settings = self.get_configuration()?;
        settings.set_parity(serial2::Parity::Even);
        self.set_configuration(&settings)
    }

    fn pause(&mut self) -> std::io::Result<()> {
        let mut settings = self.get_configuration()?;
        settings.set_stop_bits(serial2::StopBits::Two);
        self.set_configuration(&settings)
    }
}

pub struct Port {
    wire: Box<dyn Wire>,
    heard: VecDeque<u8>,
}

/// Whether an address means a serial port of this computer and not one in the network.
pub fn is_serial(address: &str) -> bool {
    let address = address.trim();
    let number = address.to_ascii_lowercase();
    let number = number.strip_prefix("com").unwrap_or("");
    address.starts_with('/')
        || address.starts_with(r"\\")
        || (!number.is_empty() && number.chars().all(|c| c.is_ascii_digit()))
}

/// The serial ports of this computer that can be a cable, those of USB adapters first.
pub fn serial_ports() -> Vec<String> {
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    {
        let found = serial2::SerialPort::available_ports().unwrap_or_default();
        let names = found.into_iter().map(|p| p.to_string_lossy().into_owned());
        // On a Mac every port has a second name, which waits for a modem to call.
        let mut names: Vec<_> = names.filter(|p| !p.starts_with("/dev/tty.")).collect();
        names.sort_by_key(|p| (!is_usb(p), p.len(), p.clone()));
        names
    }
    #[cfg(any(target_os = "ios", target_os = "android"))]
    Vec::new()
}

/// Those of cables that are plugged in, as far as their names tell.
pub fn usb_ports() -> Vec<String> {
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    {
        // Windows gives all ports the same kind of name.
        let ports = serial_ports().into_iter();
        ports.filter(|p| cfg!(windows) || is_usb(p)).collect()
    }
    #[cfg(any(target_os = "ios", target_os = "android"))]
    Vec::new()
}

#[cfg(not(any(target_os = "ios", target_os = "android")))]
fn is_usb(port: &str) -> bool {
    let port = port.to_lowercase();
    ["usb", "acm", "wch"].iter().any(|n| port.contains(n))
}

#[cfg(not(any(target_os = "ios", target_os = "android")))]
fn open_serial(name: &str, baud: u32) -> Result<Box<dyn Wire>, String> {
    let open = || {
        let mut port = serial2::SerialPort::open(name, baud)?;
        port.set_read_timeout(WAIT)?;
        port.set_write_timeout(LIMIT)?;
        // Some cables take their power from these.
        let _ = port.set_dtr(true).and_then(|()| port.set_rts(true));
        Ok(port)
    };
    open().map(|p| Box::new(p) as _).map_err(|e: std::io::Error| match e.kind() {
        ErrorKind::PermissionDenied if cfg!(target_os = "linux") => format!(
            "{name} may not be used by you, or another program has it. On Linux you have to be in the group dialout or uucp"
        ),
        ErrorKind::PermissionDenied => format!("Another program uses {name}"),
        ErrorKind::NotFound => format!("{name} is not there. Is the cable plugged in?"),
        _ => format!("{name}: {e}"),
    })
}

#[cfg(any(target_os = "ios", target_os = "android"))]
fn open_serial(_: &str, _: u32) -> Result<Box<dyn Wire>, String> {
    Err("Apps cannot use a cable here. Connect the radio to a computer, or to a box that puts a serial port into the network".into())
}

fn connect(address: &str) -> Result<Box<dyn Wire>, String> {
    if !address.contains(':') {
        return Err(format!(
            "The port is missing in \"{address}\", such as {address}:4001"
        ));
    }
    let places = address
        .to_socket_addrs()
        .map_err(|_| format!("\"{address}\" is unknown"))?;
    let mut last = format!("\"{address}\" is unknown");
    for place in places {
        match TcpStream::connect_timeout(&place, LIMIT) {
            Ok(stream) => {
                let set = stream.set_nodelay(true);
                set.and_then(|()| stream.set_write_timeout(Some(LIMIT)))
                    .map_err(|e| e.to_string())?;
                return Ok(Box::new(Patient { stream, wait: WAIT }));
            }
            Err(e) if e.kind() == ErrorKind::ConnectionRefused => {
                last = format!("Nothing answers on {address}");
            }
            Err(e) => last = format!("{address}: {e}"),
        }
    }
    Err(last)
}

impl Port {
    pub fn open(address: &str, baud: u32) -> Result<Self, String> {
        let address = address.trim();
        if address.is_empty() {
            return Err("Choose the port of the cable first".into());
        }
        let wire = match is_serial(address) {
            true => open_serial(address, baud)?,
            false => connect(address)?,
        };
        Ok(Self {
            wire,
            heard: VecDeque::new(),
        })
    }

    /// Some radios answer at one of two speeds.
    pub fn speed(&mut self, baud: u32) -> Result<(), String> {
        let set = self.wire.speed(baud);
        set.map_err(|e| format!("The cable cannot talk at {baud} baud: {e}"))
    }

    /// Some old radios count the ones in every byte.
    pub fn even(&mut self) -> Result<(), String> {
        let set = self.wire.even();
        set.map_err(|e| format!("The cable cannot check its bytes as this radio does: {e}"))
    }

    /// Some radios want a longer pause after every byte.
    pub fn pause(&mut self) -> Result<(), String> {
        let set = self.wire.pause();
        set.map_err(|e| format!("The cable cannot pause as this radio wants it: {e}"))
    }

    pub fn rest(&self, time: Duration) {
        std::thread::sleep(time);
    }

    pub fn send(&mut self, bytes: &[u8]) -> Result<(), String> {
        let sent = self.wire.write_all(bytes).and_then(|()| self.wire.flush());
        sent.map_err(|e| format!("The connection to the cable is gone: {e}"))
    }

    /// Takes what has arrived. Returns whether there was something.
    fn listen(&mut self) -> Result<bool, String> {
        let mut part = [0; 256];
        match self.wire.read(&mut part) {
            Ok(0) => Err("The connection to the cable is gone".into()),
            Ok(count) => {
                self.heard.extend(&part[..count]);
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
            Err(e) => Err(format!("The connection to the cable is gone: {e}")),
        }
    }

    /// Forgets everything that is still on its way from before.
    pub fn clear(&mut self) -> Result<(), String> {
        // Something that never stops talking must not hold this forever.
        let end = Instant::now() + LIMIT;
        while self.listen()? && Instant::now() < end {}
        self.heard.clear();
        Ok(())
    }

    /// `None` if they do not come in time.
    pub fn bytes(&mut self, count: usize, patience: Duration) -> Result<Option<Vec<u8>>, String> {
        let end = Instant::now() + patience;
        while self.heard.len() < count {
            if !self.listen()? && Instant::now() > end {
                return Ok(None);
            }
        }
        Ok(Some(self.heard.drain(..count).collect()))
    }

    pub fn byte(&mut self, patience: Duration) -> Result<Option<u8>, String> {
        Ok(self.bytes(1, patience)?.map(|b| b[0]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        for port in ["COM3", "com12", "/dev/ttyUSB0", r"\\.\COM10"] {
            assert!(is_serial(port), "{port}");
        }
        for host in ["comet:4001", "com", "192.168.1.5:23", "", "ü"] {
            assert!(!is_serial(host), "{host}");
        }
        for (address, reason) in [
            ("", "Choose"),
            ("shack", "port is missing"),
            ("/dev/no-such-port", "not there"),
        ] {
            let error = Port::open(address, 9600).err().unwrap();
            assert!(error.contains(reason) || cfg!(windows), "{error}");
        }
    }
}
