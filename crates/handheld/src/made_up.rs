// SPDX-License-Identifier: MPL-2.0

//! A radio that does not exist, behind a port of this computer. For tests, and for the app when it shows samples.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::channel::{Channel, Tone};
use crate::image::Image;

/// What goes wrong, once.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Fault {
    /// It says nothing any more after so many rows that were written.
    Silent(usize),
    /// It agrees but does not keep this row.
    Forgets(usize),
    Refuses(usize),
    /// Only understands the magic of the first ones.
    OldHello,
    LongIdent,
    /// Agrees with a piece only when the next one is asked for.
    LateYes,
    Off,
}

struct State {
    image: Image,
    written: Vec<usize>,
    fault: Option<Fault>,
}

pub struct MadeUp {
    address: SocketAddr,
    state: Arc<Mutex<State>>,
}

/// The memory of a radio with some channels.
pub fn image() -> Image {
    let mut image = Image::empty([0xaa, 0x01, 0x76, 0x04, 0x00, 0x05, 0x20, 0xdd]);
    image.put(0x0800, &[0; 0x800]);
    // Squelch 3, battery saver, dual watch, beep, English, number and name.
    image.put(0x0e20, &[3, 1, 0, 3, 0, 0, 5, 1, 1, 3, 0, 0, 0, 0, 1, 0]);
    image.put(0x0e35, &[1, 0, 0, 1]);
    image.put(0x1ed0, b"WELCOME       ");
    image.put(0x1ef0, b"BFB297        ");
    let channel = |name: &str, receive, send, tone| Channel {
        name: name.into(),
        receive,
        send: Some(send),
        send_tone: Tone::Ctcss(tone),
        wide: true,
        scan: true,
        ..Default::default()
    };
    let simplex = |name: &str, frequency| Channel {
        send_tone: Tone::None,
        ..channel(name, frequency, frequency, 0)
    };
    for (number, channel) in [
        simplex("CALL 2", 145_500_000),
        simplex("CALL 70", 433_500_000),
        channel("RPT 1", 145_600_000, 145_000_000, 885),
        channel("RPT 2", 145_737_500, 145_137_500, 670),
        channel("RPT 3", 438_800_000, 431_200_000, 1230),
        simplex("SIMPLEX", 145_225_000),
    ]
    .iter()
    .enumerate()
    {
        image.set_channel(number, Some(channel)).expect("they fit");
    }
    image
}

impl MadeUp {
    pub fn start(image: Image) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
        let address = listener.local_addr().expect("it has an address");
        let state = Arc::new(Mutex::new(State {
            image,
            written: Vec::new(),
            fault: None,
        }));
        let shared = Arc::clone(&state);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let _ = serve(stream, &shared);
            }
        });
        Self { address, state }
    }

    pub fn address(&self) -> String {
        self.address.to_string()
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn image(&self) -> Image {
        self.state().image.clone()
    }

    /// The addresses of the rows that were written.
    pub fn written(&self) -> Vec<usize> {
        self.state().written.clone()
    }

    pub fn break_down(&self, fault: Fault) {
        self.state().fault = Some(fault);
    }
}

const MAGIC: [u8; 4] = [0x20, 0x12, 0x07, 0x25];
const OLD: [u8; 4] = [0x01, 0x25, 0x98, 0x4d];

fn serve(mut stream: TcpStream, state: &Mutex<State>) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());
    let mut open = false;
    let mut late = false;
    let take = |count: usize, stream: &mut TcpStream| {
        let mut bytes = vec![0; count];
        stream.read_exact(&mut bytes).map(|()| bytes)
    };
    loop {
        let first = take(1, &mut stream)?[0];
        let fault = lock().fault;
        if fault == Some(Fault::Off) {
            continue;
        }
        match first {
            0x50 => {
                let magic = take(6, &mut stream)?;
                let wanted = match fault {
                    Some(Fault::OldHello) => OLD,
                    _ => MAGIC,
                };
                open = magic[2..] == wanted;
                if open {
                    stream.write_all(&[6])?;
                }
            }
            2 if open => {
                let ident = match fault {
                    Some(Fault::LongIdent) => vec![
                        0xaa, 0x30, 0x30, 0x01, 0x30, 0x76, 0x30, 0x04, 0x00, 0x05, 0x20, 0xdd,
                    ],
                    _ => lock().image.to_file()[..8].to_vec(),
                };
                stream.write_all(&ident)?;
            }
            6 if open => match fault {
                // Not at the start, when the program waits for it.
                Some(Fault::LateYes) if late => {}
                _ => stream.write_all(&[6])?,
            },
            b'S' if open => {
                let ask = take(3, &mut stream)?;
                let at = usize::from(ask[0]) << 8 | usize::from(ask[1]);
                let mut answer = vec![];
                if late && fault == Some(Fault::LateYes) {
                    answer.push(6);
                }
                late = true;
                answer.extend([b'X', ask[0], ask[1], ask[2]]);
                let state = lock();
                for row in (at..at + usize::from(ask[2])).step_by(16) {
                    answer.extend(state.image.row(row));
                }
                drop(state);
                stream.write_all(&answer)?;
            }
            b'X' if open => {
                let head = take(3, &mut stream)?;
                let at = usize::from(head[0]) << 8 | usize::from(head[1]);
                let row = take(usize::from(head[2]), &mut stream)?;
                let mut state = lock();
                let count = state.written.len();
                let hit = match state.fault {
                    Some(f @ (Fault::Silent(n) | Fault::Forgets(n) | Fault::Refuses(n)))
                        if n == count =>
                    {
                        state.fault = None;
                        Some(f)
                    }
                    _ => None,
                };
                match hit {
                    Some(Fault::Silent(_)) => {
                        open = false;
                        continue;
                    }
                    Some(Fault::Refuses(_)) => {
                        drop(state);
                        stream.write_all(&[0x15])?;
                        continue;
                    }
                    Some(_) => {}
                    None => state.image.put(at, &row),
                }
                state.written.push(at);
                drop(state);
                stream.write_all(&[6])?;
            }
            // A radio that was not greeted ignores everything.
            _ => std::thread::sleep(Duration::from_millis(1)),
        }
    }
}
