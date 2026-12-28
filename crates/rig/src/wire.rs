// SPDX-License-Identifier: MPL-2.0

//! The ways bytes get to a radio and back: a serial port, which USB cables and Bluetooth look like too, and TCP, for
//! servers that offer a serial port on the network and for radios with a network port of their own.

use std::io::{ErrorKind, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

use perfect_sdr_wait::arrives;

use crate::{Error, Result, Stop, lost};

/// A wire of a serial port that programs can switch. Many cables key the radio with one of them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Line {
    Rts,
    Dtr,
    /// Both together.
    Both,
}

pub trait Wire {
    fn write(&mut self, bytes: &[u8]) -> Result<()>;
    /// Adds what arrives to the end. Waits for the first byte, but not longer than this.
    fn read(&mut self, into: &mut Vec<u8>, wait: Duration) -> Result<()>;
    /// Called often.
    fn keep(&mut self) -> Result<()> {
        Ok(())
    }
    fn line(&mut self, _: Line, _: bool) -> Result<()> {
        Err(Error::Rejected)
    }
}

pub struct Tcp(TcpStream);

impl Tcp {
    pub fn connect(host: &str, port: u16) -> Result<Self> {
        let mut last = lost(format!("{host} is unknown"));
        let places = (host, port).to_socket_addrs().map_err(|_| last.clone())?;
        for place in places {
            match TcpStream::connect_timeout(&place, Duration::from_secs(3)) {
                Ok(stream) => {
                    stream.set_nodelay(true).map_err(lost)?;
                    let limit = Some(Duration::from_secs(3));
                    stream.set_write_timeout(limit).map_err(lost)?;
                    return Ok(Self(stream));
                }
                Err(e) if e.kind() == ErrorKind::ConnectionRefused => {
                    last = lost(format!("nothing answers on {host}, port {port}"));
                }
                Err(e) => last = lost(e),
            }
        }
        Err(last)
    }

    /// Tells a Kenwood with a network port who we are. The first kind of user is the administrator.
    pub fn login(host: &str, port: u16, user: &str, password: &str, stop: &Stop) -> Result<Self> {
        if [user, password]
            .iter()
            .any(|t| t.len() > 32 || t.contains(';'))
        {
            return Err(refused());
        }
        for kind in [0, 1] {
            let mut wire = Self::connect(host, port)?;
            let mut ask = |command: String, start: &str| -> Result<String> {
                wire.write(command.as_bytes())?;
                let (mut heard, end) = (Vec::new(), Instant::now() + Duration::from_secs(4));
                while Instant::now() < end {
                    stop.check()?;
                    wire.read(&mut heard, Duration::from_millis(50))?;
                    let text = String::from_utf8_lossy(&heard);
                    if let Some((_, rest)) = text.split_once(start)
                        && let Some((answer, _)) = rest.split_once(';')
                    {
                        return Ok(answer.into());
                    }
                }
                Err(lost("this is no Kenwood with a network port"))
            };
            if ask("##CN;".into(), "##CN")? != "1" {
                return Err(lost("another program is connected to the radio"));
            }
            let (a, b) = (user.len(), password.len());
            let command = format!("##ID{kind}{a:02}{b:02}{user}{password};");
            if ask(command, "##ID")? == "1" {
                return Ok(wire);
            }
        }
        Err(refused())
    }
}

fn refused() -> Error {
    Error::Refused("The radio does not accept this user name and password".into())
}

impl Wire for Tcp {
    fn write(&mut self, bytes: &[u8]) -> Result<()> {
        self.0.write_all(bytes).map_err(lost)
    }

    fn read(&mut self, into: &mut Vec<u8>, wait: Duration) -> Result<()> {
        let mut buffer = [0; 4096];
        match arrives(&self.0, wait).and_then(|()| self.0.read(&mut buffer)) {
            Ok(0) => Err(lost("the connection was closed")),
            Ok(count) => {
                into.extend(&buffer[..count]);
                Ok(())
            }
            Err(e) if is_silence(e.kind()) => Ok(()),
            Err(e) => Err(lost(e)),
        }
    }
}

fn is_silence(kind: ErrorKind) -> bool {
    matches!(
        kind,
        ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
    )
}

/// How a serial port has to be set.
#[derive(Clone, Copy, Debug)]
pub struct Setting {
    pub baud: u32,
    pub two_stop_bits: bool,
    pub flow: bool,
    /// Whether RTS and DTR are on from the beginning.
    pub ready: bool,
    pub dtr: bool,
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod serial {
    use serialport::{FlowControl, SerialPort, SerialPortType, StopBits};

    use super::*;

    pub struct Serial(Box<dyn SerialPort>);

    impl Serial {
        pub fn open(name: &str, setting: Setting) -> Result<Self> {
            let stop = match setting.two_stop_bits {
                true => StopBits::Two,
                false => StopBits::One,
            };
            let flow = match setting.flow {
                true => FlowControl::Hardware,
                false => FlowControl::None,
            };
            // Many radios can be told to transmit while one of the two wires is on. Neither may ever be on by accident,
            // only when the radio needs it or somebody wants it.
            let mut port = serialport::new(name, setting.baud)
                .stop_bits(stop)
                .flow_control(flow)
                .dtr_on_open(false)
                .timeout(Duration::from_millis(500))
                .open()
                .map_err(|e| lost(format!("{name}: {e}")))?;
            if !setting.flow {
                // Some adapters, and the made-up ports of the tests, have no such wires.
                let _ = port.write_request_to_send(setting.ready);
            }
            let _ = port.write_data_terminal_ready(setting.dtr);
            Ok(Self(port))
        }

        #[cfg(all(test, unix))]
        pub fn over(port: Box<dyn SerialPort>) -> Self {
            Self(port)
        }
    }

    impl Wire for Serial {
        fn write(&mut self, bytes: &[u8]) -> Result<()> {
            self.0.write_all(bytes).map_err(lost)
        }

        fn read(&mut self, into: &mut Vec<u8>, wait: Duration) -> Result<()> {
            let wait = wait.max(Duration::from_millis(1));
            self.0.set_timeout(wait).map_err(lost)?;
            let mut buffer = [0; 1024];
            match self.0.read(&mut buffer) {
                Ok(count) => {
                    into.extend(&buffer[..count]);
                    Ok(())
                }
                Err(e) if is_silence(e.kind()) => Ok(()),
                Err(e) => Err(lost(e)),
            }
        }

        fn line(&mut self, line: Line, on: bool) -> Result<()> {
            match line {
                Line::Rts => self.0.write_request_to_send(on),
                Line::Dtr => self.0.write_data_terminal_ready(on),
                // Both have to be tried, or one could stay on.
                Line::Both => {
                    let first = self.0.write_request_to_send(on);
                    self.0.write_data_terminal_ready(on).and(first)
                }
            }
            .map_err(lost)
        }
    }

    pub fn ports() -> Vec<(String, String)> {
        let all = serialport::available_ports().unwrap_or_default();
        let mut ports: Vec<_> = all
            .into_iter()
            // Every serial port of a Mac is there twice. This one waits for a telephone call.
            .filter(|p| !p.port_name.starts_with("/dev/tty."))
            .map(|p| {
                let what = match p.port_type {
                    SerialPortType::UsbPort(usb) => {
                        usb.product.or(usb.manufacturer).unwrap_or("USB".into())
                    }
                    SerialPortType::BluetoothPort => "Bluetooth".into(),
                    _ => String::new(),
                };
                (p.port_name, what)
            })
            .collect();
        // The ones somebody has plugged in come first.
        ports.sort_by_key(|p| (p.1.is_empty(), p.0.clone()));
        ports
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
mod serial {
    use super::*;

    /// Phones and tablets have no serial ports for apps.
    pub enum Serial {}

    impl Serial {
        pub fn open(_: &str, _: Setting) -> Result<Self> {
            Err(Error::Refused(
                "This device has no serial ports. Connect the radio over the network".into(),
            ))
        }
    }

    impl Wire for Serial {
        fn write(&mut self, _: &[u8]) -> Result<()> {
            match *self {}
        }

        fn read(&mut self, _: &mut Vec<u8>, _: Duration) -> Result<()> {
            match *self {}
        }
    }

    pub fn ports() -> Vec<(String, String)> {
        Vec::new()
    }
}

pub use serial::Serial;

/// The serial ports of this computer with what is plugged in there. Nothing on phones and tablets.
pub fn serial_ports() -> Vec<(String, String)> {
    serial::ports()
}

#[cfg(all(test, unix, any(target_os = "linux", target_os = "macos")))]
mod tests {
    use serialport::{SerialPort, TTYPort};

    use super::*;

    #[test]
    fn bytes_go_through_a_serial_port() {
        let (here, mut there) = TTYPort::pair().unwrap();
        there.set_timeout(Duration::from_secs(2)).unwrap();
        let mut wire = Serial::over(Box::new(here));
        wire.write(b"ID;").unwrap();
        let mut heard = [0; 3];
        there.read_exact(&mut heard).unwrap();
        assert_eq!(&heard, b"ID;");
        there.write_all(b"ID021;").unwrap();
        let (mut answer, end) = (Vec::new(), Instant::now() + Duration::from_secs(2));
        while answer.len() < 6 && Instant::now() < end {
            wire.read(&mut answer, Duration::from_millis(50)).unwrap();
        }
        assert_eq!(answer, b"ID021;");
        // Silence is no mistake.
        wire.read(&mut answer, Duration::from_millis(5)).unwrap();
        assert_eq!(answer.len(), 6);
    }

    #[test]
    fn a_port_that_is_not_there_says_so() {
        let setting = Setting {
            baud: 9600,
            two_stop_bits: false,
            flow: false,
            ready: false,
            dtr: false,
        };
        let Err(Error::Lost(reason)) = Serial::open("/dev/no-such-port", setting) else {
            panic!("it was opened");
        };
        assert!(reason.contains("no-such-port"), "{reason}");
    }
}
