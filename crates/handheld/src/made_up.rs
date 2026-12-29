// SPDX-License-Identifier: MPL-2.0

//! A radio that does not exist, behind a port of this computer. For tests, and for the app when it shows samples.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::channel::{Channel, Tone};
use crate::family::Family;
use crate::image::Image;
use crate::{uv5r, uv17pro, uvk5};

/// What goes wrong, once.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Fault {
    /// It says nothing any more after so many rows that were written.
    Silent(usize),
    /// It agrees but does not keep this row.
    Forgets(usize),
    Refuses(usize),
    /// Only understands the first word of the other kind.
    OldHello,
    LongIdent,
    /// Agrees with a piece only when the next one is asked for.
    LateYes,
    Off,
    /// It has a key of its own.
    Locked,
    /// It answers in the way of newer programs.
    NewerProgram,
}

struct State {
    image: Image,
    written: Vec<usize>,
    fault: Option<Fault>,
    restarts: usize,
}

pub struct MadeUp {
    address: SocketAddr,
    state: Arc<Mutex<State>>,
}

/// The memory of a radio with some channels.
pub fn image() -> Image {
    let mut image = Image::empty(
        Family::Uv5r,
        vec![0xaa, 0x01, 0x76, 0x04, 0x00, 0x05, 0x20, 0xdd],
    );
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

/// The memory of a radio of another family with some channels.
pub fn image_of(family: Family) -> Image {
    let ident: &[u8] = match family {
        family if family.is_like_uv5r() => {
            let mut image = image();
            image.family = family;
            return image;
        }
        Family::UvK5 => b"k5_2.01.26",
        Family::Bf888s => b"P3107\xf7\0\0",
        Family::BfT1 => b" BF9100S",
        Family::UvB5 => b"HKT511\0\x04",
        _ => &[1, 0x36, 1, 0x74, 4, 0, 5, 0x20, 2, 0, 2, 0x60, 0, 0, 0, 0],
    };
    let mut image = Image::empty(family, ident.into());
    match family {
        Family::UvK5 => {
            image.put(0x0e70, &[0, 1, 1, 0, 0, 0, 4, 2]);
            image.put(0x0e78, &[0, 2, 0, 4, 0, 3, 1, 1]);
            image.put(0x0e90, &[1, 3, 8, 1, 6, 0, 0, 1]);
            image.put(0x0ea0, &[1]);
        }
        Family::Bf888s => {
            image.put(0x2b0, &[1, 0, 1, 0, 2, 0, 1, 1, 0, 1]);
            image.put(0x3c0, &[3, 3, 1, 6]);
            image.put(0x3d0, b"\0\0\xf77013P");
        }
        Family::BfT1 => {
            image.put(0x150, &[0x60, 0x13, 0x40, 0x17, 0x00, 0x40, 0x00, 0x47]);
            image.put(0x162, &[3, 0, 4, 0xe9, 0, 1, 0, 0, 1, 0, 0, 0, 0, 1]);
        }
        Family::UvB5 => {
            image.put(0x0d00, &[1, 0x60, 8, 2, 0, 1, 0]);
            image.put(0x0f00, &[0x60, 0x13, 0x40, 0x17, 0x00, 0x40, 0x00, 0x48]);
        }
        _ => {
            image.put(0x9000, &[3, 1, 0, 3, 1, 2, 1, 1, 0, 0, 1, 0, 0, 0, 0, 0]);
            image.put(0x9010, &[0; 0x30]);
        }
    }
    let first = family.numbers().start;
    let channels = [
        ("Calling 70", 433_500_000, 433_500_000, 0),
        ("Repeater 1", 438_800_000, 431_200_000, 1230),
        ("Repeater 2", 439_150_000, 431_550_000, 885),
        ("Simplex", 433_450_000, 433_450_000, 0),
    ];
    for (place, (name, receive, send, tone)) in channels.into_iter().enumerate() {
        let channel = Channel {
            name: family.usual(name),
            receive,
            send: Some(send),
            send_tone: if tone > 0 {
                Tone::Ctcss(tone)
            } else {
                Tone::None
            },
            wide: true,
            scan: true,
            ..Default::default()
        };
        image
            .set_channel(first + place, Some(&channel))
            .expect("they fit");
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
            restarts: 0,
        }));
        let shared = Arc::clone(&state);
        let family = state.lock().map(|s| s.image.family()).unwrap_or_default();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let _ = match family {
                    f if f.is_like_uv5r() => serve(stream, &shared),
                    Family::UvK5 => serve_uvk5(stream, &shared),
                    Family::Bf888s | Family::BfT1 | Family::UvB5 => serve_program(stream, &shared),
                    _ => serve_uv17pro(stream, &shared),
                };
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

    /// How often it was told to start anew.
    pub fn restarts(&self) -> usize {
        self.state().restarts
    }

    pub fn break_down(&self, fault: Fault) {
        self.state().fault = Some(fault);
    }
}

/// What the radio does with a row that is written.
enum Take {
    Keeps,
    Refuses,
    GoesSilent,
}

/// Keeps a row, or does what is to go wrong.
fn take_row(state: &mut State, at: usize, row: &[u8]) -> Take {
    let count = state.written.len();
    let hit = match state.fault {
        Some(f @ (Fault::Silent(n) | Fault::Forgets(n) | Fault::Refuses(n))) if n == count => {
            state.fault = None;
            Some(f)
        }
        _ => None,
    };
    match hit {
        Some(Fault::Silent(_)) => return Take::GoesSilent,
        Some(Fault::Refuses(_)) => return Take::Refuses,
        Some(_) => {}
        None => state.image.put(at, row),
    }
    state.written.push(at);
    Take::Keeps
}

/// A UV-K5.
fn serve_uvk5(mut stream: TcpStream, state: &Mutex<State>) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let mut time = None;
    loop {
        let mut head = [0; 4];
        stream.read_exact(&mut head)?;
        let mut inner = vec![0; usize::from(head[2]) + 4];
        stream.read_exact(&mut inner)?;
        inner.truncate(inner.len() - 2);
        let Some((number, data)) = uvk5::unwrap(inner) else {
            continue;
        };
        let mut state = state.lock().unwrap_or_else(|e| e.into_inner());
        if state.fault == Some(Fault::Off) {
            continue;
        }
        let at = || usize::from(data[0]) | usize::from(data[1]) << 8;
        let answer = match number {
            uvk5::HELLO => {
                time = Some(data);
                let mut answer = [state.image.ident(), &[0; 16]].concat();
                answer.truncate(16);
                answer.extend([u8::from(state.fault == Some(Fault::Locked)), 0, 0, 0]);
                answer.extend([7; 16]);
                answer
            }
            uvk5::RESTART => {
                state.restarts += 1;
                time = None;
                continue;
            }
            // It only listens to the one who greeted it.
            _ if time.as_deref() != data.get(4..8) => continue,
            uvk5::READ => {
                let count = usize::from(data[2]);
                [&data[..4], state.image.bytes(at()..at() + count)].concat()
            }
            uvk5::WRITE => match take_row(&mut state, at(), &data[8..]) {
                Take::Keeps => data[..2].to_vec(),
                Take::Refuses => vec![0xff, 0xff],
                Take::GoesSilent => {
                    time = None;
                    continue;
                }
            },
            _ => continue,
        };
        drop(state);
        // It also talks to itself.
        stream.write_all(b"sq0\r\n")?;
        stream.write_all(&uvk5::wrap(number + 1, &answer))?;
    }
}

/// One of the newer radios of Baofeng.
fn serve_uv17pro(mut stream: TcpStream, state: &Mutex<State>) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());
    let family = lock().image.family();
    let start = uv17pro::start(family).expect("it is one of them");
    let mixed = |mut bytes: Vec<u8>| {
        if let Some((letters, _)) = &start.mix {
            uv17pro::mix(&mut bytes, letters);
        }
        bytes
    };
    // How far the greeting is. Pieces are only given after all of it.
    let mut greeted = 0;
    let whole = if start.mix.is_some() { 4 } else { 2 };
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
            b'P' if greeted == 0 => {
                let word = [vec![first], take(15, &mut stream)?].concat();
                if fault == Some(Fault::NewerProgram) {
                    stream.write_all(b"A")?;
                } else if word == start.hello {
                    greeted = 1;
                    // The cable gives back a little of what it sent.
                    stream.write_all(&[0, 0x10, 6])?;
                }
            }
            b'F' if greeted == 1 => {
                greeted = 2;
                stream.write_all(lock().image.ident())?;
            }
            b'M' if greeted == 2 && whole == 4 => {
                greeted = 3;
                stream.write_all(b"BF v0.1 +L")?;
            }
            b'S' if greeted == 3 => {
                let choice = [vec![first], take(24, &mut stream)?].concat();
                if start.mix.is_some_and(|(_, c)| choice == c) {
                    greeted = 4;
                    stream.write_all(&[6])?;
                }
            }
            b'E' => greeted = 0,
            b'R' | b'W' if greeted == whole => {
                let head = take(3, &mut stream)?;
                let at = usize::from(head[0]) << 8 | usize::from(head[1]);
                assert_eq!(usize::from(head[2]), uv17pro::BLOCK, "as the maker does it");
                let place = at..at + uv17pro::BLOCK;
                if first == b'R' {
                    let piece = mixed(lock().image.bytes(place).to_vec());
                    stream.write_all(&[&[first], &head[..], &piece].concat())?;
                    continue;
                }
                let block = mixed(take(uv17pro::BLOCK, &mut stream)?);
                let taken = take_row(&mut lock(), at, &block);
                match taken {
                    Take::Keeps => stream.write_all(&[6])?,
                    Take::Refuses => stream.write_all(&[0x15])?,
                    Take::GoesSilent => greeted = 0,
                }
            }
            _ => std::thread::sleep(Duration::from_millis(1)),
        }
    }
}

/// A BF-888S, a BF-T1 or a UV-B5.
fn serve_program(mut stream: TcpStream, state: &Mutex<State>) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());
    let family = lock().image.family();
    let mut open = false;
    let mut greeted = false;
    let mut reads = false;
    let take = |count: usize, stream: &mut TcpStream| {
        let mut bytes = vec![0; count];
        stream.read_exact(&mut bytes).map(|()| bytes)
    };
    loop {
        let asked = Instant::now();
        let first = take(1, &mut stream)?[0];
        // After a while of silence it is a normal radio again.
        open &= asked.elapsed() < Duration::from_secs(1);
        let fault = lock().fault;
        if fault == Some(Fault::Off) {
            continue;
        }
        match first {
            b'P' if !open => {
                reads = false;
                open = take(6, &mut stream)? == b"ROGRAM";
                // Some do not listen to the word alone.
                open &= fault != Some(Fault::OldHello) || std::mem::take(&mut greeted);
                if open {
                    stream.write_all(&[6])?;
                }
            }
            2 if open => stream.write_all(lock().image.ident())?,
            2 => greeted = true,
            6 if open && reads && family == Family::UvB5 => stream.write_all(&[0x78])?,
            6 if open => stream.write_all(&[6])?,
            b'b' if open => {
                open = false;
                lock().restarts += 1;
                stream.write_all(&[0])?;
            }
            b'R' if open => {
                reads = true;
                let ask = take(3, &mut stream)?;
                let at = usize::from(ask[0]) << 8 | usize::from(ask[1]);
                let head = [b'W', ask[0], ask[1], ask[2]];
                let place = at..at + usize::from(ask[2]);
                let answer = [&head[..], lock().image.bytes(place)].concat();
                stream.write_all(&answer)?;
            }
            b'W' if open => {
                let head = take(3, &mut stream)?;
                let at = usize::from(head[0]) << 8 | usize::from(head[1]);
                let row = take(usize::from(head[2]), &mut stream)?;
                let taken = take_row(&mut lock(), at, &row);
                match taken {
                    Take::Keeps => stream.write_all(&[6])?,
                    Take::Refuses => stream.write_all(&[0x15])?,
                    Take::GoesSilent => open = false,
                }
            }
            _ => std::thread::sleep(Duration::from_millis(1)),
        }
    }
}

fn serve(mut stream: TcpStream, state: &Mutex<State>) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());
    let mut open = false;
    let hello = uv5r::hello(lock().image.family()).expect("it is one of them");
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
                    Some(Fault::OldHello) => hello[hello.len() - 1],
                    _ => hello[0],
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
                    _ => lock().image.ident().to_vec(),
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
                let taken = take_row(&mut lock(), at, &row);
                match taken {
                    Take::Keeps => stream.write_all(&[6])?,
                    Take::Refuses => stream.write_all(&[0x15])?,
                    Take::GoesSilent => open = false,
                }
            }
            // A radio that was not greeted ignores everything.
            _ => std::thread::sleep(Duration::from_millis(1)),
        }
    }
}
