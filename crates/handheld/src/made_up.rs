// SPDX-License-Identifier: MPL-2.0

//! A radio that does not exist, behind a port of this computer. For tests, and for the app when it shows samples.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::channel::{Channel, Tone};
use crate::family::{Family, Speech};
use crate::image::Image;
use crate::program::{Hears, Words, YES};
use crate::{
    alinco, at778, at5888, bcm220, bj9900, btech, d9000, dr735, ft4, ft2800, ha1, icom, kenwood,
    kenwood_old, leixen, lt725, m6, program, rh5pro, th9800, thd74, thk20, tk11, tk280, tk3140,
    uv17, uv17pro, uv88, uvk5, uvl15w, v6, wouxun, yaesu,
};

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
            if family.numbers().start > 0 {
                image.memory[..0x800].fill(0xff);
                add_channels(&mut image);
            }
            return image;
        }
        Family::UvK5 => b"k5_2.01.26",
        Family::UvK1 => b"7.03.05",
        Family::UvK5F4hwn => b"F4HWN v4.3",
        Family::UvK1F4hwn => b"F4HWN v6.3.0",
        Family::UvK5Dondji => b"Dondji 1.0",
        _ => &[1, 0x36, 1, 0x74, 4, 0, 5, 0x20, 2, 0, 2, 0x60, 0, 0, 0, 0],
    };
    let mut image = Image::empty(family, ident.into());
    if let Speech::Words(words) = &family.facts().speech {
        let names = words.steps.iter().filter_map(|s| match s.1 {
            Hears::Name(count) => Some(count),
            Hears::Means(_, name) => Some(name.len()),
            Hears::Word(_) | Hears::Some(_) | Hears::Maybe(_) => None,
        });
        image = Image::empty(family, words.names.first().map_or(vec![], |n| n.to_vec()));
        image.ident.resize(names.sum(), 0);
        for setting in family.settings() {
            let first = setting.values.first().expect("it has some");
            image
                .set_setting(setting, first)
                .expect("it is one of them");
        }
        for number in family.numbers() {
            family.layout().write(&mut image.memory, number, None);
        }
    }
    if let Speech::Uv88(word) = &family.facts().speech {
        let mut ident = [&uv88::SAYS[..], &[uv88::NAME], &word[..]].concat();
        ident.resize(uv88::IDENT - 1, 0);
        ident.push(uv88::END);
        if *word == uv88::CODED {
            ident = [
                &uv88::SAYS[..],
                &[uv88::NAME],
                &uv88::coded(&[&word[..], &[0; 27]].concat()),
            ]
            .concat();
            ident.push(uv88::END);
        }
        image = Image::empty(family, ident);
        if *word == uv88::CODED {
            image.put(0x1f00, &[0; 0x40]);
        } else {
            image.put(0x1160, &[0; 0x60]);
        }
    }
    if let Speech::Seeded(_) = &family.facts().speech {
        let mut ident = b"BF-K6".to_vec();
        ident.resize(rh5pro::IDENT, 0xff);
        image = Image::empty(family, ident);
        image.put(0x7a80, &[0xff; 0x600]);
        for setting in family.settings() {
            let first = setting.values.first().expect("it has some");
            image
                .set_setting(setting, first)
                .expect("it is one of them");
        }
        for number in family.numbers() {
            family.layout().write(&mut image.memory, number, None);
        }
    }
    if let Speech::Echoed(name) = &family.facts().speech {
        let mut ident = name.to_vec();
        ident.resize(9, 0);
        ident.extend(b"V100\0\0");
        image = Image::empty(family, ident);
        image.put(0, b"4123");
        image.put(0x0e50, &[0; 0x40]);
        image.put(0x2000, &[0; 0x40]);
        for number in family.numbers() {
            family.layout().write(&mut image.memory, number, None);
        }
    }
    if let Speech::Plain(names) = &family.facts().speech {
        let is_first_kind = names[0].contains(' ');
        let (name, version) = names[0].split_once(' ').unwrap_or((names[0], "V100"));
        let mut ident = format!("I{name}").into_bytes();
        ident.resize(8, 0);
        ident.push(1);
        ident.extend(version.bytes());
        ident.resize(at778::IDENT - 1, 0);
        image = Image::empty(family, ident);
        if is_first_kind {
            image.put(at778::USED, &[0; 0x40]);
        }
        for number in family.numbers() {
            family.layout().write(&mut image.memory, number, None);
        }
    }
    if let Speech::Copied(how) = &family.facts().speech {
        let mut ident = how.model.to_vec();
        // One says in two bytes what it is.
        if !matches!(how.parts, yaesu::Parts::Numbered(_)) {
            ident.resize(yaesu::HEAD, 0);
        }
        image = Image::empty(family, ident.clone());
        image.memory.fill(0);
        if !how.is_apart() {
            image.put(0, &ident);
        }
        for number in family.numbers() {
            family.layout().write(&mut image.memory, number, None);
        }
    }
    if let Speech::Icom(how) = &family.facts().speech {
        image = Image::empty(family, [&how.model[..], &[1, 0, 0, 0]].concat());
        image.memory.fill(0);
        for number in family.numbers() {
            family.layout().write(&mut image.memory, number, None);
        }
    }
    if let Speech::Leixen(how) = &family.facts().speech {
        image = Image::empty(family, b"leixen".to_vec());
        image.put(leixen::MAKER, b"Leixen\xff\x06");
        image.put(leixen::MODEL.start, how.model);
    }
    if let Speech::Mapped(how) = &family.facts().speech {
        image = Image::empty(family, [&[uv17::YES][..], &how.said[..]].concat());
        for (place, block) in how.order.iter().enumerate() {
            image.put((place + 1) * uv17::BLOCK - 1, &[uv17::mark(*block)]);
        }
    }
    if let Speech::Lines(how) = &family.facts().speech {
        image = Image::empty(family, how.said.as_bytes().to_vec());
        image.memory.fill(0);
    }
    if let Speech::Framed(hello) = &family.facts().speech {
        image = Image::empty(family, hello.says.to_vec());
    }
    if let Speech::Summed = &family.facts().speech {
        image = Image::empty(family, b"M6".to_vec());
    }
    if let Speech::Bracketed = &family.facts().speech {
        image = Image::empty(family, b"HRK-2820H".to_vec());
        image.memory.fill(0);
    }
    if let Speech::Shifted = &family.facts().speech {
        image = Image::empty(family, uvl15w::NAME.to_vec());
        uvl15w::emptied(&mut image.memory);
        add_channels(&mut image);
        return image;
    }
    if let Speech::Paged = &family.facts().speech {
        image = Image::empty(family, v6::HELLO.to_vec());
    }
    if let Speech::Parted(kind) = &family.facts().speech {
        image = Image::empty(family, kind.said.to_vec());
        ha1::emptied(kind, &mut image.memory);
        add_channels(&mut image);
        return image;
    }
    if let Speech::Luiton(name) = &family.facts().speech {
        image = Image::empty(family, name.to_vec());
    }
    if let Speech::Programmed(name) = &family.facts().speech {
        image = Image::empty(family, name.as_bytes().to_vec());
    }
    if let Speech::Keyed = &family.facts().speech {
        image = Image::empty(family, thk20::NAME_SAID.to_vec());
    }
    if let Speech::Rowwise = &family.facts().speech {
        image = Image::empty(family, dr735::SAID.to_vec());
    }
    if let Speech::Wide = &family.facts().speech {
        image = Image::empty(family, b"1.0.3".to_vec());
        image.memory.fill(0);
        image.memory[0x11000..0x11400].fill(0xff);
        add_channels(&mut image);
        return image;
    }
    if let Speech::Either = &family.facts().speech {
        image = Image::empty(family, bcm220::SAID.to_vec());
        image.memory.fill(0);
        add_channels(&mut image);
        return image;
    }
    if let Speech::Unasked = &family.facts().speech {
        image = Image::empty(family, bj9900::NAME.to_vec());
    }
    if let Speech::Asked(how) = &family.facts().speech {
        image = Image::empty(family, how.word.to_vec());
        if how.is_long {
            // Only the first byte of a free channel is zero, and the beginning is never read.
            for number in family.numbers() {
                image.put(family.layout().places(number)[0].start, &[0]);
            }
        } else {
            image.memory.fill(0);
        }
        image.put(how.mark.0, how.mark.1);
    }
    if let Speech::Tyt(how) = &family.facts().speech {
        image = Image::empty(family, how.said.to_vec());
        image.put(0, how.said);
        for number in family.numbers() {
            for (at, bit) in family.layout().bits(number) {
                image.memory[at] &= !bit;
            }
            family.layout().write(&mut image.memory, number, None);
        }
    }
    if let Speech::Mobile(how) = &family.facts().speech {
        let mut ident = [&[btech::YES][..], how.names[0]].concat();
        ident.resize(btech::IDENT, 0);
        image = Image::empty(family, ident);
        image.put(0x3f70, how.names[0]);
    }
    if let Speech::Wouxun(frames) = &family.facts().speech {
        let mut ident = frames.name.to_vec();
        ident.resize(if frames.place.is_some() { 16 } else { 74 }, 0);
        image = Image::empty(family, ident.clone());
        if let Some(place) = frames.place {
            image.put(place, &ident);
        }
        for setting in family.settings() {
            let first = setting.values.first().expect("it has some");
            image
                .set_setting(setting, first)
                .expect("it is one of them");
        }
        for number in family.numbers() {
            family.layout().write(&mut image.memory, number, None);
        }
    }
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
        _ if family.has_gaps() => {
            image.put(0x9000, &[3, 1, 0, 3, 1, 2, 1, 1, 0, 0, 1, 0, 0, 0, 0, 0]);
            image.put(0x9010, &[0; 0x30]);
        }
        Family::Tk280 | Family::Tk380 | Family::Tk780 | Family::Tk880 => {
            tk280::with_a_group(&mut image.memory);
        }
        Family::Tk2140k | Family::Tk3140k | Family::Tk3140k2 | Family::Tk3140k3 => {
            tk3140::with_a_group(&mut image.memory);
        }
        _ => {}
    }
    add_channels(&mut image);
    image
}

/// Some channels for a radio of any family.
fn add_channels(image: &mut Image) {
    let family = image.family;
    let first = family.numbers().start;
    let channels = [
        ("Calling 70", 433_500_000, 433_500_000, 0),
        ("Repeater 1", 438_800_000, 431_200_000, 1230),
        ("Repeater 2", 439_150_000, 431_550_000, 885),
        ("Simplex", 433_450_000, 433_450_000, 0),
    ];
    // The smallest radios keep half of their places free.
    let count = family.numbers().len().min(8) / 2;
    let channels = channels.into_iter().take(count).enumerate();
    for (place, (name, receive, send, tone)) in channels {
        let mut channel = Channel {
            name: family.usual(name),
            receive,
            send: Some(send),
            send_tone: match tone {
                0 => Tone::None,
                _ => Tone::Ctcss(tone),
            },
            wide: true,
            scan: true,
            ..Default::default()
        };
        // Those that it does not have become others.
        let (start, end) = family.facts().bands[0];
        if family.possible(receive).is_err() || family.is_fixed() {
            channel.receive = (start + end) / 200_000 * 100_000 + 100_000 * place as u32;
            channel.send = Some(channel.receive);
        }
        let first = first + family.layout().behind(channel.receive);
        family
            .layout()
            .write(&mut image.memory, first + place, Some(&channel));
    }
}

/// The number of the first channel of a made-up radio.
pub fn first_of(family: Family) -> usize {
    let numbers = family.numbers();
    let image = image_of(family);
    let found = numbers.clone().find(|n| image.channel(*n).is_some());
    found.unwrap_or(numbers.start)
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
                let _ = match &family.facts().speech {
                    Speech::Uv5r(hello) => serve(stream, &shared, hello),
                    Speech::UvK5(_) => serve_uvk5(stream, &shared),
                    Speech::Uv17Pro(start) => serve_uv17pro(stream, &shared, start),
                    Speech::Uv88(word) => serve_uv88(stream, &shared, word),
                    Speech::Seeded(_) => serve_seeded(stream, &shared),
                    Speech::Echoed(_) => serve_echoed(stream, &shared, true),
                    Speech::Plain(_) => serve_echoed(stream, &shared, false),
                    Speech::Icom(how) => serve_icom(stream, &shared, how),
                    Speech::Copied(how) if how.is_framed() => serve_framed(stream, &shared, how),
                    Speech::Copied(how) => serve_copied(stream, &shared, how),
                    Speech::Mobile(how) => serve_mobile(stream, &shared, how),
                    Speech::Tyt(how) => serve_tyt(stream, &shared, how),
                    Speech::Lines(how) => serve_lines(stream, &shared, how),
                    Speech::Asked(how) => serve_asked(stream, &shared, how),
                    Speech::Luiton(_) => serve_luiton(stream, &shared),
                    Speech::Paged => serve_paged(stream, &shared),
                    Speech::Shifted => serve_shifted(stream, &shared),
                    Speech::Parted(kind) => serve_parted(stream, &shared, kind),
                    Speech::Bracketed => serve_bracketed(stream, &shared),
                    Speech::Unasked => serve_unasked(stream, &shared),
                    Speech::Rowwise => serve_rowwise(stream, &shared),
                    Speech::Either => serve_either(stream, &shared),
                    Speech::Wide => serve_wide(stream, &shared),
                    Speech::Keyed => serve_keyed(stream, &shared),
                    Speech::Programmed(name) => serve_programmed(stream, &shared, name),
                    Speech::Summed => serve_summed(stream, &shared),
                    Speech::Mapped(how) => serve_mapped(stream, &shared, how),
                    Speech::Leixen(_) => serve_leixen(stream, &shared, &leixen::USUAL),
                    Speech::Framed(hello) => serve_leixen(stream, &shared, hello),
                    Speech::Wouxun(frames) => serve_wouxun(stream, &shared, frames),
                    Speech::Words(words) => serve_words(stream, &shared, words),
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

/// What one of the oldest Kenwoods answers to a line. `None` if it goes silent.
fn old_line(state: &mut State, old: &kenwood_old::Old, said: &str, line: &str) -> Option<String> {
    let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
    match word {
        "ID" => return Some(format!("ID {said}")),
        "AI" => return Some(line.into()),
        "MR" | "MW" | "MNA" => {}
        _ => return Some(kenwood::WHAT.into()),
    }
    let begins = if word == "MNA" { 2 } else { 3 };
    let mut parts = rest.splitn(begins + 1, ',');
    let mut number = || parts.next().and_then(|p| p.trim().parse::<usize>().ok());
    let band = number();
    let kind = if word == "MNA" { Some(0) } else { number() };
    let channel = number();
    let rest = parts.next();
    let count = state.image.memory.len() / kenwood::ROW;
    let (Some(band), Some(kind), Some(channel)) = (band, kind, channel) else {
        return Some(kenwood::WHAT.into());
    };
    let Some(place) = old.meant(band, channel, count) else {
        return Some(kenwood::NO.into());
    };
    let at = place * kenwood::ROW;
    let row = state.image.bytes(at..at + kenwood::ROW).to_vec();
    let is_there = row[0] != 0;
    let (numbers, name) = row.split_at(kenwood::NAME);
    let (numbers, far) = kenwood::apart(kenwood::text(numbers));
    let name = kenwood::text(name);
    Some(match (word, kind, rest) {
        ("MR", 0, None) if is_there => format!("{line},{numbers}"),
        ("MR", 1, None) => match far {
            Some(far) if is_there => format!("{line},{far},0"),
            _ => kenwood::NO.into(),
        },
        ("MNA", _, None) if is_there => format!("{line},{name}"),
        ("MNA", _, Some(letters)) => {
            // A channel that is not there has no name either.
            if is_there {
                let new = kenwood::row("", letters);
                state.image.put(at + kenwood::NAME, &new[kenwood::NAME..]);
            }
            line.into()
        }
        ("MW", 0, new) => {
            let new = new.unwrap_or_default();
            let name = if new.is_empty() { "" } else { name };
            match take_row(state, at, &kenwood::row(new, name)) {
                Take::Keeps => line.into(),
                Take::Refuses => kenwood::NO.into(),
                Take::GoesSilent => return None,
            }
        }
        ("MW", 1, Some(far)) => {
            let far = far.split(',').next().unwrap_or_default();
            if is_there {
                let numbers = format!("{numbers}{}{far}", kenwood::APART);
                state.image.put(at, &kenwood::row(&numbers, name));
            }
            line.into()
        }
        _ => kenwood::NO.into(),
    })
}

/// A Baofeng UV-17, which has its blocks in an order of its own.
fn serve_mapped(
    mut stream: TcpStream,
    state: &Mutex<State>,
    how: &uv17::Map,
) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());
    let take = |count: usize, stream: &mut TcpStream| {
        let mut bytes = vec![0; count];
        stream.read_exact(&mut bytes).map(|()| bytes)
    };
    // Where its blocks are: some that are free between them, and the settings before the channels.
    let count = how.size as usize / uv17::BLOCK;
    let mut blocks = vec![165u8; count];
    for (place, block) in [4, 7, 8, 2, 10, 11, 5, 1, 13, 0].into_iter().zip(how.order) {
        blocks[place] = *block;
    }
    let in_file = |address: usize| {
        let block = blocks.get((address / uv17::BLOCK).wrapping_sub(1));
        let place = block.and_then(|b| how.order.iter().position(|o| o == b));
        place.map(|p| p * uv17::BLOCK + address % uv17::BLOCK)
    };
    let mut is_silent = false;
    loop {
        let first = take(1, &mut stream)?[0];
        if lock().fault == Some(Fault::Off) {
            continue;
        }
        let said: Vec<u8> = match first {
            b'P' | b'S' => {
                let word = [vec![first], take(6, &mut stream)?].concat();
                match &word[..] {
                    uv17::FIRST_WORD => {
                        is_silent = false;
                        [&[uv17::YES][..], &how.said[..]].concat()
                    }
                    b"PASSSTA" => b"P\0\0".to_vec(),
                    _ => vec![uv17::YES],
                }
            }
            0x56 => {
                let rest = take(4, &mut stream)?;
                match rest[3] {
                    0x0d => vec![0; 13],
                    _ => [&[0; uv17::HOW_MUCH_SAID - 4][..], &how.size.to_le_bytes()].concat(),
                }
            }
            0xff => {
                take(uv17::OPEN.len() - 1 + how.said.len(), &mut stream)?;
                vec![uv17::YES]
            }
            2 => vec![0; 8],
            uv17::YES => vec![uv17::YES],
            b'R' | b'W' => {
                let head = take(4, &mut stream)?;
                let address =
                    usize::from(head[0]) | usize::from(head[1]) << 8 | usize::from(head[2]) << 16;
                let count = usize::from(head[3]);
                let ask = [&[first][..], &head].concat();
                match (first, count) {
                    // The number of a block, also of one that is not kept.
                    (b'R', 1) => {
                        let block = blocks[address / uv17::BLOCK - 1];
                        [&ask[..], &[uv17::mark(block)]].concat()
                    }
                    (b'R', _) => {
                        let at = in_file(address).expect("only blocks that are kept are read");
                        let piece = lock().image.bytes(at..at + count).to_vec();
                        [ask, piece].concat()
                    }
                    _ => {
                        let row = take(count, &mut stream)?;
                        let at = in_file(address).expect("only blocks that are kept are written");
                        match take_row(&mut lock(), at, &row) {
                            Take::Keeps => vec![uv17::YES],
                            Take::Refuses => vec![0x15],
                            Take::GoesSilent => {
                                is_silent = true;
                                continue;
                            }
                        }
                    }
                }
            }
            _ => continue,
        };
        if !is_silent {
            stream.write_all(&said)?;
        }
    }
}

/// A Kenwood that is asked in lines of text.
fn serve_lines(
    mut stream: TcpStream,
    state: &Mutex<State>,
    how: &kenwood::Lines,
) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());
    let mut is_silent = false;
    let mut heard = Vec::new();
    loop {
        let mut byte = [0];
        stream.read_exact(&mut byte)?;
        if byte[0] != kenwood::END {
            heard.push(byte[0]);
            continue;
        }
        let line = String::from_utf8_lossy(&std::mem::take(&mut heard)).into_owned();
        if lock().fault == Some(Fault::Off) {
            continue;
        }
        let (word, rest) = line.split_once(' ').unwrap_or((&line, ""));
        is_silent &= word != "ID";
        if is_silent {
            continue;
        }
        if let Some(old) = how.old {
            let Some(answer) = old_line(&mut lock(), old, how.said, &line) else {
                is_silent = true;
                continue;
            };
            stream.write_all(&[answer.as_bytes(), &[kenwood::END]].concat())?;
            continue;
        }
        // The older ones say first whether they mean the channel or the frequency it sends on.
        let (word, rest) = match (word, rest.split_once(',')) {
            ("MR", Some(("0", rest))) => ("ME", rest),
            ("MW", Some(("0", rest))) if rest.contains(',') => ("ME", rest),
            ("MW", Some(("0", rest))) => ("erase", rest),
            ("MR", Some(("1", rest))) => ("far", rest),
            ("MW", Some(("1", rest))) => ("far", rest),
            ("MNA", _) => ("MN", rest),
            _ => (word, rest),
        };
        let said = line.split_once(' ').map_or("", |l| l.0);
        let (number, rest) = match rest.split_once(',') {
            Some((number, rest)) => (number, Some(rest)),
            None if word == "erase" => (rest, Some("")),
            None => (rest, None),
        };
        let word = if word == "erase" { "ME" } else { word };
        let at = number.parse::<usize>().unwrap_or(0) * kenwood::ROW;
        let name = at + kenwood::NAME..at + kenwood::ROW;
        let answer = match (word, rest) {
            ("ID", _) => format!("ID {}", how.said),
            ("AI", _) => line.clone(),
            ("ME" | "MN", None) => {
                let row = lock().image.bytes(at..at + kenwood::ROW).to_vec();
                let (numbers, name) = row.split_at(kenwood::NAME);
                let (numbers, _) = kenwood::apart(kenwood::text(numbers));
                let part = if word == "ME" {
                    numbers
                } else {
                    kenwood::text(name)
                };
                match (row[0], said) {
                    (0, _) => kenwood::NO.into(),
                    (_, "MR") => format!("MR 0,{number},{part}"),
                    _ => format!("{said} {number},{part}"),
                }
            }
            ("far", None) => {
                let row = lock().image.bytes(at..at + kenwood::NAME).to_vec();
                match kenwood::apart(kenwood::text(&row)).1 {
                    Some(far) => format!("MR 1,{number},{far},0"),
                    None => kenwood::NO.into(),
                }
            }
            ("far", Some(far)) => {
                let far = far.split(',').next().unwrap_or_default();
                let mut state = lock();
                let old = state.image.bytes(at..at + kenwood::ROW).to_vec();
                let (numbers, name) = old.split_at(kenwood::NAME);
                let (numbers, _) = kenwood::apart(kenwood::text(numbers));
                let numbers = format!("{numbers}{}{far}", kenwood::APART);
                if old[0] != 0 {
                    state
                        .image
                        .put(at, &kenwood::row(&numbers, kenwood::text(name)));
                }
                line.clone()
            }
            ("ME", Some(numbers)) => {
                let old = lock().image.bytes(name).to_vec();
                let old = if numbers.is_empty() {
                    ""
                } else {
                    kenwood::text(&old)
                };
                match take_row(&mut lock(), at, &kenwood::row(numbers, old)) {
                    Take::Keeps => line.clone(),
                    Take::Refuses => kenwood::NO.into(),
                    Take::GoesSilent => {
                        is_silent = true;
                        continue;
                    }
                }
            }
            ("MN", Some(letters)) => {
                let new = kenwood::row("", letters);
                let mut state = lock();
                // A channel that is not there has no name either.
                if state.image.bytes(at..at + 1) != [0] {
                    state.image.put(name.start, &new[kenwood::NAME..]);
                }
                line.clone()
            }
            _ => kenwood::WHAT.into(),
        };
        stream.write_all(&[answer.as_bytes(), &[kenwood::END]].concat())?;
    }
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
                let end = state.image.family().facts().size;
                let mut piece = state.image.bytes(at()..end.min(at() + count)).to_vec();
                piece.resize(count, 0xff);
                [&data[..4], &piece].concat()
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
fn serve_uv17pro(
    mut stream: TcpStream,
    state: &Mutex<State>,
    start: &uv17pro::Start,
) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());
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
                } else if start.hello.iter().any(|h| word == h[..]) {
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

/// A TH-UV88.
fn serve_uv88(mut stream: TcpStream, state: &Mutex<State>, word: &[u8; 4]) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());
    let (mut is_known, mut does) = (false, None);
    if word == uv88::CODED {
        return serve_coded(stream, state, word);
    }
    loop {
        let mut head = [0; 5];
        stream.read_exact(&mut head)?;
        assert_eq!(head[..4], uv88::ASKS[..], "a frame");
        let mut take = |count: usize| {
            let mut bytes = vec![0; count];
            stream.read_exact(&mut bytes).map(|()| bytes)
        };
        let block = lock().image.family().facts().block;
        let bytes = take(match head[4] {
            uv88::GIVE => 7,
            uv88::PIECE => 8 + block,
            _ => 5,
        })?;
        assert_eq!(bytes.last(), Some(&uv88::END));
        if lock().fault == Some(Fault::Off) {
            continue;
        }
        let agrees = [&uv88::SAYS[..], &[uv88::AGREES, 0, uv88::END]].concat();
        let at = || usize::from(bytes[2]) << 8 | usize::from(bytes[3]);
        let is_mine = bytes.starts_with(word);
        match head[4] {
            uv88::WHO if is_mine && does.is_none() => {
                is_known = true;
                stream.write_all(lock().image.ident())?;
            }
            to @ (uv88::READS | uv88::WRITES) if is_mine && is_known => {
                (is_known, does) = (false, Some(to));
                stream.write_all(&agrees)?;
            }
            uv88::STOPS => (is_known, does) = (false, None),
            uv88::GIVE if does == Some(uv88::READS) => {
                let piece = lock()
                    .image
                    .bytes(at()..at() + usize::from(bytes[5]))
                    .to_vec();
                let said = [&bytes[..6], &piece].concat();
                let sum = [uv88::check(&said), uv88::END];
                stream.write_all(&[&uv88::SAYS[..], &[uv88::PIECE], &said, &sum].concat())?;
            }
            uv88::PIECE if does == Some(uv88::WRITES) => {
                assert_eq!(program::sum(&bytes[..7 + block]), 0);
                let taken = take_row(&mut lock(), at(), &bytes[6..6 + block]);
                match taken {
                    Take::Keeps => stream.write_all(&agrees)?,
                    Take::Refuses => stream.write_all(&[0xfe; 7])?,
                    Take::GoesSilent => (is_known, does) = (false, None),
                }
            }
            _ => {}
        }
    }
}

/// A Retevis RA89R, which says the same with every byte moved.
fn serve_coded(mut stream: TcpStream, state: &Mutex<State>, word: &[u8; 4]) -> std::io::Result<()> {
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());
    let (mut is_known, mut does) = (false, None);
    let answer = |about: u8, said: &[u8]| {
        [&uv88::SAYS[..], &[about], &uv88::coded(said), &[uv88::END]].concat()
    };
    loop {
        let mut frame = Vec::new();
        while frame.last() != Some(&uv88::END) {
            let mut byte = [0];
            stream.read_exact(&mut byte)?;
            frame.push(byte[0]);
        }
        assert_eq!(frame[..4], uv88::ASKS[..], "a frame");
        let about = frame[4];
        let said = uv88::plain(&frame[5..frame.len() - 1]);
        if lock().fault == Some(Fault::Off) {
            continue;
        }
        let at = || usize::from(said[2]) << 8 | usize::from(said[3]);
        let count = || usize::from(said[4]) << 8 | usize::from(said[5]);
        match about {
            uv88::WHO if said.starts_with(word) && does.is_none() => {
                is_known = true;
                stream.write_all(lock().image.ident())?;
            }
            to @ (uv88::READS | uv88::WRITES) if is_known => {
                (is_known, does) = (false, Some(to));
                stream.write_all(&answer(uv88::AGREES, &[0, 0]))?;
            }
            uv88::STOPS => (is_known, does) = (false, None),
            uv88::GIVE if does == Some(uv88::READS) => {
                let piece = lock().image.bytes(at()..at() + count()).to_vec();
                let mut all = [&said[..6], &piece].concat();
                all.push(uv88::check(&all));
                stream.write_all(&answer(uv88::PIECE, &all))?;
            }
            uv88::PIECE if does == Some(uv88::WRITES) => {
                assert_eq!(program::sum(&said), 0);
                let taken = take_row(&mut lock(), at(), &said[6..6 + count()]);
                match taken {
                    Take::Keeps => stream.write_all(&answer(uv88::AGREES, &[0, 0]))?,
                    Take::Refuses => stream.write_all(&answer(uv88::AGREES, &[1, 0]))?,
                    Take::GoesSilent => (is_known, does) = (false, None),
                }
            }
            _ => {}
        }
    }
}

/// A 5RH Pro.
fn serve_seeded(mut stream: TcpStream, state: &Mutex<State>) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());
    let take = |count: usize, seed: u8, stream: &mut TcpStream| {
        let mut bytes = vec![0; count];
        stream.read_exact(&mut bytes)?;
        std::io::Result::Ok(rh5pro::mixed(&bytes, seed))
    };
    loop {
        // Whatever it hears, the first word makes it begin anew.
        let mut heard = Vec::new();
        while !heard.ends_with(&rh5pro::ANNOUNCE) {
            heard.extend(take(1, 0, &mut stream)?);
        }
        if lock().fault == Some(Fault::Off) {
            continue;
        }
        stream.write_all(&[rh5pro::YES])?;
        let sync = take(8, 0, &mut stream)?;
        let seed = sync[7];
        let yes = [rh5pro::YES ^ seed];
        if rh5pro::mixed(&sync[..7], seed) != rh5pro::SYNC {
            stream.write_all(b"N")?;
            continue;
        }
        stream.write_all(&yes)?;
        if take(8, seed, &mut stream)? != [0xff; 8] {
            continue;
        }
        stream.write_all(&yes)?;
        if take(rh5pro::WHO.len(), seed, &mut stream)? != rh5pro::WHO {
            continue;
        }
        let ident = lock().image.ident().to_vec();
        stream.write_all(&rh5pro::mixed(&ident, seed))?;
        let does = take(1, seed, &mut stream)?[0];
        if ![rh5pro::READS, rh5pro::WRITES].contains(&does) {
            continue;
        }
        stream.write_all(&yes)?;
        loop {
            let head = take(4, seed, &mut stream)?;
            let at = usize::from(head[1]) << 8 | usize::from(head[2]);
            let block = lock().image.family().facts().block;
            if head == rh5pro::END {
                stream.write_all(&yes)?;
                break;
            } else if head[0] == rh5pro::READS && does == rh5pro::READS {
                let piece = lock().image.bytes(at..at + block).to_vec();
                stream.write_all(&[&head[..], &rh5pro::mixed(&piece, seed)].concat())?;
            } else if head[0] == rh5pro::WRITES && does == rh5pro::WRITES {
                let row = take(block, seed, &mut stream)?;
                let taken = take_row(&mut lock(), at, &row);
                match taken {
                    Take::Keeps => stream.write_all(&yes)?,
                    Take::Refuses => stream.write_all(b"N")?,
                    Take::GoesSilent => break,
                }
            } else {
                break;
            }
        }
    }
}

/// A Yaesu on a cable with one wire, which gives back everything that is said.
fn serve_echoed(mut stream: TcpStream, state: &Mutex<State>, echoes: bool) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());
    let mut is_open = false;
    let mut heard = Vec::new();
    let opens: &[&[u8]] = match &lock().image.family().facts().speech {
        Speech::Plain(names) => at5888::opens(names),
        _ => &[&ft4::OPEN[..]],
    };
    loop {
        let mut byte = [0];
        stream.read_exact(&mut byte)?;
        if echoes {
            stream.write_all(&byte)?;
        }
        heard.push(byte[0]);
        if lock().fault == Some(Fault::Off) {
            heard.clear();
            continue;
        }
        if heard.ends_with(ft4::END) && heard.len() == ft4::END.len() {
            is_open = false;
            stream.write_all(&[ft4::YES])?;
        } else if !is_open && opens.iter().any(|word| heard.ends_with(word)) {
            is_open = true;
            stream.write_all(&[&ft4::OPENED[..], &[ft4::YES]].concat())?;
        } else if !is_open {
            continue;
        } else if heard == [ft4::WHO] {
            let ident = lock().image.ident().to_vec();
            stream.write_all(&[&ident[..], &[ft4::YES]].concat())?;
        } else if heard[0] == ft4::READS && heard.len() == 4 {
            let at = usize::from(heard[1]) << 8 | usize::from(heard[2]);
            let count = usize::from(heard[3]);
            let size = lock().image.family().facts().size;
            // Behind the memory there is more, which nobody keeps.
            let piece = match at + count <= size {
                true => lock().image.bytes(at..at + count).to_vec(),
                false => vec![0; count],
            };
            let body = [&heard[1..], &piece[..]].concat();
            let answer = [&[ft4::WRITES], &body[..], &[ft4::sum(&body), ft4::YES]].concat();
            stream.write_all(&answer)?;
        } else if heard[0] == ft4::WRITES
            && heard.len() > 4
            && heard.len() == usize::from(heard[3]) + 6
        {
            let at = usize::from(heard[1]) << 8 | usize::from(heard[2]);
            let (body, check) = heard[1..].split_at(heard.len() - 3);
            let taken = match ft4::sum(body) == check[0] {
                true => take_row(&mut lock(), at, &body[3..]),
                false => Take::Refuses,
            };
            match taken {
                Take::Keeps => stream.write_all(&[ft4::YES])?,
                Take::Refuses => stream.write_all(b"N")?,
                Take::GoesSilent => is_open = false,
            }
        } else if [ft4::READS, ft4::WRITES, ft4::END[0]].contains(&heard[0]) {
            continue;
        }
        heard.clear();
    }
}

/// A TYT for the car, which says yes with a letter.
fn serve_tyt(
    mut stream: TcpStream,
    state: &Mutex<State>,
    how: &th9800::Tyt,
) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());
    // Shut, asked to open, asked what it is, open.
    let mut step = 0;
    let mut heard = Vec::new();
    loop {
        let mut byte = [0];
        stream.read_exact(&mut byte)?;
        heard.push(byte[0]);
        if lock().fault == Some(Fault::Off) {
            heard.clear();
            continue;
        }
        if step < 3 {
            if step == 0 && heard.ends_with(how.open) {
                stream.write_all(&[th9800::YES])?;
                step = 1;
            } else if step == 1 && heard == how.who {
                let ident = lock().image.bytes(0..th9800::IDENT).to_vec();
                stream.write_all(&ident)?;
                step = 2;
            } else if step == 2 && heard == [th9800::YES] {
                stream.write_all(&[th9800::YES])?;
                step = 3;
            } else {
                continue;
            }
            heard.clear();
            continue;
        }
        let at = |heard: &[u8]| {
            let address = usize::from(heard[1]) << 8 | usize::from(heard[2]);
            address.saturating_sub(th9800::SHIFT)
        };
        if heard == [th9800::YES] {
            stream.write_all(&[th9800::YES])?;
        } else if heard == th9800::END_READ {
            step = 0;
        } else if heard == th9800::END_WRITE {
            stream.write_all(&[0; 3])?;
            step = 0;
        } else if heard[0] == th9800::READS && heard.len() == 4 {
            let count = usize::from(heard[3]);
            let piece = lock().image.bytes(at(&heard)..at(&heard) + count).to_vec();
            stream.write_all(&[&[th9800::WRITES][..], &heard[1..], &piece].concat())?;
        } else if heard[0] == th9800::WRITES
            && heard.len() > 4
            && heard.len() == usize::from(heard[3]) + 4
        {
            match take_row(&mut lock(), at(&heard), &heard[4..]) {
                Take::Keeps => stream.write_all(&[th9800::YES])?,
                Take::Refuses => stream.write_all(b"N")?,
                Take::GoesSilent => step = 0,
            }
        } else if [th9800::READS, th9800::WRITES, th9800::END_READ[0]].contains(&heard[0]) {
            continue;
        }
        heard.clear();
    }
}

/// A Leixen, which is asked in frames.
fn serve_leixen(
    mut stream: TcpStream,
    state: &Mutex<State>,
    hello: &leixen::Hello,
) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());
    let mut is_open = false;
    // What it says to the yes that follows a row.
    let mut taken = None;
    loop {
        let mut head = [0; 2];
        stream.read_exact(&mut head)?;
        let mut rest = vec![0; usize::from(head[1]) + 1];
        stream.read_exact(&mut rest)?;
        rest.pop();
        if lock().fault == Some(Fault::Off) {
            continue;
        }
        let at = || usize::from(rest[0]) << 8 | usize::from(rest[1]);
        match head[0] {
            leixen::HELLO if rest == hello.word => {
                is_open = true;
                taken = None;
                stream.write_all(&leixen::frame(leixen::YES, hello.says))?;
            }
            _ if !is_open => {}
            leixen::YES => match taken.take() {
                Some(Take::Refuses) => stream.write_all(&leixen::frame(leixen::NO, &[]))?,
                Some(Take::GoesSilent) => is_open = false,
                _ => stream.write_all(&leixen::frame(leixen::YES, &[]))?,
            },
            leixen::READS => {
                let piece = lock()
                    .image
                    .bytes(at()..at() + usize::from(rest[2]))
                    .to_vec();
                let body = [&rest[..2], &piece[..]].concat();
                stream.write_all(&leixen::frame(leixen::WRITES, &body))?;
            }
            leixen::WRITES => taken = Some(take_row(&mut lock(), at(), &rest[2..])),
            leixen::END => {
                is_open = false;
                stream.write_all(&[0; 8])?;
            }
            _ => {}
        }
    }
}

/// A Weierwei VEV-V6, which has gaps between the pages of its memory.
fn serve_paged(mut stream: TcpStream, state: &Mutex<State>) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());
    let mut is_open = false;
    loop {
        let mut first = [0];
        stream.read_exact(&mut first)?;
        let mut rest = match first[0] {
            b'F' => vec![0; v6::HELLO.len() - 1],
            _ => vec![0; 3],
        };
        stream.read_exact(&mut rest)?;
        let is_off = lock().fault == Some(Fault::Off);
        let at = v6::here(usize::from(rest[1]) << 8 | usize::from(rest[2]));
        let count = usize::from(rest[0]);
        match first[0] {
            b'F' if [&first[..], &rest[..]].concat() == v6::HELLO => {
                is_open = !is_off;
                if is_open {
                    stream.write_all(&[0x50; v6::SAYS])?;
                }
            }
            b'D' => is_open = false,
            v6::READS if is_open && !is_off => {
                let Some(at) = at else { continue };
                let piece = lock().image.bytes(at..at + count).to_vec();
                stream.write_all(&[&[v6::YES][..], &piece[..]].concat())?;
            }
            v6::WRITES => {
                let mut row = vec![0; count];
                stream.read_exact(&mut row)?;
                let Some(at) = at.filter(|_| is_open && !is_off) else {
                    continue;
                };
                match take_row(&mut lock(), at, &row) {
                    Take::Keeps => stream.write_all(&[v6::YES])?,
                    Take::Refuses => stream.write_all(&[0x15])?,
                    Take::GoesSilent => is_open = false,
                }
            }
            _ => {}
        }
    }
}

/// A Retevis HA1UV or HA2, which gives and takes one part of its memory after the other.
fn serve_parted(
    mut stream: TcpStream,
    state: &Mutex<State>,
    kind: &ha1::Kind,
) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());
    let mut is_open = false;
    loop {
        let mut said = vec![0; ha1::BEGINS.len() + 2];
        stream.read_exact(&mut said)?;
        let rest = ha1::follows([said[said.len() - 2], said[said.len() - 1]]);
        said.resize(said.len() + rest, 0);
        stream.read_exact(&mut said[ha1::BEGINS.len() + 2..])?;
        if !ha1::is_whole(&said) || lock().fault == Some(Fault::Off) {
            continue;
        }
        let (number, does) = (said[14], said[15]);
        let which = usize::from(said[16]) | usize::from(said[17]) << 8;
        let brings = &said[ha1::HEAD..said.len() - 3];
        let part = kind.parts.iter().find(|p| p.number == number);
        let answer = match (number, does, part) {
            (ha1::HELLO, _, _) => {
                is_open = true;
                let mut name = kind.said.to_vec();
                name.resize(ha1::NAME_SENT, 0);
                ha1::packet(ha1::HELLO, ha1::YES, 0, 1, &name)
            }
            (ha1::LEAVES, ..) => {
                is_open = false;
                continue;
            }
            (_, ha1::READS, Some(part)) if is_open => {
                let wanted = usize::from(brings[0]) | usize::from(brings[1]) << 8;
                let state = lock();
                let has = state.image.bytes(part.place.clone());
                let packets: Vec<&[u8]> = has.chunks(ha1::PACKET).collect();
                let Some(packet) = packets.get(wanted) else {
                    continue;
                };
                ha1::packet(number, ha1::READS, wanted, packets.len(), packet)
            }
            (_, ha1::WRITES, Some(part)) if is_open && part.is_written => {
                let at = part.place.start + which * ha1::PACKET;
                match take_row(&mut lock(), at, brings) {
                    Take::Keeps => ha1::packet(number, ha1::YES, which, 1, &[]),
                    Take::Refuses => ha1::packet(0xee, ha1::YES, which, 1, &[]),
                    Take::GoesSilent => {
                        is_open = false;
                        continue;
                    }
                }
            }
            _ => continue,
        };
        stream.write_all(&answer)?;
    }
}

/// A TYT UVL-15W, which is opened to be read or to be written.
fn serve_shifted(mut stream: TcpStream, state: &Mutex<State>) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());
    let (mut reads, mut writes, mut is_silent) = (false, false, false);
    loop {
        let mut byte = [0];
        let mut frame = Vec::new();
        while byte[0] != uvl15w::ENDS {
            stream.read_exact(&mut byte)?;
            frame.push(byte[0]);
        }
        let begins = frame.iter().position(|b| *b != 0xfe).unwrap_or(0);
        let frame = &frame[begins..frame.len() - 1];
        if lock().fault == Some(Fault::Off) {
            continue;
        }
        let said = frame.strip_prefix(&uvl15w::BEGINS[2..]);
        let said = said.and_then(|f| f.split_first());
        let Some((kind, brought)) = said.and_then(|(k, rest)| Some((*k, uvl15w::brought(rest)?)))
        else {
            stream.write_all(&uvl15w::answer(uvl15w::WRONG, b"Lrc Error"))?;
            continue;
        };
        if kind == uvl15w::ASKS {
            is_silent = false;
        }
        if is_silent {
            continue;
        }
        let place = |head: &[u8]| {
            let at = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
            let count = usize::from(head[4]) << 8 | usize::from(head[5]);
            (at - uvl15w::FIRST, count)
        };
        let answer = match kind {
            uvl15w::ASKS => {
                let mut says = uvl15w::NAME.to_vec();
                says.resize(12, 0);
                says.extend(b"V3.09.21");
                uvl15w::answer(uvl15w::SAYS, &says)
            }
            uvl15w::READING => {
                (reads, writes) = (true, false);
                uvl15w::answer(kind, uvl15w::READS)
            }
            uvl15w::WRITING => {
                (reads, writes) = (false, true);
                uvl15w::answer(kind, uvl15w::WRITES)
            }
            uvl15w::DONE => {
                (reads, writes) = (false, false);
                uvl15w::answer(kind, b"OK")
            }
            uvl15w::WANTS if reads => {
                let (at, count) = place(&brought);
                let piece = lock().image.bytes(at..at + count).to_vec();
                uvl15w::answer(uvl15w::BRINGS, &[&brought[..6], &piece[..]].concat())
            }
            uvl15w::BRINGS if writes => {
                let (at, _) = place(&brought);
                match take_row(&mut lock(), at, &brought[6..]) {
                    Take::Keeps => uvl15w::answer(kind, &[uvl15w::TOOK, &brought[..6]].concat()),
                    Take::Refuses => uvl15w::answer(uvl15w::WRONG, b"Write Error"),
                    Take::GoesSilent => {
                        is_silent = true;
                        continue;
                    }
                }
            }
            _ => uvl15w::answer(uvl15w::WRONG, b"Not Ready"),
        };
        stream.write_all(&answer)?;
    }
}

/// A KSUN M6, which must be told before it takes rows.
fn serve_summed(mut stream: TcpStream, state: &Mutex<State>) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());
    let mut takes = false;
    loop {
        let mut said = vec![0; 1];
        stream.read_exact(&mut said)?;
        let more = match said[0] {
            m6::WRITES => 2 + m6::PIECE + 1,
            m6::READS => 3,
            _ => 4,
        };
        said.resize(1 + more, 0);
        stream.read_exact(&mut said[1..])?;
        let sum = said.pop();
        if lock().fault == Some(Fault::Off) || m6::summed(&said).last() != sum.as_ref() {
            continue;
        }
        let at = || (usize::from(said[1]) << 8 | usize::from(said[2])).checked_sub(m6::FIRST);
        match said[0] {
            _ if said == m6::TAKE => {
                takes = true;
                stream.write_all(&[m6::YES])?;
            }
            _ if said == m6::LEAVE => takes = false,
            // While it takes rows it gives none.
            m6::READS if !takes => {
                let Some(at) = at() else { continue };
                let piece = lock().image.bytes(at..at + m6::PIECE).to_vec();
                stream.write_all(&m6::summed(&[&said[..], &piece[..]].concat()))?;
            }
            m6::WRITES if takes => {
                let Some(at) = at() else { continue };
                match take_row(&mut lock(), at, &said[3..]) {
                    Take::Keeps => stream.write_all(&[m6::YES])?,
                    Take::Refuses => stream.write_all(&[0x15])?,
                    Take::GoesSilent => takes = false,
                }
            }
            _ => {}
        }
    }
}

/// A Zastone ZT-D9000, which wants to be asked for its bands first.
fn serve_bracketed(mut stream: TcpStream, state: &Mutex<State>) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());
    // How far the beginning went: nothing, the first word, the bands.
    let mut step = 0;
    loop {
        let mut head = [0; 4];
        stream.read_exact(&mut head)?;
        let mut rest = match head {
            d9000::READS | d9000::WRITES => vec![0; 3],
            _ => Vec::new(),
        };
        stream.read_exact(&mut rest)?;
        if head == d9000::WRITES {
            rest.resize(3 + usize::from(rest[2]) + 1, 0);
            stream.read_exact(&mut rest[3..])?;
        }
        let mut last = [0];
        stream.read_exact(&mut last)?;
        if lock().fault == Some(Fault::Off) || last[0] != d9000::LAST {
            continue;
        }
        let at = match rest[..] {
            [high, low, ..] => usize::from(high) << 8 | usize::from(low),
            _ => 0,
        };
        match head {
            d9000::HELLO => {
                step = 1;
                stream.write_all(&d9000::YES)?;
            }
            d9000::BAND if step >= 1 => {
                step = 2;
                let mut says = d9000::BAND_IS.to_vec();
                says.resize(d9000::BAND_SAYS, 0);
                stream.write_all(&says)?;
            }
            d9000::END => {
                step = 0;
                stream.write_all(&d9000::YES)?;
            }
            d9000::READS if step == 2 => {
                let piece = lock().image.bytes(at..at + usize::from(rest[2])).to_vec();
                stream.write_all(&d9000::brings(at, &piece))?;
            }
            d9000::WRITES if step == 2 => {
                let sum = rest.pop();
                if sum != Some(d9000::sum(&rest)) {
                    stream.write_all(&d9000::NO)?;
                    continue;
                }
                match take_row(&mut lock(), at, &rest[3..]) {
                    Take::Keeps => stream.write_all(&d9000::YES)?,
                    Take::Refuses => stream.write_all(&d9000::NO)?,
                    Take::GoesSilent => step = 0,
                }
            }
            _ => {}
        }
    }
}

/// A Luiton, which gives what is asked for with nothing around it.
fn serve_luiton(mut stream: TcpStream, state: &Mutex<State>) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());
    let mut is_open = false;
    loop {
        let mut word = [0; 4];
        stream.read_exact(&mut word)?;
        let mut rest = [0; 4];
        if &word != lt725::END {
            stream.read_exact(&mut rest)?;
        }
        let at = usize::from(rest[0]) << 8 | usize::from(rest[1]);
        let count = usize::from(rest[2]) << 8 | usize::from(rest[3]);
        let is_off = lock().fault == Some(Fault::Off);
        match &word {
            lt725::END => is_open = false,
            _ if [&word[..], &rest[..]].concat() == lt725::HELLO => {
                is_open = !is_off;
                if is_open {
                    stream.write_all(&[lt725::YES])?;
                }
            }
            lt725::READS if is_open && !is_off => {
                let piece = lock().image.bytes(at..at + count).to_vec();
                stream.write_all(&piece)?;
            }
            lt725::WRITES => {
                let mut row = vec![0; count];
                stream.read_exact(&mut row)?;
                if !is_open || is_off {
                    continue;
                }
                match take_row(&mut lock(), at, &row) {
                    Take::Keeps => stream.write_all(&[lt725::YES])?,
                    Take::Refuses => stream.write_all(&[0x15])?,
                    Take::GoesSilent => is_open = false,
                }
            }
            _ => {}
        }
    }
}

/// A Kenwood TH-D74, which is told in a line of text to be programmed and then gives and takes blocks.
fn serve_programmed(
    mut stream: TcpStream,
    state: &Mutex<State>,
    name: &str,
) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());
    let mut is_open = false;
    let mut heard = Vec::new();
    loop {
        let mut byte = [0];
        stream.read_exact(&mut byte)?;
        let is_off = lock().fault == Some(Fault::Off);
        if !is_open {
            if byte[0] != thd74::LINE {
                heard.push(byte[0]);
                continue;
            }
            let line = String::from_utf8_lossy(&std::mem::take(&mut heard)).into_owned();
            if is_off {
                continue;
            }
            let answer = match line.as_str() {
                "ID" => format!("ID {name}"),
                thd74::PROGRAM => {
                    is_open = true;
                    thd74::PROGRAMMED.into()
                }
                _ => "?".into(),
            };
            stream.write_all(&[answer.as_bytes(), &[thd74::LINE]].concat())?;
            continue;
        }
        if byte[0] == thd74::END {
            is_open = false;
            continue;
        }
        let mut rest = [0; 4];
        stream.read_exact(&mut rest)?;
        let at = (usize::from(rest[0]) << 8 | usize::from(rest[1])) * thd74::BLOCK;
        match byte[0] {
            thd74::READS if !is_off => {
                let piece = lock().image.bytes(at..at + thd74::BLOCK).to_vec();
                let head = [thd74::WRITES, rest[0], rest[1], 0, 0];
                stream.write_all(&[&head[..], &piece].concat())?;
                stream.read_exact(&mut byte)?;
                stream.write_all(&[thd74::YES])?;
            }
            thd74::WRITES => {
                let mut row = vec![0; thd74::BLOCK];
                stream.read_exact(&mut row)?;
                if is_off {
                    continue;
                }
                match take_row(&mut lock(), at, &row) {
                    Take::Keeps => stream.write_all(&[thd74::YES])?,
                    Take::Refuses => stream.write_all(&[0x15])?,
                    Take::GoesSilent => is_open = false,
                }
            }
            _ => {}
        }
    }
}

/// A Kenwood TH-K20, which turns every byte with a key once it was answered.
fn serve_keyed(mut stream: TcpStream, state: &Mutex<State>) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());
    let key = thk20::KEY;
    let mut said = [0x20; thk20::SAID];
    said[28..40].copy_from_slice(b"TH-K20A 1.00");
    let mut is_open = false;
    let mut heard = Vec::new();
    loop {
        let mut byte = [0];
        stream.read_exact(&mut byte)?;
        let is_off = lock().fault == Some(Fault::Off);
        if !is_open {
            heard.push(byte[0]);
            if !heard.ends_with(thk20::HELLO) {
                continue;
            }
            heard.clear();
            if is_off {
                continue;
            }
            stream.write_all(&[thk20::HEARD, thk20::YES])?;
            let mut answer = [0; 3];
            stream.read_exact(&mut answer[..1])?;
            if answer[0] != thk20::WHO {
                continue;
            }
            stream.write_all(&said)?;
            stream.read_exact(&mut answer[1..])?;
            if answer[1] == thk20::answer(&said) && answer[2] == thk20::YES {
                is_open = true;
                stream.write_all(&[thk20::YES])?;
            }
            continue;
        }
        if byte[0] ^ key == thk20::END {
            is_open = false;
            stream.write_all(&[thk20::YES ^ key])?;
            continue;
        }
        let mut rest = [0; 3];
        stream.read_exact(&mut rest)?;
        let rest = rest.map(|b| b ^ key);
        let at = usize::from(rest[0]) << 8 | usize::from(rest[1]);
        let count = usize::from(rest[2]);
        let turned = |bytes: &[u8]| bytes.iter().map(|b| b ^ key).collect::<Vec<u8>>();
        match byte[0] ^ key {
            thk20::READS if !is_off => {
                let piece = lock().image.bytes(at..at + count).to_vec();
                stream.write_all(&turned(&[&[thk20::GIVES][..], &piece].concat()))?;
                stream.read_exact(&mut byte)?;
                stream.write_all(&[thk20::YES ^ key])?;
            }
            thk20::GIVES => {
                let mut row = vec![0; count];
                stream.read_exact(&mut row)?;
                if is_off {
                    continue;
                }
                match take_row(&mut lock(), at, &turned(&row)) {
                    Take::Keeps => stream.write_all(&[thk20::YES ^ key])?,
                    Take::Refuses => stream.write_all(&[0x15 ^ key])?,
                    Take::GoesSilent => is_open = false,
                }
            }
            _ => {}
        }
    }
}

/// An Alinco DR-735T, which gives and takes one channel in a line of text.
fn serve_rowwise(mut stream: TcpStream, state: &Mutex<State>) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());
    let mut is_open = false;
    let mut heard = Vec::new();
    loop {
        let mut byte = [0];
        stream.read_exact(&mut byte)?;
        heard.push(byte[0]);
        if !heard.ends_with(dr735::LINE) {
            continue;
        }
        heard.truncate(heard.len() - dr735::LINE.len());
        let line = String::from_utf8_lossy(&std::mem::take(&mut heard)).into_owned();
        if lock().fault == Some(Fault::Off) {
            continue;
        }
        let asked = line.strip_prefix(dr735::ASK).filter(|a| a.len() > 4);
        let answer = match (line.as_str(), asked) {
            (dr735::WHO, _) => dr735::SAID.to_vec(),
            (dr735::OPEN, _) => {
                is_open = true;
                dr735::OK.to_vec()
            }
            (dr735::END, _) => {
                is_open = false;
                dr735::OK.to_vec()
            }
            (_, Some(asked)) => {
                let (place, rest) = asked.split_at(4);
                let at = usize::from_str_radix(place, 16).unwrap_or(0);
                match rest.split_at(1) {
                    ("R", "") => {
                        let row = lock().image.bytes(at..at + dr735::ROW).to_vec();
                        row.iter()
                            .map(|b| format!("{b:02X}"))
                            .collect::<String>()
                            .into_bytes()
                    }
                    ("W", digits) if is_open => {
                        let Some(row) = alinco::bytes_of(digits.as_bytes()) else {
                            continue;
                        };
                        match take_row(&mut lock(), at, &row) {
                            Take::Keeps => dr735::OK.to_vec(),
                            Take::Refuses => b"NG".to_vec(),
                            Take::GoesSilent => continue,
                        }
                    }
                    _ => b"NG".to_vec(),
                }
            }
            _ => continue,
        };
        stream.write_all(&[&answer[..], dr735::LINE].concat())?;
    }
}

/// A Quansheng TK11, with the messages of the UV-K5 and other numbers in them.
fn serve_wide(mut stream: TcpStream, state: &Mutex<State>) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let mut is_greeted = false;
    loop {
        let mut head = [0; 4];
        stream.read_exact(&mut head)?;
        let size = usize::from(head[2]) | usize::from(head[3]) << 8;
        let mut inner = vec![0; size + 4];
        stream.read_exact(&mut inner)?;
        inner.truncate(size);
        uvk5::mix(&mut inner);
        let number = u16::from_le_bytes([inner[0], inner[1]]);
        let data = inner.split_off(4);
        let mut state = state.lock().unwrap_or_else(|e| e.into_inner());
        if state.fault == Some(Fault::Off) {
            continue;
        }
        let place = || {
            let at = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
            let count = usize::from(data[4]) | usize::from(data[5]) << 8;
            ((at - tk11::BASE) as usize, count)
        };
        let answer = match number {
            tk11::HELLO => {
                is_greeted = true;
                let mut answer = [state.image.ident(), &[0; 16]].concat();
                answer.truncate(16);
                answer.resize(52, 0);
                answer
            }
            tk11::RESTART => {
                state.restarts += 1;
                is_greeted = false;
                continue;
            }
            _ if !is_greeted || data.get(8..12) != Some(&tk11::TIME.to_le_bytes()[..]) => continue,
            tk11::READ => {
                let (at, count) = place();
                let piece = state.image.bytes(at..at + count).to_vec();
                [&data[..tk11::BEFORE], &piece].concat()
            }
            tk11::WRITE => {
                let (at, count) = place();
                assert_eq!(data.len(), 12 + count);
                match take_row(&mut state, at, &data[12..]) {
                    Take::Keeps => data[..4].to_vec(),
                    Take::Refuses | Take::GoesSilent => {
                        is_greeted = false;
                        continue;
                    }
                }
            }
            _ => continue,
        };
        drop(state);
        stream.write_all(&uvk5::wrap(number + 1, &answer))?;
    }
}

/// A BridgeCom BCM-220, which is opened for reading or for writing and starts anew in between.
fn serve_either(mut stream: TcpStream, state: &Mutex<State>) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());
    let take = |count: usize, stream: &mut TcpStream| {
        let mut bytes = vec![0; count];
        stream.read_exact(&mut bytes).map(|()| bytes)
    };
    let sum = |bytes: &[u8]| bytes.iter().fold(0u8, |sum, b| sum.wrapping_add(*b));
    // What it is open for, and the block that was named.
    let mut mode = None;
    let mut knocks = 0;
    let mut at = 0;
    loop {
        let first = take(1, &mut stream)?[0];
        if lock().fault == Some(Fault::Off) {
            continue;
        }
        match (mode, first) {
            (None, bcm220::YES) => knocks += 1,
            (None, bcm220::READS | bcm220::WRITES) if knocks >= 2 => {
                assert_eq!(take(1, &mut stream)?[0], bcm220::YES);
                mode = Some(first);
                knocks = 0;
                stream.write_all(&[bcm220::OPENED])?;
            }
            (Some(_), bcm220::RESET) => {
                mode = None;
                stream.write_all(&[bcm220::CLOSED])?;
            }
            (Some(word), bcm220::PLACE) => {
                let place = take(2, &mut stream)?;
                at = (usize::from(place[0]) | usize::from(place[1]) << 8) * bcm220::BLOCK;
                stream.write_all(&[bcm220::YES])?;
                if word == bcm220::WRITES {
                    let block = take(bcm220::BLOCK + 1, &mut stream)?;
                    assert_eq!(sum(&block), 0);
                    match take_row(&mut lock(), at, &block[..bcm220::BLOCK]) {
                        Take::Keeps => stream.write_all(&[bcm220::YES])?,
                        Take::Refuses => stream.write_all(&[0x15])?,
                        Take::GoesSilent => mode = None,
                    }
                }
            }
            (Some(bcm220::READS), bcm220::YES) => {
                let mut block = lock().image.bytes(at..at + bcm220::BLOCK).to_vec();
                block.push(sum(&block));
                stream.write_all(&block)?;
            }
            _ => {}
        }
    }
}

/// A Baojie BJ-9900, which has no first word and keeps its parts in another order than the files do.
fn serve_unasked(mut stream: TcpStream, state: &Mutex<State>) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());
    loop {
        let mut word = [0; 4];
        stream.read_exact(&mut word)?;
        let mut rest = [0; 4];
        stream.read_exact(&mut rest)?;
        let at = usize::from(rest[0]) << 8 | usize::from(rest[1]);
        let count = usize::from(rest[2]) << 8 | usize::from(rest[3]);
        let is_off = lock().fault == Some(Fault::Off);
        match &word {
            lt725::READS if !is_off => {
                if let Some(place) = bj9900::kept(at) {
                    let piece = lock().image.bytes(place..place + count).to_vec();
                    stream.write_all(&piece)?;
                }
            }
            lt725::WRITES => {
                let mut row = vec![0; count];
                stream.read_exact(&mut row)?;
                let Some(place) = bj9900::kept(at).filter(|_| !is_off) else {
                    continue;
                };
                match take_row(&mut lock(), place, &row) {
                    Take::Keeps => stream.write_all(&[lt725::YES])?,
                    Take::Refuses => stream.write_all(&[0x15])?,
                    Take::GoesSilent => {}
                }
            }
            _ => {}
        }
    }
}

/// An Alinco, which is asked in lines of text and says nothing to what is written.
fn serve_asked(
    mut stream: TcpStream,
    state: &Mutex<State>,
    how: &alinco::Asked,
) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());
    let mut is_open = false;
    let digits = if how.is_long { 5 } else { 4 };
    let mut line = Vec::new();
    loop {
        let mut byte = [0];
        stream.read_exact(&mut byte)?;
        // A line ends where the carriage goes back. Some send a new line after that, some do not.
        if byte[0] != b'\r' {
            if byte[0] != b'\n' || !line.is_empty() {
                line.push(byte[0]);
            }
            continue;
        }
        let said = std::mem::take(&mut line);
        let said = &said[..];
        if lock().fault == Some(Fault::Off) {
            continue;
        }
        let place = |digits: &[u8]| {
            let digits = std::str::from_utf8(digits).ok()?;
            usize::from_str_radix(digits, 16).ok()
        };
        match said {
            word if word == how.word => {
                is_open = true;
                stream.write_all(b"\r\nOK\r\n")?;
            }
            _ if !is_open => {}
            b"AL~E" => is_open = false,
            [b'A', b'L', b'~', b'F', at @ .., b'R'] => {
                let Some(at) = place(at) else { continue };
                let piece = lock().image.bytes(at..at + how.piece()).to_vec();
                stream.write_all(&how.answers(at, &piece))?;
            }
            [b'A', b'L', b'~', b'F', rest @ ..] if rest.get(digits) == Some(&b'W') => {
                let row = alinco::bytes_of(&rest[digits + 1..]);
                let (Some(at), Some(row)) = (place(&rest[..digits]), row) else {
                    continue;
                };
                match take_row(&mut lock(), at, &row) {
                    Take::GoesSilent => is_open = false,
                    Take::Keeps if how.is_long => stream.write_all(b"\r\nOK\r\n")?,
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

/// An Icom on a cable with one wire.
fn serve_icom(
    mut stream: TcpStream,
    state: &Mutex<State>,
    how: &icom::Cloned,
) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());
    let size = lock().image.family().facts().size;
    let answer = |kind: u8, body: &[u8]| icom::frame(icom::SET, icom::PROGRAM, kind, body);
    // Whether it listens, and whether it kept everything that it took.
    let (mut is_awake, mut is_whole) = (true, true);
    let mut heard = Vec::new();
    loop {
        let mut byte = [0];
        stream.read_exact(&mut byte)?;
        stream.write_all(&byte)?;
        heard.push(byte[0]);
        if byte[0] != 0xfd {
            continue;
        }
        let said = std::mem::take(&mut heard);
        let rest: Vec<u8> = said.into_iter().skip_while(|b| *b == 0xfe).collect();
        let [icom::PROGRAM, icom::SET, kind, body @ ..] = &rest[..] else {
            continue;
        };
        let body = body.strip_suffix(&[0xfd]).unwrap_or(body);
        if lock().fault == Some(Fault::Off) {
            continue;
        }
        match *kind {
            icom::WHO => {
                (is_awake, is_whole) = (true, true);
                let ident = lock().image.ident().to_vec();
                stream.write_all(&answer(icom::IS, &ident))?;
            }
            _ if !is_awake => {}
            icom::GIVE => {
                for part in how.frames() {
                    let bytes = lock().image.bytes(part.clone()).to_vec();
                    let body = icom::written(part.start, &bytes, size, how.is_raw);
                    stream.write_all(&answer(icom::DATA, &body))?;
                }
                stream.write_all(&answer(icom::LAST, how.last))?;
            }
            icom::DATA => match icom::read(body, size, how.is_raw) {
                Some((at, bytes)) => match take_row(&mut lock(), at, &bytes) {
                    Take::Keeps => {}
                    Take::Refuses => is_whole = false,
                    Take::GoesSilent => is_awake = false,
                },
                None => is_whole = false,
            },
            icom::LAST => {
                stream.write_all(&answer(icom::TAKEN, &[u8::from(!is_whole)]))?;
            }
            _ => {}
        }
    }
}

/// A Yaesu in its copy mode, on a cable with one wire. Nobody presses its keys: it sends when the cable is plugged in,
/// and once more a while after something went wrong, and it waits for a copy at all other times.
fn serve_copied(
    mut stream: TcpStream,
    state: &Mutex<State>,
    how: &yaesu::Copied,
) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());
    let size = lock().image.family().facts().size;
    // What comes is given back, as the one wire does it.
    let is_silent = matches!(how.parts, yaesu::Parts::Silent);
    let take = |count: usize, stream: &mut TcpStream| {
        let mut bytes = vec![0; count];
        // One is given every byte alone, and the next one only comes when the cable gave it back.
        for part in bytes.chunks_mut(if is_silent { 1 } else { count.max(1) }) {
            stream.read_exact(part)?;
            stream.write_all(part)?;
        }
        std::io::Result::Ok(bytes)
    };
    let pieces = how.pieces(size);
    let (before, behind) = how.around();
    // Everything that it sends: also what it is and the sum, where they are not in its memory.
    let all = || {
        let mut all = how.model.to_vec();
        all.resize(before, 0);
        all.extend(lock().image.bytes(0..size));
        if behind > 0 {
            all.push(all.iter().fold(0u8, |sum, b| sum.wrapping_add(*b)));
        }
        all
    };
    let is_numbered = matches!(how.parts, yaesu::Parts::Numbered(_));
    // One sends and takes everything in one go, and says a byte of its own after it took it.
    let (is_whole_one, yes) = match how.parts {
        yaesu::Parts::Whole(taken) => (true, taken),
        _ => (false, ft4::YES),
    };
    // A piece as it goes over the cable.
    let packed = |number: usize, piece: &[u8]| match is_numbered {
        true => {
            let sum = piece.iter().fold(0u8, |sum, b| sum.wrapping_add(*b));
            [&[number as u8][..], piece, &[sum]].concat()
        }
        false => piece.to_vec(),
    };
    let parts = || {
        let starts = [0].into_iter().chain(pieces.iter().map(|p| p.0));
        starts
            .zip(pieces.iter())
            .map(|(start, (end, answered))| (start..*end, *answered))
    };
    let give = |stream: &mut TcpStream| {
        if lock().fault == Some(Fault::Off) {
            return Ok(());
        }
        for (number, (part, is_answered)) in parts().enumerate() {
            let bytes = packed(number, &all()[part]);
            stream.write_all(&bytes)?;
            if is_answered && !is_whole_one && take(1, stream)? != [ft4::YES] {
                return Ok(());
            }
        }
        // One is told once more at the end that all of it came.
        if matches!(how.parts, yaesu::Parts::Named(..)) {
            take(1, stream)?;
        }
        std::io::Result::Ok(())
    };
    give(&mut stream)?;
    loop {
        let mut is_whole = true;
        for (number, (part, is_answered)) in parts().enumerate() {
            let mut bytes = take(packed(number, &all()[part.clone()]).len(), &mut stream)?;
            if is_numbered {
                let piece = bytes[1..bytes.len() - 1].to_vec();
                assert_eq!(bytes, packed(number, &piece));
                bytes = piece;
            }
            if lock().fault == Some(Fault::Off) {
                is_whole = false;
                break;
            }
            let taken = match part.start {
                0 if !bytes.starts_with(how.model) => Take::Refuses,
                start if start < before || start >= before + size => Take::Keeps,
                start => take_row(&mut lock(), start - before, &bytes),
            };
            match taken {
                Take::Keeps if is_answered => stream.write_all(&[yes])?,
                // One gets a yes at the end and says nothing to it.
                Take::Keeps if is_silent => {
                    take(1, &mut stream)?;
                }
                Take::Keeps => {}
                Take::Refuses => {
                    stream.write_all(b"N")?;
                    is_whole = false;
                }
                Take::GoesSilent => is_whole = false,
            }
            if !is_whole {
                break;
            }
        }
        if !is_whole {
            // Longer than the program waits for an answer.
            std::thread::sleep(std::time::Duration::from_millis(3200));
            give(&mut stream)?;
        }
    }
}

/// A Yaesu that copies in frames with a number and a sum.
fn serve_framed(
    mut stream: TcpStream,
    state: &Mutex<State>,
    how: &yaesu::Copied,
) -> std::io::Result<()> {
    use ft2800::{BLOCK, END, YES, frame};
    stream.set_nodelay(true)?;
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());
    let size = lock().image.family().facts().size;
    // What comes is given back, as the one wire does it.
    let take = |count: usize, stream: &mut TcpStream| {
        let mut bytes = vec![0; count];
        stream.read_exact(&mut bytes)?;
        stream.write_all(&bytes)?;
        std::io::Result::Ok(bytes)
    };
    let mut name = how.model.to_vec();
    name.resize(ft2800::NAME, 0);
    let give = |stream: &mut TcpStream| {
        if lock().fault == Some(Fault::Off) {
            return Ok(());
        }
        stream.write_all(&name)?;
        for at in (0..size).step_by(BLOCK) {
            if take(YES.len(), stream)? != YES {
                return Ok(());
            }
            let bytes = lock().image.bytes(at..at + BLOCK).to_vec();
            stream.write_all(&frame(at / BLOCK, &bytes))?;
        }
        if take(YES.len(), stream)? == YES {
            stream.write_all(&END)?;
        }
        std::io::Result::Ok(())
    };
    give(&mut stream)?;
    loop {
        let said = take(name.len(), &mut stream)?;
        let mut is_whole = said.starts_with(how.model) && lock().fault != Some(Fault::Off);
        if is_whole {
            stream.write_all(&YES)?;
        }
        for at in (0..size).step_by(BLOCK) {
            if !is_whole {
                break;
            }
            let framed = take(BLOCK + 6, &mut stream)?;
            let bytes = &framed[5..5 + BLOCK];
            assert_eq!(framed, frame(at / BLOCK, bytes));
            match take_row(&mut lock(), at, bytes) {
                Take::Keeps => stream.write_all(&YES)?,
                Take::Refuses => {
                    stream.write_all(b"N")?;
                    is_whole = false;
                }
                Take::GoesSilent => is_whole = false,
            }
        }
        if is_whole {
            take(END.len(), &mut stream)?;
        } else {
            // Longer than the program waits for an answer.
            std::thread::sleep(std::time::Duration::from_millis(3200));
            give(&mut stream)?;
        }
    }
}

/// A radio for the car of BTECH or QYT.
fn serve_mobile(
    mut stream: TcpStream,
    state: &Mutex<State>,
    how: &btech::Mobile,
) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());
    let take = |count: usize, stream: &mut TcpStream| {
        let mut bytes = vec![0; count];
        stream.read_exact(&mut bytes)?;
        std::io::Result::Ok(bytes)
    };
    loop {
        let mut first = take(1, &mut stream)?[0];
        let mut kind = 0;
        if first == btech::YES {
            kind = take(1, &mut stream)?[0];
            // The end of the last time, and then the first word.
            if kind == how.hello[0] {
                first = kind;
            }
        }
        if lock().fault == Some(Fault::Off) {
            continue;
        }
        if first == how.hello[0] {
            if take(7, &mut stream)? == how.hello[1..] {
                let ident = lock().image.ident().to_vec();
                stream.write_all(&ident)?;
            }
            continue;
        }
        if kind != btech::GIVE && kind != btech::TAKE {
            continue;
        }
        let head = take(3, &mut stream)?;
        let at = usize::from(head[0]) << 8 | usize::from(head[1]);
        let count = usize::from(head[2]);
        if kind == btech::GIVE {
            let piece = lock().image.bytes(at..at + count).to_vec();
            stream.write_all(&[&[btech::YES, btech::TAKE][..], &head, &piece].concat())?;
        } else {
            let row = take(count, &mut stream)?;
            let taken = take_row(&mut lock(), at, &row);
            match taken {
                Take::Keeps => stream.write_all(&[btech::YES])?,
                Take::Refuses => stream.write_all(b"NN")?,
                Take::GoesSilent => {}
            }
        }
    }
}

/// One of the newer radios of Wouxun.
fn serve_wouxun(
    mut stream: TcpStream,
    state: &Mutex<State>,
    frames: &wouxun::Frames,
) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());
    let mut is_first = true;
    loop {
        let mut head = [0; 4];
        stream.read_exact(&mut head)?;
        let mut rest = vec![0; usize::from(head[3]) + 1];
        stream.read_exact(&mut rest)?;
        let bytes = frames.unwrap(&head, rest).expect("the sum is right");
        if lock().fault == Some(Fault::Off) || head[0] != frames.start {
            continue;
        }
        assert_eq!(head[2], wouxun::PROGRAM);
        let at = || usize::from(bytes[0]) << 8 | usize::from(bytes[1]);
        let answer = match head[1] {
            wouxun::WHO if frames.place.is_none() => {
                let mut answer = frames.wrap(wouxun::WHO, 0, lock().image.ident());
                // The sum of its first answer is wrong.
                if std::mem::take(&mut is_first) {
                    *answer.last_mut().expect("it has a sum") ^= 5;
                }
                answer
            }
            wouxun::GIVE => {
                let place = at()..at() + usize::from(bytes[2]);
                let piece = lock().image.bytes(place).to_vec();
                frames.wrap(wouxun::GIVE, 0, &[&bytes[..2], &piece].concat())
            }
            wouxun::TAKE => {
                let taken = take_row(&mut lock(), at(), &bytes[2..]);
                match taken {
                    Take::Keeps => frames.wrap(wouxun::TAKE, 0, &bytes[..2]),
                    Take::Refuses => frames.wrap(wouxun::TAKE, 0, &[0xff; 2]),
                    Take::GoesSilent => continue,
                }
            }
            _ => continue,
        };
        stream.write_all(&answer)?;
    }
}

/// One of the many that only differ in their words.
fn serve_words(mut stream: TcpStream, state: &Mutex<State>, words: &Words) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());
    let take = |count: usize, stream: &mut TcpStream| {
        let mut bytes = vec![0; count];
        stream.read_exact(&mut bytes)?;
        if words.echoes {
            stream.write_all(&bytes)?;
        }
        std::io::Result::Ok(bytes)
    };
    // What it heard since its last answer, and how far the greeting is.
    let mut heard = Vec::new();
    let mut greeted = None;
    let mut reads = false;
    // How often it still waits to hear that something arrived.
    let mut owed = 0;
    // Whether it is told next that its answer arrived, and says nothing to that.
    let mut swallows = false;
    loop {
        let asked = Instant::now();
        let first = take(1, &mut stream)?[0];
        let fault = lock().fault;
        // After a while of silence it is a normal radio again.
        if asked.elapsed() > Duration::from_millis(1300) || fault == Some(Fault::Off) {
            greeted = None;
            heard.clear();
        }
        if fault == Some(Fault::Off) {
            continue;
        }
        if greeted != Some(words.steps.len()) {
            heard.push(first);
        }
        match greeted {
            None => {
                let mut hello = words.hello.iter().rev();
                let count = match fault {
                    Some(Fault::OldHello) => 1,
                    _ => words.hello.len(),
                };
                if hello.by_ref().take(count).any(|h| heard.ends_with(h)) {
                    heard.clear();
                    greeted = Some(0);
                    reads = false;
                    if words.agrees {
                        stream.write_all(&[YES])?;
                    }
                    // What it says without being asked follows at once.
                    while let Some((say, hears)) = words.steps.get(greeted.unwrap_or(0))
                        && say.is_empty()
                    {
                        match hears {
                            Hears::Word(word) | Hears::Means(word, _) | Hears::Maybe(word) => {
                                stream.write_all(word)?
                            }
                            Hears::Name(_) => stream.write_all(lock().image.ident())?,
                            Hears::Some(count) => stream.write_all(&vec![0x80; *count])?,
                        }
                        greeted = greeted.map(|g| g + 1);
                    }
                }
            }
            Some(step) if step < words.steps.len() => {
                let (say, hears) = words.steps[step];
                if heard == say {
                    heard.clear();
                    greeted = Some(step + 1);
                    match hears {
                        Hears::Word(word) | Hears::Means(word, _) | Hears::Maybe(word) => {
                            stream.write_all(word)?
                        }
                        Hears::Name(_) => stream.write_all(lock().image.ident())?,
                        Hears::Some(count) => stream.write_all(&vec![0x80; count])?,
                    }
                    // What it says without being asked follows at once.
                    while let Some((say, Hears::Some(count))) = words.steps.get(step + 1)
                        && say.is_empty()
                        && greeted == Some(step + 1)
                    {
                        stream.write_all(&vec![0x80; *count])?;
                        greeted = Some(step + 2);
                    }
                }
            }
            Some(_) if first == words.yes && !reads && owed > 0 => {
                owed -= 1;
                stream.write_all(&[words.yes])?;
            }
            Some(_) if first == words.yes && reads && words.thanks => {
                reads = false;
                if words.nods {
                    stream.write_all(&[words.yes])?;
                }
            }
            Some(_) if words.end.first() == Some(&first) => {
                greeted = None;
                if words.restarts {
                    lock().restarts += 1;
                    stream.write_all(&[0])?;
                }
            }
            Some(_) if swallows && first == words.yes => swallows = false,
            Some(_) if first == b'S' && words.tail.is_some() => {
                reads = true;
                let tail = words.tail.expect("it was just seen");
                let ask = take(3, &mut stream)?;
                let at = (usize::from(ask[0]) << 8 | usize::from(ask[1])) - tail.at + tail.from;
                let piece = lock().image.bytes(at..at + usize::from(ask[2])).to_vec();
                stream.write_all(&[&b"X"[..], &piece].concat())?;
            }
            Some(_) if first == b'X' && words.tail.is_some() => {
                let tail = words.tail.expect("it was just seen");
                let head = take(3, &mut stream)?;
                let at = (usize::from(head[0]) << 8 | usize::from(head[1])) - tail.at + tail.from;
                let row = take(usize::from(head[2]), &mut stream)?;
                if tail.has_sum {
                    let all: u32 = row.iter().map(|b| u32::from(*b)).sum();
                    assert_eq!(u32::from(take(1, &mut stream)?[0]), all % 255);
                }
                let first_piece = at == tail.from;
                let taken = match first_piece {
                    true => take_row(&mut lock(), at, &row),
                    false => {
                        lock().image.put(at, &row);
                        Take::Keeps
                    }
                };
                match taken {
                    Take::Keeps => {
                        swallows = tail.has_sum;
                        stream.write_all(&[words.yes])?
                    }
                    Take::Refuses => stream.write_all(&[0x15])?,
                    Take::GoesSilent => greeted = None,
                }
            }
            Some(_) if first == b'R' && words.pages => {
                reads = true;
                let ask = take(2, &mut stream)?;
                let at = (usize::from(ask[0]) << 8 | usize::from(ask[1])) * program::PAGE;
                let piece = lock().image.bytes(at..at + program::PAGE).to_vec();
                let fill = if words.fills { piece[0] } else { 0xff };
                if piece.iter().all(|b| *b == fill) {
                    stream.write_all(&[program::EMPTY, fill])?;
                } else {
                    let answer = [&b"W"[..], &piece, &[program::sum(&piece)]].concat();
                    stream.write_all(&answer)?;
                }
            }
            Some(_) if matches!(first, b'W' | program::EMPTY) && words.pages => {
                let head = take(2, &mut stream)?;
                let at = (usize::from(head[0]) << 8 | usize::from(head[1])) * program::PAGE;
                let row = match first {
                    b'W' => {
                        let row = take(program::PAGE, &mut stream)?;
                        assert_eq!(take(1, &mut stream)?[0], program::sum(&row));
                        row
                    }
                    _ => {
                        let fill = take(1, &mut stream)?[0];
                        vec![fill; program::PAGE]
                    }
                };
                if words.urges {
                    assert_eq!(take(1, &mut stream)?[0], words.yes);
                }
                let taken = take_row(&mut lock(), at, &row);
                match taken {
                    Take::Keeps => stream.write_all(&[words.yes])?,
                    Take::Refuses => stream.write_all(&[0x15])?,
                    Take::GoesSilent => greeted = None,
                }
            }
            Some(_) if first == b'R' && words.bare > 0 => {
                let ask = take(3, &mut stream)?;
                let at = usize::from(ask[1]) << 8 | usize::from(ask[0]);
                let mut piece = lock().image.bytes(at..at + usize::from(ask[2])).to_vec();
                piece.push(program::sum(&piece));
                stream.write_all(&piece)?;
            }
            Some(_) if first == b'W' && words.bare > 0 => {
                let head = take(2, &mut stream)?;
                let at = usize::from(head[1]) << 8 | usize::from(head[0]);
                let row = take(words.bare, &mut stream)?;
                assert_eq!(take(1, &mut stream)?[0], program::sum(&row));
                let taken = take_row(&mut lock(), at, &row);
                match taken {
                    Take::Keeps => stream.write_all(&[words.yes])?,
                    Take::Refuses => stream.write_all(&[0x15])?,
                    Take::GoesSilent => greeted = None,
                }
            }
            Some(_) if first == b'R' && words.always > 0 => {
                let ask = take(3, &mut stream)?;
                let at = usize::from(ask[0]) << 8 | usize::from(ask[1]);
                let at = match words.counted {
                    Some((first, _)) => (at - first) * words.always,
                    None => at - words.shift,
                };
                assert_eq!(ask[2], program::sum(&[first, ask[0], ask[1]]));
                let piece = lock().image.bytes(at..at + words.always).to_vec();
                let mut answer = [&[first], &ask[..2], &piece].concat();
                answer.push(program::sum(&answer));
                stream.write_all(&answer)?;
            }
            Some(_)
                if words.always > 0
                    && (first == words.counted.map_or(b'W', |c| c.1)
                        || words.parts.iter().any(|part| part.1 == first)) =>
            {
                let head = take(2, &mut stream)?;
                let at = usize::from(head[0]) << 8 | usize::from(head[1]);
                let part = words.parts.iter().find(|part| part.1 == first);
                let at = match words.counted {
                    Some(_) => part.map_or(0, |part| part.0) + at * words.always,
                    None => at - words.shift,
                };
                let row = take(words.always, &mut stream)?;
                let all = [&[first], &head[..], &row].concat();
                assert_eq!(take(1, &mut stream)?[0], program::sum(&all));
                let taken = take_row(&mut lock(), at, &row);
                match taken {
                    Take::Keeps => stream.write_all(&[words.yes])?,
                    Take::Refuses => stream.write_all(&[0x15])?,
                    Take::GoesSilent => greeted = None,
                }
            }
            Some(_) if first == b'R' => {
                reads = true;
                owed = usize::from(words.twice);
                let ask = take(3, &mut stream)?;
                let at = usize::from(ask[0]) << 8 | usize::from(ask[1]);
                let place = at..at + usize::from(ask[2]);
                let mut piece = lock().image.bytes(place).to_vec();
                words.mix(at, &mut piece);
                let mut answer = [&[words.gives], &ask[..], &piece].concat();
                answer.resize(answer.len() + words.spare, 0);
                if words.has_sum {
                    answer.push(program::sum(&piece));
                }
                stream.write_all(&answer)?;
            }
            Some(_) if first == b'W' => {
                let head = take(3, &mut stream)?;
                let at = usize::from(head[0]) << 8 | usize::from(head[1]);
                let mut row = take(usize::from(head[2]), &mut stream)?;
                if words.has_sum {
                    assert_eq!(take(1, &mut stream)?[0], program::sum(&row));
                }
                words.mix(at, &mut row);
                owed = usize::from(words.twice);
                let taken = take_row(&mut lock(), at, &row);
                match taken {
                    Take::Keeps => stream.write_all(&[words.yes])?,
                    Take::Refuses => stream.write_all(&[0x15])?,
                    Take::GoesSilent => greeted = None,
                }
            }
            _ => std::thread::sleep(Duration::from_millis(1)),
        }
    }
}

fn serve(mut stream: TcpStream, state: &Mutex<State>, hello: &[&[u8; 7]]) -> std::io::Result<()> {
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
                    Some(Fault::OldHello) => hello[hello.len() - 1],
                    _ => hello[0],
                };
                open = magic == wanted[1..];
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
