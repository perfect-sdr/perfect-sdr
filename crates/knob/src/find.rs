// SPDX-License-Identifier: MPL-2.0

//! Finds the devices and listens to them, each in a thread of its own.

use std::collections::HashMap;
use std::io::ErrorKind;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::Duration;

use async_hid::{AsyncHidRead, HidBackend};
use futures_channel::oneshot;
use futures_lite::future::{block_on, or};
use futures_lite::stream::StreamExt;
use midir::{MidiInput, MidiInputConnection};

use crate::{Device, Devices, Event, Kind, Reader, lock};

/// How often it looks for new devices.
const PAUSE: Duration = Duration::from_millis(1500);

/// Those with a report: vendor, product, name, kind.
const REPORTS: [(u16, u16, &str, Kind); 5] = [
    (0x077d, 0x0410, "Griffin PowerMate", Kind::PowerMate),
    (0x0b33, 0x0020, "Contour ShuttleXpress", Kind::ShuttleXpress),
    (0x0b33, 0x0030, "Contour ShuttlePro v2", Kind::ShuttlePro),
    (0x05f3, 0x0240, "Contour ShuttlePro", Kind::ShuttlePro),
    (0x077d, 0x04aa, "Griffin SoundKnob", Kind::PowerMate),
];

/// The FlexControl on its serial port.
const FLEX: (u16, u16) = (0x2192, 0x0010);
const FLEX_SPEED: u32 = 9600;

/// Something that is there.
#[derive(Clone)]
enum Place {
    Hid(async_hid::DeviceId),
    Serial(String),
    #[cfg(target_os = "linux")]
    Input(std::path::PathBuf),
    Midi(String),
}

struct Found {
    /// Stays the same as long as it is plugged in.
    key: String,
    name: String,
    kind: Kind,
    place: Place,
}

/// What listens to a device.
enum Listener {
    Thread {
        /// The thread ends when it is gone.
        _alive: oneshot::Sender<()>,
        thread: JoinHandle<Option<String>>,
    },
    /// MIDI has a thread of its own already.
    Midi {
        _connection: MidiInputConnection<()>,
        /// Lets go what is held.
        name: String,
        held: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    },
}

pub fn start(devices: Devices, said: Sender<Event>, over: Receiver<()>) {
    let look = move || {
        let mut listeners: HashMap<String, Listener> = HashMap::new();
        let mut problems: HashMap<String, String> = HashMap::new();
        loop {
            let all = found();
            listeners.retain(|key, listener| {
                let here = all.iter().any(|f| f.key == *key);
                match listener {
                    Listener::Thread { .. } => {}
                    Listener::Midi { name, held, .. } => {
                        if !here {
                            let held = std::mem::take(
                                &mut *held.lock().unwrap_or_else(|e| e.into_inner()),
                            );
                            for control in held {
                                let _ = said.send(Event {
                                    device: name.clone(),
                                    control,
                                    what: crate::What::Up,
                                });
                            }
                        }
                        return here;
                    }
                }
                here && !matches!(listener, Listener::Thread { thread, .. } if thread.is_finished())
            });
            problems.retain(|key, _| all.iter().any(|f| f.key == *key));
            let mut shown = Vec::new();
            for found in all {
                if !listeners.contains_key(&found.key) {
                    match listen(&found, said.clone()) {
                        Ok(listener) => {
                            problems.remove(&found.key);
                            listeners.insert(found.key.clone(), listener);
                        }
                        Err(problem) => {
                            if problems.get(&found.key) != Some(&problem) {
                                log::warn!(target: "knobs", "{}: {problem}", found.name);
                            }
                            problems.insert(found.key.clone(), problem);
                        }
                    }
                }
                shown.push(Device {
                    problem: problems.get(&found.key).cloned(),
                    name: found.name,
                    kind: found.kind,
                });
            }
            *lock(&devices) = shown;
            wait_for_news();
            match over.recv_timeout(PAUSE) {
                Err(RecvTimeoutError::Timeout) => {}
                _ => return,
            }
        }
    };
    let thread = std::thread::Builder::new().name("knobs".into()).spawn(look);
    if let Err(e) = thread {
        log::error!(target: "knobs", "{e}");
    }
}

/// A Mac tells a thread about new MIDI devices only while it runs its loop.
fn wait_for_news() {
    #[cfg(target_os = "macos")]
    {
        use core_foundation::runloop::{CFRunLoop, kCFRunLoopDefaultMode};
        let moment = Duration::from_millis(50);
        // SAFETY: a constant of the system.
        CFRunLoop::run_in_mode(unsafe { kCFRunLoopDefaultMode }, moment, false);
    }
}

fn found() -> Vec<Found> {
    let mut all = hid();
    #[cfg(target_os = "linux")]
    all.extend(powermates(std::path::Path::new("/sys/class/input")));
    all.extend(flexcontrols());
    all.extend(midi_ports());
    // Two of the same are told apart by a number.
    for i in 0..all.len() {
        let before = all[..i].iter().filter(|f| f.name == all[i].name).count();
        if before > 0 {
            all[i].name = format!("{} ({})", all[i].name, before + 1);
        }
    }
    all
}

fn hid() -> Vec<Found> {
    let all = block_on(async {
        let backend = HidBackend::default();
        let devices = backend.enumerate().await.ok()?;
        Some(
            devices
                .map(|d| d.to_device_info())
                .collect::<Vec<_>>()
                .await,
        )
    });
    let mut found: Vec<Found> = Vec::new();
    for info in all.unwrap_or_default() {
        let known = REPORTS
            .iter()
            .find(|r| (r.0, r.1) == (info.vendor_id, info.product_id));
        let key = format!("{:?}", info.id);
        // One with several uses is listed once for each.
        if let Some((_, _, name, kind)) = known
            && !found.iter().any(|f| f.key == key)
        {
            found.push(Found {
                key,
                name: (*name).into(),
                kind: *kind,
                place: Place::Hid(info.id),
            });
        }
    }
    found
}

/// Linux has a driver of its own for the PowerMate, so it has no reports.
#[cfg(target_os = "linux")]
fn powermates(folder: &std::path::Path) -> Vec<Found> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let number = |path: std::path::PathBuf| {
        let text = std::fs::read_to_string(path).ok()?;
        u16::from_str_radix(text.trim(), 16).ok()
    };
    let known = |entry: std::fs::DirEntry| {
        let name = entry.file_name().into_string().ok()?;
        name.strip_prefix("event")?;
        let id = entry.path().join("device/id");
        let (vendor, product) = (number(id.join("vendor"))?, number(id.join("product"))?);
        let known = REPORTS
            .iter()
            .find(|r| (r.0, r.1) == (vendor, product) && r.3 == Kind::PowerMate)?;
        Some(Found {
            key: name.clone(),
            name: known.2.into(),
            kind: Kind::PowerMateInput,
            place: Place::Input(std::path::Path::new("/dev/input").join(name)),
        })
    };
    entries.filter_map(known).collect()
}

fn flexcontrols() -> Vec<Found> {
    let ports = serialport::available_ports().unwrap_or_default();
    // Every serial port of a Mac is there twice. This one waits for a telephone call.
    let ports = ports
        .into_iter()
        .filter(|p| !p.port_name.starts_with("/dev/tty."));
    let is_flex = |p: &serialport::SerialPortInfo| matches!(&p.port_type, serialport::SerialPortType::UsbPort(usb) if (usb.vid, usb.pid) == FLEX);
    ports
        .filter(is_flex)
        .map(|p| Found {
            key: p.port_name.clone(),
            name: "FlexControl".into(),
            kind: Kind::FlexControl,
            place: Place::Serial(p.port_name),
        })
        .collect()
}

fn midi_ports() -> Vec<Found> {
    // Without it ALSA would complain every time.
    if cfg!(target_os = "linux") && !std::path::Path::new("/dev/snd/seq").exists() {
        return Vec::new();
    }
    let Ok(input) = MidiInput::new("Perfect SDR") else {
        return Vec::new();
    };
    let ports = input.ports().into_iter();
    ports
        .filter_map(|port| {
            let name = midi_name(&input.port_name(&port).ok()?);
            // It only gives back what programs send to it.
            (!name.starts_with("Midi Through")).then(|| Found {
                key: format!("midi {}", port.id()),
                name,
                kind: Kind::Midi,
                place: Place::Midi(port.id()),
            })
        })
        .collect()
}

/// The name without what is different after it was plugged in again: ALSA says `Pad:Pad MIDI 1 28:0`.
fn midi_name(name: &str) -> String {
    let number = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    let short = match name.rsplit_once(' ') {
        Some((start, end))
            if end
                .split_once(':')
                .is_some_and(|(a, b)| number(a) && number(b)) =>
        {
            start
        }
        _ => name,
    };
    match short.split_once(':') {
        Some((client, port)) if port.starts_with(client) => port.into(),
        _ => short.into(),
    }
}

fn refused(e: impl std::fmt::Display, kind: Option<ErrorKind>) -> String {
    match kind {
        Some(ErrorKind::PermissionDenied) if cfg!(target_os = "linux") => {
            "This user may not read it. The README of the app says how to allow it".into()
        }
        _ => e.to_string(),
    }
}

/// Opens a device. What it says goes to `said` until the listener is dropped or the device is gone.
fn listen(found: &Found, said: Sender<Event>) -> Result<Listener, String> {
    let name = found.name.clone();
    let mut reader = Reader::new(found.kind);
    if let Place::Midi(id) = &found.place {
        return listen_midi(id, name, reader, said);
    }
    let (alive, over) = oneshot::channel();
    let (opened, open) = channel();
    let place = found.place.clone();
    let run = move || {
        let device = name.clone();
        let tell = |all: Vec<(String, crate::What)>| {
            all.into_iter().all(|(control, what)| {
                let device = device.clone();
                let event = Event {
                    device,
                    control,
                    what,
                };
                said.send(event).is_ok()
            })
        };
        let mut hear = |bytes: &[u8]| tell(reader.read(bytes));
        let result = match place {
            Place::Hid(id) => read_hid(&id, over, opened, &mut hear),
            Place::Serial(port) => read_serial(&port, over, opened, &mut hear),
            #[cfg(target_os = "linux")]
            Place::Input(path) => read_input(&path, over, opened, &mut hear),
            Place::Midi(_) => Ok(()),
        };
        // Nothing stays held when it is unplugged.
        tell(reader.end());
        result.err()
    };
    let thread = std::thread::Builder::new()
        .name("knob".into())
        .spawn(run)
        .map_err(|e| e.to_string())?;
    match open.recv_timeout(Duration::from_secs(3)) {
        Ok(()) => Ok(Listener::Thread {
            _alive: alive,
            thread,
        }),
        Err(RecvTimeoutError::Disconnected) => Err(thread
            .join()
            .ok()
            .flatten()
            .unwrap_or("It cannot be opened".into())),
        Err(RecvTimeoutError::Timeout) => Err("It does not answer".into()),
    }
}

type Hear<'a> = &'a mut dyn FnMut(&[u8]) -> bool;

fn read_hid(
    id: &async_hid::DeviceId,
    mut over: oneshot::Receiver<()>,
    opened: Sender<()>,
    hear: Hear,
) -> Result<(), String> {
    use std::error::Error;
    let error = |e: async_hid::HidError| {
        let kind = e.source().and_then(|s| s.downcast_ref::<std::io::Error>());
        let kind = kind.map(|e| e.kind());
        refused(e, kind)
    };
    block_on(async {
        let backend = HidBackend::default();
        let mut all = backend.query_devices(id).await.map_err(error)?;
        let device = all.next().ok_or("It is gone")?;
        let mut device = device.open_readable().await.map_err(error)?;
        let _ = opened.send(());
        drop(opened);
        let mut buffer = [0; 64];
        loop {
            let end = async {
                let _ = (&mut over).await;
                None
            };
            let next = async { Some(device.read_input_report(&mut buffer).await) };
            let Some(length) = or(end, next).await else {
                return Ok(());
            };
            let length = length.map_err(error)?.min(buffer.len());
            if !hear(&buffer[..length]) {
                return Ok(());
            }
        }
    })
}

#[cfg(target_os = "linux")]
fn read_input(
    path: &std::path::Path,
    mut over: oneshot::Receiver<()>,
    opened: Sender<()>,
    hear: Hear,
) -> Result<(), String> {
    use std::io::Read;
    let error = |e: std::io::Error| refused(&e, Some(e.kind()));
    let file = std::fs::File::open(path).map_err(error)?;
    let file = async_io::Async::new(file).map_err(error)?;
    let _ = opened.send(());
    drop(opened);
    block_on(async {
        let mut buffer = [0; 24 * 16];
        loop {
            let end = async {
                let _ = (&mut over).await;
                None
            };
            let next = async { Some(file.read_with(|mut f| f.read(&mut buffer)).await) };
            match or(end, next).await {
                None | Some(Ok(0)) => return Ok(()),
                Some(Ok(length)) if hear(&buffer[..length]) => {}
                Some(Ok(_)) => return Ok(()),
                Some(Err(e)) => return Err(error(e)),
            }
        }
    })
}

fn read_serial(
    port: &str,
    mut over: oneshot::Receiver<()>,
    opened: Sender<()>,
    hear: Hear,
) -> Result<(), String> {
    let error = |e: std::io::Error| refused(&e, Some(e.kind()));
    let mut port = serial2::SerialPort::open(port, FLEX_SPEED).map_err(error)?;
    port.set_read_timeout(Duration::from_millis(200))
        .map_err(error)?;
    let _ = opened.send(());
    drop(opened);
    let mut buffer = [0; 256];
    // The listener was dropped if there is an answer or nobody is left to give one.
    while let Ok(None) = over.try_recv() {
        match port.read(&mut buffer) {
            // The end of a cable that was pulled out.
            Ok(0) => return Ok(()),
            Ok(length) if hear(&buffer[..length]) => {}
            Ok(_) => return Ok(()),
            Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::Interrupted) => {}
            Err(e) => return Err(error(e)),
        }
    }
    Ok(())
}

fn listen_midi(
    id: &str,
    name: String,
    mut reader: Reader,
    said: Sender<Event>,
) -> Result<Listener, String> {
    let input = MidiInput::new("Perfect SDR").map_err(|e| e.to_string())?;
    let port = input.find_port_by_id(id).ok_or("It is gone")?;
    let held = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let (device, holds) = (name.clone(), held.clone());
    let hear = move |_: u64, bytes: &[u8], (): &mut ()| {
        for (control, what) in reader.read(bytes) {
            if let Ok(mut holds) = holds.lock() {
                holds.retain(|c| *c != control);
                if what == crate::What::Down {
                    holds.push(control.clone());
                }
            }
            let _ = said.send(Event {
                device: device.clone(),
                control,
                what,
            });
        }
    };
    let connection = input.connect(&port, "Perfect SDR", hear, ()).map_err(|e| {
        match cfg!(target_os = "windows") {
            true => format!("{e}. Another program may be using it"),
            false => e.to_string(),
        }
    })?;
    Ok(Listener::Midi {
        _connection: connection,
        name,
        held,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_midi_device_keeps_its_name() {
        for (name, short) in [
            ("Pad Mini:Pad Mini MIDI 1 28:0", "Pad Mini MIDI 1"),
            ("CTR2-MIDI:MIDI 1 20:0", "CTR2-MIDI:MIDI 1"),
            ("CTR2-MIDI", "CTR2-MIDI"),
            ("Deck 4", "Deck 4"),
        ] {
            assert_eq!(midi_name(name), short);
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn finds_the_powermate_of_linux() {
        let folder = std::env::temp_dir().join(format!("perfect-sdr-knob-{}", std::process::id()));
        for (name, vendor, product) in [("event3", "077d", "0410"), ("event4", "046d", "c52b")] {
            let id = folder.join(name).join("device/id");
            std::fs::create_dir_all(&id).unwrap();
            std::fs::write(id.join("vendor"), format!("{vendor}\n")).unwrap();
            std::fs::write(id.join("product"), format!("{product}\n")).unwrap();
        }
        let found = powermates(&folder);
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "Griffin PowerMate");
        let Place::Input(path) = &found[0].place else {
            panic!("another place");
        };
        assert_eq!(path, std::path::Path::new("/dev/input/event3"));
    }

    /// Real ones may be there or not; what counts is that the threads end.
    #[test]
    fn everything_ends_when_nobody_listens() {
        let (said, events) = channel();
        let (alive, over) = channel();
        start(Devices::default(), said, over);
        std::thread::sleep(Duration::from_millis(100));
        drop(alive);
        let limit = std::time::Instant::now() + Duration::from_secs(20);
        while events.try_recv() != Err(std::sync::mpsc::TryRecvError::Disconnected) {
            assert!(std::time::Instant::now() < limit);
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
