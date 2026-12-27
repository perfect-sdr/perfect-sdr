// SPDX-License-Identifier: MPL-2.0

//! What the drivers of all receivers on USB share. RTL-SDR sticks have their own way, see `rtl_usb`.
//!
//! A driver only sees the two traits here, so its test can put a made-up receiver in the place of the cable.

use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

use nusb::transfer::{Bulk, ControlIn, ControlOut, ControlType, In, Out, Recipient, TransferError};
use nusb::{DeviceInfo, Endpoint, ErrorKind, Interface, MaybeFuture};

use crate::devices::Stick;

const CONTROL_TIMEOUT: Duration = Duration::from_millis(1000);
/// How long a receiver may send nothing.
const SILENCE: Duration = Duration::from_secs(2);
/// How often a waiting read looks whether it should end.
const PATIENCE: Duration = Duration::from_millis(100);

/// Requests that the maker of a receiver has defined.
pub(crate) trait Wires: Send + Sync {
    fn read(&self, request: u8, value: u16, index: u16, length: u16) -> io::Result<Vec<u8>>;
    fn write(&self, request: u8, value: u16, index: u16, data: &[u8]) -> io::Result<()>;
}

/// Where the samples come out.
pub(crate) trait Pipe: Send {
    /// Waits for a block and replaces the contents of `bytes` with it. It is empty while the receiver has to be silent.
    fn next(&mut self, bytes: &mut Vec<u8>) -> io::Result<()>;
}

/// Where samples to send go in.
pub(crate) trait Outlet: Send {
    /// Waits while enough is on its way.
    fn write(&mut self, bytes: Vec<u8>) -> io::Result<()>;
}

/// A receiver in the list of what is plugged in.
pub(crate) struct Found {
    info: DeviceInfo,
    pub serial: String,
}

impl Found {
    /// What the receiver calls itself, or this name if it does not say.
    pub fn name(&self, usual: &str) -> String {
        match self.info.product_string().map(str::trim) {
            Some(product) if !product.is_empty() => product.into(),
            _ => usual.into(),
        }
    }
}

/// All receivers with one of these numbers of maker and product. `serial` picks what matters of the serial number.
pub(crate) fn found(numbers: &[(u16, u16)], serial: fn(&str) -> &str) -> io::Result<Vec<Found>> {
    Ok(nusb::list_devices()
        .wait()
        .map_err(explain)?
        .filter(|d| numbers.contains(&(d.vendor_id(), d.product_id())))
        .map(|info| Found {
            serial: serial(info.serial_number().unwrap_or_default().trim()).to_string(),
            info,
        })
        .collect())
}

/// The same for the app, with addresses such as `usb:hackrf/SERIAL`.
pub(crate) fn sticks(kind: &str, usual: &str, found: io::Result<Vec<Found>>) -> Vec<Stick> {
    let stick = |f: Found| Stick {
        name: f.name(usual),
        address: match f.serial.is_empty() {
            true => format!("usb:{kind}"),
            false => format!("usb:{kind}/{}", f.serial),
        },
    };
    found.unwrap_or_default().into_iter().map(stick).collect()
}

/// Opens the first receiver, or the one with this serial number. `setting` chooses one of several ways in which some
/// receivers use the cable.
pub(crate) fn open(
    found: Vec<Found>,
    serial: Option<&str>,
    setting: Option<u8>,
) -> io::Result<(Found, Interface)> {
    let found = found
        .into_iter()
        .find(|f| serial.is_none_or(|s| s.eq_ignore_ascii_case(&f.serial)))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "the radio is not plugged in"))?;
    let device = found.info.open().wait().map_err(explain)?;
    // An own connection that has just been closed may need a moment to let go.
    let mut attempts = 5;
    let interface = loop {
        match device.detach_and_claim_interface(0).wait() {
            Err(e) if e.kind() == ErrorKind::Busy && attempts > 0 => attempts -= 1,
            result => break result.map_err(explain)?,
        }
        std::thread::sleep(PATIENCE);
    };
    if let Some(setting) = setting {
        interface.set_alt_setting(setting).wait().map_err(explain)?;
    }
    Ok((found, interface))
}

pub(crate) fn explain(error: nusb::Error) -> io::Error {
    let text = match error.kind() {
        ErrorKind::Busy => "another program uses the radio",
        ErrorKind::PermissionDenied => "no permission to use the radio",
        ErrorKind::Disconnected | ErrorKind::NotFound => "the radio was unplugged",
        _ => return io::Error::other(error),
    };
    io::Error::other(text)
}

fn explain_transfer(error: TransferError) -> io::Error {
    match error {
        TransferError::Disconnected => io::Error::other("the radio was unplugged"),
        e => io::Error::other(format!("USB: {e}")),
    }
}

impl Wires for Interface {
    fn read(&self, request: u8, value: u16, index: u16, length: u16) -> io::Result<Vec<u8>> {
        let request = ControlIn {
            control_type: ControlType::Vendor,
            recipient: Recipient::Device,
            request,
            value,
            index,
            length,
        };
        self.control_in(request, CONTROL_TIMEOUT)
            .wait()
            .map_err(explain_transfer)
    }

    fn write(&self, request: u8, value: u16, index: u16, data: &[u8]) -> io::Result<()> {
        let request = ControlOut {
            control_type: ControlType::Vendor,
            recipient: Recipient::Device,
            request,
            value,
            index,
            data,
        };
        self.control_out(request, CONTROL_TIMEOUT)
            .wait()
            .map_err(explain_transfer)
    }
}

/// The endpoint with the samples. Several blocks wait at any time, in case this computer is busy.
pub(crate) struct BulkPipe {
    endpoint: Endpoint<Bulk, In>,
    closed: Arc<AtomicBool>,
    silent: Arc<AtomicBool>,
}

impl BulkPipe {
    pub fn new(
        interface: &Interface,
        blocks: usize,
        block_bytes: usize,
        closed: Arc<AtomicBool>,
    ) -> io::Result<Self> {
        let mut endpoint = interface.endpoint::<Bulk, In>(0x81).map_err(explain)?;
        endpoint.clear_halt().wait().map_err(explain)?;
        for _ in 0..blocks {
            endpoint.submit(endpoint.allocate(block_bytes));
        }
        Ok(Self {
            endpoint,
            closed,
            silent: Arc::default(),
        })
    }

    /// Nothing is expected while this is set, for example because the radio sends.
    pub fn silent_during(self, silent: Arc<AtomicBool>) -> Self {
        Self { silent, ..self }
    }
}

/// The endpoint for samples to send.
pub(crate) struct BulkOutlet {
    endpoint: Endpoint<Bulk, Out>,
    blocks: usize,
}

impl BulkOutlet {
    pub fn new(interface: &Interface, address: u8, blocks: usize) -> io::Result<Self> {
        let mut endpoint = interface.endpoint::<Bulk, Out>(address).map_err(explain)?;
        endpoint.clear_halt().wait().map_err(explain)?;
        Ok(Self { endpoint, blocks })
    }
}

impl Outlet for BulkOutlet {
    fn write(&mut self, bytes: Vec<u8>) -> io::Result<()> {
        while self.endpoint.pending() >= self.blocks {
            let done = self.endpoint.wait_next_complete(SILENCE).ok_or_else(|| {
                io::Error::new(io::ErrorKind::TimedOut, "the radio stopped taking samples")
            })?;
            done.status.map_err(explain_transfer)?;
        }
        self.endpoint.submit(bytes.into());
        Ok(())
    }
}

impl Pipe for BulkPipe {
    fn next(&mut self, bytes: &mut Vec<u8>) -> io::Result<()> {
        let mut waited = Duration::ZERO;
        let done = loop {
            if self.closed.load(Relaxed) {
                return Err(io::Error::other("closed"));
            }
            if let Some(done) = self.endpoint.wait_next_complete(PATIENCE) {
                break done;
            }
            if self.silent.load(Relaxed) {
                bytes.clear();
                return Ok(());
            }
            waited += PATIENCE;
            if waited >= SILENCE {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "the radio stopped sending samples",
                ));
            }
        };
        done.status.map_err(explain_transfer)?;
        bytes.clear();
        bytes.extend_from_slice(&done.buffer[..done.actual_len]);
        self.endpoint.submit(done.buffer);
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::VecDeque;
    use std::sync::Mutex;

    use super::*;

    /// What was written: request, value, index and data.
    pub type Written = (u8, u16, u16, Vec<u8>);

    /// A made-up receiver that writes down what it is told and answers reads as the test wants.
    pub struct FakeWires {
        pub written: Mutex<Vec<Written>>,
        pub answer: Box<dyn Fn(u8, u16, u16, u16) -> Vec<u8> + Send + Sync>,
    }

    impl FakeWires {
        pub fn new(
            answer: impl Fn(u8, u16, u16, u16) -> Vec<u8> + Send + Sync + 'static,
        ) -> Arc<Self> {
            Arc::new(Self {
                written: Mutex::default(),
                answer: Box::new(answer),
            })
        }

        /// Everything since the last call.
        pub fn take(&self) -> Vec<Written> {
            std::mem::take(&mut self.written.lock().unwrap())
        }
    }

    impl Wires for Arc<FakeWires> {
        /// Settings that are made with a read are written down too, without data.
        fn read(&self, request: u8, value: u16, index: u16, length: u16) -> io::Result<Vec<u8>> {
            let entry = (request, value, index, Vec::new());
            self.written.lock().unwrap().push(entry);
            Ok((self.answer)(request, value, index, length))
        }

        fn write(&self, request: u8, value: u16, index: u16, data: &[u8]) -> io::Result<()> {
            let entry = (request, value, index, data.to_vec());
            self.written.lock().unwrap().push(entry);
            Ok(())
        }
    }

    pub type Sent = Arc<Mutex<Vec<Vec<u8>>>>;

    /// Keeps what is sent.
    #[derive(Clone)]
    pub struct FakeOutlet(pub Sent);

    impl Outlet for FakeOutlet {
        fn write(&mut self, bytes: Vec<u8>) -> io::Result<()> {
            self.0.lock().unwrap().push(bytes);
            Ok(())
        }
    }

    /// Hands out these blocks and then says that the receiver is gone.
    pub struct FakePipe(pub VecDeque<Vec<u8>>);

    impl Pipe for FakePipe {
        fn next(&mut self, bytes: &mut Vec<u8>) -> io::Result<()> {
            *bytes = self
                .0
                .pop_front()
                .ok_or_else(|| io::Error::other("the radio was unplugged"))?;
            Ok(())
        }
    }
}
