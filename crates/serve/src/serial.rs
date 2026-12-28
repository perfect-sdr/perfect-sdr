// SPDX-License-Identifier: MPL-2.0

//! The serial ports of this computer, and made-up ones that programs can open as if there were a cable.

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod real {
    use std::io::{ErrorKind, Read, Write};
    use std::path::Path;
    use std::time::Duration;

    use perfect_sdr_rig::Said;
    use serialport::{ClearBuffer, DataBits, FlowControl, Parity, SerialPort, StopBits};

    use crate::server::Port;

    /// O_NOCTTY: opening it must not make it the terminal of this program.
    #[cfg(target_os = "linux")]
    const NOT_OUR_TERMINAL: i32 = 0x100;
    #[cfg(target_os = "macos")]
    const NOT_OUR_TERMINAL: i32 = 0x20000;

    pub struct Serial {
        port: Box<dyn SerialPort>,
        has_speed: bool,
        /// The other end of a made-up one. While we hold it open, programs can come and go.
        #[cfg(unix)]
        _other: Option<std::fs::File>,
        /// The name that leads to a made-up one and goes away with it.
        link: Option<std::path::PathBuf>,
    }

    impl Drop for Serial {
        fn drop(&mut self) {
            if let Some(link) = &self.link {
                let _ = std::fs::remove_file(link);
            }
        }
    }

    impl Serial {
        pub fn open(setup: &Port) -> Said<Self> {
            let name = &setup.name;
            // A Mac refuses a speed for a made-up port, where it means nothing. 0 leaves it out.
            let has_speed = !(cfg!(target_os = "macos") && is_made_up(name));
            let port = serialport::new(name, if has_speed { setup.baud } else { 0 })
                .data_bits(data(setup.data).ok_or("5 to 8 data bits are possible")?)
                .parity(parity(setup.parity).ok_or("The parity must be N, E or O")?)
                .stop_bits(match setup.stop {
                    2 => StopBits::Two,
                    _ => StopBits::One,
                })
                .dtr_on_open(setup.dtr)
                .timeout(Duration::from_millis(500))
                .open()
                .map_err(|e| format!("{name}: {e}"))?;
            let mut port = Self {
                port,
                has_speed,
                #[cfg(unix)]
                _other: None,
                link: None,
            };
            port.dtr(setup.dtr);
            port.rts(setup.rts);
            Ok(port)
        }

        /// Makes one up. Its name changes each time, so `link` leads to it. Returns the name for programs.
        #[cfg(unix)]
        pub fn make_up(link: Option<&Path>) -> Said<(Self, String)> {
            let (near, mut far) = serialport::TTYPort::pair().map_err(|e| e.to_string())?;
            // Otherwise nobody else could open it.
            far.set_exclusive(false).map_err(|e| e.to_string())?;
            let name = far.name().ok_or("The made-up port has no name")?;
            // The library keeps a lock on its own end, which some programs take as a port in use. This one has none.
            let far = {
                use std::os::unix::fs::OpenOptionsExt;
                let mut how = std::fs::File::options();
                how.read(true).write(true).custom_flags(NOT_OUR_TERMINAL);
                how.open(&name).map_err(|e| format!("{name}: {e}"))?
            };
            let mut shown = name.clone();
            let mut made = None;
            if let Some(link) = link {
                // Only what was made here before is ever replaced.
                if link.is_symlink() {
                    let _ = std::fs::remove_file(link);
                }
                if std::os::unix::fs::symlink(&name, link).is_ok() {
                    shown = link.display().to_string();
                    made = Some(link.to_path_buf());
                }
            }
            let port = Self {
                port: Box::new(near),
                has_speed: false,
                _other: Some(far),
                link: made,
            };
            Ok((port, shown))
        }

        #[cfg(not(unix))]
        pub fn make_up(_: Option<&Path>) -> Said<(Self, String)> {
            Err(
                "Windows has no made-up serial ports. Install com0com and choose one of its ports"
                    .into(),
            )
        }

        pub fn write(&mut self, bytes: &[u8]) -> Said<()> {
            match self.port.write_all(bytes) {
                // Nobody reads at the other end, which is their business.
                Err(e) if e.kind() == ErrorKind::TimedOut => Ok(()),
                done => done.map_err(|e| e.to_string()),
            }
        }

        /// What has arrived until the time is over, which can be nothing.
        pub fn read(&mut self, wait: Duration) -> Said<Vec<u8>> {
            let mut buffer = [0; 1024];
            self.port.set_timeout(wait).map_err(|e| e.to_string())?;
            match self.port.read(&mut buffer) {
                Ok(count) => Ok(buffer[..count].to_vec()),
                Err(e)
                    if matches!(
                        e.kind(),
                        ErrorKind::TimedOut | ErrorKind::WouldBlock | ErrorKind::Interrupted
                    ) =>
                {
                    Ok(Vec::new())
                }
                Err(e) => Err(e.to_string()),
            }
        }

        // Made-up ports and some adapters lack one thing or the other, which is no reason to give up.

        pub fn dtr(&mut self, on: bool) {
            let _ = self.port.write_data_terminal_ready(on);
        }

        pub fn rts(&mut self, on: bool) {
            let _ = self.port.write_request_to_send(on);
        }

        pub fn send_break(&mut self, on: bool) {
            let _ = match on {
                true => self.port.set_break(),
                false => self.port.clear_break(),
            };
        }

        pub fn baud(&mut self, baud: u32) -> bool {
            self.port.set_baud_rate(baud).is_ok() || !self.has_speed
        }

        pub fn data(&mut self, bits: u8) -> bool {
            data(bits).is_some_and(|b| self.port.set_data_bits(b).is_ok())
        }

        pub fn parity(&mut self, kind: char) -> bool {
            parity(kind).is_some_and(|p| self.port.set_parity(p).is_ok())
        }

        pub fn stop(&mut self, bits: u8) -> bool {
            let bits = match bits {
                1 => StopBits::One,
                2 => StopBits::Two,
                _ => return false,
            };
            self.port.set_stop_bits(bits).is_ok()
        }

        /// 1 none, 2 with characters, 3 with wires.
        pub fn flow(&mut self, kind: u8) -> bool {
            let kind = match kind {
                1 => FlowControl::None,
                2 => FlowControl::Software,
                3 => FlowControl::Hardware,
                _ => return false,
            };
            self.port.set_flow_control(kind).is_ok()
        }

        pub fn clear(&mut self, kind: u8) {
            let kind = match kind {
                1 => ClearBuffer::Input,
                2 => ClearBuffer::Output,
                _ => ClearBuffer::All,
            };
            let _ = self.port.clear(kind);
        }

        /// CTS, DSR, ring and carrier, as far as the port tells them.
        pub fn wires(&mut self) -> [bool; 4] {
            [
                self.port.read_clear_to_send().unwrap_or(false),
                self.port.read_data_set_ready().unwrap_or(false),
                self.port.read_ring_indicator().unwrap_or(false),
                self.port.read_carrier_detect().unwrap_or(false),
            ]
        }
    }

    /// Whether another program has made it, on a Mac.
    fn is_made_up(name: &str) -> bool {
        let path = std::fs::canonicalize(name).unwrap_or_default();
        path.to_string_lossy().starts_with("/dev/ttys")
    }

    fn data(bits: u8) -> Option<DataBits> {
        Some(match bits {
            5 => DataBits::Five,
            6 => DataBits::Six,
            7 => DataBits::Seven,
            8 => DataBits::Eight,
            _ => return None,
        })
    }

    fn parity(kind: char) -> Option<Parity> {
        Some(match kind {
            'N' => Parity::None,
            'O' => Parity::Odd,
            'E' => Parity::Even,
            _ => return None,
        })
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
mod real {
    use std::path::Path;
    use std::time::Duration;

    use perfect_sdr_rig::Said;

    use crate::server::Port;

    /// Phones and tablets have no serial ports for apps.
    pub enum Serial {}

    const NONE: &str = "This device has no serial ports";

    impl Serial {
        pub fn open(_: &Port) -> Said<Self> {
            Err(NONE.into())
        }

        pub fn make_up(_: Option<&Path>) -> Said<(Self, String)> {
            Err(NONE.into())
        }

        pub fn write(&mut self, _: &[u8]) -> Said<()> {
            match *self {}
        }

        pub fn read(&mut self, _: Duration) -> Said<Vec<u8>> {
            match *self {}
        }

        pub fn dtr(&mut self, _: bool) {
            match *self {}
        }

        pub fn rts(&mut self, _: bool) {
            match *self {}
        }

        pub fn send_break(&mut self, _: bool) {
            match *self {}
        }

        pub fn baud(&mut self, _: u32) -> bool {
            match *self {}
        }

        pub fn data(&mut self, _: u8) -> bool {
            match *self {}
        }

        pub fn parity(&mut self, _: char) -> bool {
            match *self {}
        }

        pub fn stop(&mut self, _: u8) -> bool {
            match *self {}
        }

        pub fn flow(&mut self, _: u8) -> bool {
            match *self {}
        }

        pub fn clear(&mut self, _: u8) {
            match *self {}
        }

        pub fn wires(&mut self) -> [bool; 4] {
            match *self {}
        }
    }
}

pub use real::Serial;
