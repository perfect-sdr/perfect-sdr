// SPDX-License-Identifier: MPL-2.0

//! The frames of AX.25, from bits to addresses and content and back.

/// Longer than anything that is sent.
const LONGEST: usize = 2_100;
/// Two addresses, what kind it is and the check sum.
const SHORTEST: usize = 17;
const FLAG: u8 = 0x7e;
/// Text without a further protocol, the only one that is common.
const PLAIN: u8 = 0xf0;

/// The callsign of a station with its number.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Address {
    pub call: String,
    /// 0 to 15.
    pub number: u8,
    /// Has already passed the frame on. Only for the stations on the way.
    pub was_used: bool,
}

impl std::fmt::Display for Address {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.call)?;
        if self.number > 0 {
            write!(f, "-{}", self.number)?;
        }
        if self.was_used {
            f.write_str("*")?;
        }
        Ok(())
    }
}

impl std::str::FromStr for Address {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        let (text, was_used) = match text.strip_suffix('*') {
            Some(text) => (text, true),
            None => (text, false),
        };
        let (call, number) = text.split_once('-').unwrap_or((text, "0"));
        let number = number.parse().map_err(|_| ())?;
        let is_good = (1..=6).contains(&call.len())
            && call.bytes().all(|b| b.is_ascii_alphanumeric())
            && number < 16;
        is_good
            .then(|| Self {
                call: call.to_ascii_uppercase(),
                number,
                was_used,
            })
            .ok_or(())
    }
}

/// What a station sent.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Packet {
    pub from: Address,
    pub to: Address,
    /// The stations that pass it on.
    pub via: Vec<Address>,
    /// What kind of frame it is: "UI" is a broadcast to all.
    pub control: u8,
    /// The protocol of the content, if the frame has some.
    pub protocol: Option<u8>,
    pub content: Vec<u8>,
}

impl Packet {
    /// A broadcast to everyone, as APRS uses it.
    pub fn broadcast(from: Address, to: Address, via: Vec<Address>, content: &str) -> Self {
        Self {
            from,
            to,
            via,
            control: 0x03,
            protocol: Some(PLAIN),
            content: content.as_bytes().to_vec(),
        }
    }

    pub fn is_broadcast(&self) -> bool {
        self.control & 0xef == 0x03
    }

    /// The name of the frame in the protocol.
    pub fn kind(&self) -> &'static str {
        match self.control {
            c if c & 1 == 0 => "I",
            c if c & 3 == 1 => ["RR", "RNR", "REJ", "SREJ"][usize::from(c >> 2 & 3)],
            c => match c & 0xef {
                0x03 => "UI",
                0x2f => "SABM",
                0x6f => "SABME",
                0x43 => "DISC",
                0x0f => "DM",
                0x63 => "UA",
                0x87 => "FRMR",
                0xaf => "XID",
                0xe3 => "TEST",
                _ => "U",
            },
        }
    }

    /// What is in it, as far as it is text.
    pub fn text(&self) -> String {
        let text = String::from_utf8_lossy(&self.content);
        let clean = text.trim_end_matches(['\r', '\n', '\0']);
        let clean = clean.chars().map(|c| if c.is_control() { ' ' } else { c });
        clean.collect()
    }

    /// The usual way to write a whole frame in a line.
    pub fn line(&self) -> String {
        let mut line = format!("{}>{}", self.from, self.to);
        for via in &self.via {
            line.push_str(&format!(",{via}"));
        }
        line + ":" + &self.text()
    }

    pub(super) fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let addresses = bytes.iter().position(|b| b & 1 == 1)? + 1;
        if addresses % 7 != 0 || !(14..=70).contains(&addresses) || bytes.len() <= addresses {
            return None;
        }
        let mut list = Vec::new();
        for part in bytes[..addresses].chunks(7) {
            let call = part[..6].iter().map(|b| char::from(b >> 1));
            let call: String = call.collect::<String>().trim_end().to_string();
            if call.is_empty() || !call.bytes().all(|b| b.is_ascii_alphanumeric()) {
                return None;
            }
            list.push(Address {
                call,
                number: part[6] >> 1 & 15,
                was_used: list.len() > 1 && part[6] & 0x80 != 0,
            });
        }
        let control = bytes[addresses];
        let rest = &bytes[addresses + 1..];
        let has_content = control & 1 == 0 || control & 0xef == 0x03;
        let (protocol, content) = match rest.split_first() {
            Some((protocol, content)) if has_content => (Some(*protocol), content),
            _ => (None, rest),
        };
        let via = list.split_off(2);
        let from = list.pop()?;
        Some(Self {
            from,
            to: list.pop()?,
            via,
            control,
            protocol,
            content: content.to_vec(),
        })
    }

    fn bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        let last = 1 + self.via.len().min(8);
        let all = [&self.to, &self.from].into_iter().chain(&self.via).take(10);
        for (i, address) in all.enumerate() {
            let call = address.call.bytes().chain(std::iter::repeat(b' '));
            bytes.extend(call.take(6).map(|b| b << 1));
            // A command goes to the first and not from the second one.
            let mark = i == 0 || address.was_used && i > 1;
            let end = u8::from(i == last);
            bytes.push(u8::from(mark) << 7 | 0x60 | (address.number & 15) << 1 | end);
        }
        bytes.push(self.control);
        bytes.extend(self.protocol);
        bytes.extend(&self.content);
        bytes
    }

    /// All bits in the order in which they are sent, with so many flags before.
    pub(super) fn bits(&self, flags: usize) -> Vec<bool> {
        let mut bytes = self.bytes();
        let sum = !check(&bytes);
        bytes.extend(sum.to_le_bytes());
        let flag = |bits: &mut Vec<bool>| bits.extend((0..8).map(|i| FLAG >> i & 1 == 1));
        let mut bits = Vec::new();
        (0..flags.max(1)).for_each(|_| flag(&mut bits));
        let mut ones = 0;
        for bit in bytes
            .iter()
            .flat_map(|b| (0..8).map(move |i| b >> i & 1 == 1))
        {
            bits.push(bit);
            ones = if bit { ones + 1 } else { 0 };
            if ones == 5 {
                // Otherwise the content could look like a flag.
                bits.push(false);
                ones = 0;
            }
        }
        (0..3).for_each(|_| flag(&mut bits));
        bits
    }
}

/// The check sum before it is turned around at the end.
fn check(bytes: &[u8]) -> u16 {
    bytes.iter().fold(0xffff, |sum, byte| {
        (0..8).fold(sum ^ u16::from(*byte), |sum, _| match sum & 1 {
            1 => sum >> 1 ^ 0x8408,
            _ => sum >> 1,
        })
    })
}

/// Finds frames in a stream of bits.
#[derive(Default)]
pub(super) struct Frames {
    ones: u32,
    byte: u8,
    count: u32,
    bytes: Vec<u8>,
    pub is_inside: bool,
}

impl Frames {
    /// Gives a frame back that is complete and without a mistake.
    pub fn push(&mut self, bit: bool) -> Option<Vec<u8>> {
        if bit {
            self.ones += 1;
            if self.ones > 6 {
                // Nobody sends this.
                self.is_inside = false;
            }
        } else {
            let ones = std::mem::take(&mut self.ones);
            if ones == 6 {
                // A flag. The seven bits of it that came before belong to nothing.
                let bytes = std::mem::take(&mut self.bytes);
                let is_whole = self.is_inside && self.count == 7;
                (self.is_inside, self.count) = (true, 0);
                let is_good = is_whole
                    && (SHORTEST..=LONGEST).contains(&bytes.len())
                    && check(&bytes) == 0xf0b8;
                return is_good.then(|| bytes[..bytes.len() - 2].to_vec());
            }
            if ones == 5 {
                return None;
            }
        }
        if !self.is_inside {
            return None;
        }
        self.byte = self.byte >> 1 | u8::from(bit) << 7;
        self.count += 1;
        if self.count == 8 {
            self.count = 0;
            self.bytes.push(self.byte);
            self.is_inside = self.bytes.len() <= LONGEST;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet() -> Packet {
        let of = |text: &str| text.parse().unwrap();
        let via = vec![of("Q9REL-3*"), of("WIDE2-1")];
        Packet::broadcast(of("Q1ABC-9"), of("APRS"), via, "~~\u{7f}\u{7f}>all is well")
    }

    #[test]
    fn a_frame_comes_back_from_its_bits() {
        let packet = packet();
        assert_eq!(
            packet.line().split(':').next(),
            Some("Q1ABC-9>APRS,Q9REL-3*,WIDE2-1")
        );
        assert!(packet.is_broadcast() && packet.kind() == "UI");
        let mut frames = Frames::default();
        // Two after each other share nothing but the flags.
        let bits = [packet.bits(4), packet.bits(1)].concat();
        let found: Vec<_> = bits.iter().filter_map(|b| frames.push(*b)).collect();
        assert_eq!(found.len(), 2);
        assert_eq!(Packet::from_bytes(&found[1]), Some(packet));
    }

    #[test]
    fn a_frame_with_a_mistake_is_thrown_away() {
        let bits = packet().bits(2);
        for wrong in (16..bits.len() - 24).step_by(7) {
            let mut bits = bits.clone();
            bits[wrong] = !bits[wrong];
            let mut frames = Frames::default();
            assert!(bits.iter().all(|b| frames.push(*b).is_none()), "{wrong}");
        }
    }

    #[test]
    fn addresses_are_checked() {
        for wrong in ["", "TOOLONG", "Q1ABC-16", "Q1ABC-x", "Q1/ABC"] {
            assert!(wrong.parse::<Address>().is_err(), "{wrong}");
        }
        assert_eq!("q1abc-0".parse::<Address>().unwrap().to_string(), "Q1ABC");
        assert_eq!(Packet::from_bytes(&[1; 30]), None);
        let names = [
            (0x00, "I"),
            (0x01, "RR"),
            (0x09, "REJ"),
            (0x3f, "SABM"),
            (0x73, "UA"),
        ];
        for (control, name) in names {
            let packet = Packet {
                control,
                ..Packet::default()
            };
            assert_eq!(packet.kind(), name);
        }
    }
}
