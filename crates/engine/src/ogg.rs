// SPDX-License-Identifier: MPL-2.0

//! The pages of Ogg files (RFC 3533), as far as Opus needs them.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};

/// The flags of a page.
pub(crate) const CONTINUED: u8 = 1;
pub(crate) const FIRST: u8 = 2;
pub(crate) const LAST: u8 = 4;
/// Bytes before the lengths of a page.
const HEAD: usize = 27;
/// No page is longer.
pub(crate) const LONGEST: usize = HEAD + 255 + 255 * 255;

/// A page that was read.
pub(crate) struct Page {
    /// Where it is in the file.
    pub place: u64,
    pub flags: u8,
    /// What was said at its end, in samples at 48 kHz. All ones if no packet ends here.
    pub granule: u64,
    pub serial: u32,
    pub number: u32,
    pub lengths: Vec<u8>,
    pub body: Vec<u8>,
}

/// The start of a page, without its sound.
pub(crate) struct Head {
    pub flags: u8,
    pub granule: u64,
    pub length: u64,
}

impl Head {
    /// `None` at the end of the file and where there is no page.
    pub fn read(file: &mut (impl Read + Seek), place: u64) -> io::Result<Option<Self>> {
        file.seek(SeekFrom::Start(place))?;
        let mut head = Vec::with_capacity(HEAD + 255);
        file.by_ref().take(HEAD as u64).read_to_end(&mut head)?;
        if head.len() < HEAD || !head.starts_with(b"OggS\0") {
            return Ok(None);
        }
        let count = head[26];
        file.by_ref().take(count.into()).read_to_end(&mut head)?;
        let body: u64 = head[HEAD..].iter().map(|l| u64::from(*l)).sum();
        let granule = head[6..14].try_into().unwrap_or_default();
        Ok(Some(Self {
            flags: head[5],
            granule: u64::from_le_bytes(granule),
            length: HEAD as u64 + u64::from(count) + body,
        }))
    }
}

impl Page {
    /// `None` at the end of the file, also if the page is cut off or broken there.
    pub fn read(file: &mut File, place: u64) -> io::Result<Option<Self>> {
        let Some(head) = Head::read(file, place)? else {
            return Ok(None);
        };
        let mut bytes = Vec::new();
        file.seek(SeekFrom::Start(place))?;
        file.by_ref().take(head.length).read_to_end(&mut bytes)?;
        if (bytes.len() as u64) < head.length {
            return Ok(None);
        }
        let four =
            |i: usize| u32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
        let (serial, number, sum) = (four(14), four(18), four(22));
        bytes[22..26].fill(0);
        if checksum(&bytes) != sum {
            return Ok(None);
        }
        let body = bytes.split_off(HEAD + usize::from(bytes[26]));
        Ok(Some(Self {
            place,
            flags: head.flags,
            granule: head.granule,
            serial,
            number,
            lengths: bytes.split_off(HEAD),
            body,
        }))
    }

    /// In the file.
    pub fn length(&self) -> u64 {
        (HEAD + self.lengths.len() + self.body.len()) as u64
    }

    /// The parts of packets on this page, and whether each ends here.
    pub fn parts(&self) -> Vec<(&[u8], bool)> {
        let (mut parts, mut from, mut to) = (Vec::new(), 0, 0);
        for length in &self.lengths {
            to += usize::from(*length);
            if *length < 255 {
                parts.push((&self.body[from..to], true));
                from = to;
            }
        }
        if from < to {
            parts.push((&self.body[from..to], false));
        }
        parts
    }
}

/// A page with these packets, which must fit on it.
pub(crate) fn page(
    flags: u8,
    granule: u64,
    serial: u32,
    number: u32,
    packets: &[&[u8]],
) -> Vec<u8> {
    let mut lengths = Vec::new();
    for packet in packets {
        lengths.extend(vec![255; packet.len() / 255]);
        lengths.push((packet.len() % 255) as u8);
    }
    debug_assert!(lengths.len() <= 255);
    let mut bytes = b"OggS\0".to_vec();
    bytes.push(flags);
    bytes.extend(granule.to_le_bytes());
    bytes.extend(serial.to_le_bytes());
    bytes.extend(number.to_le_bytes());
    bytes.extend([0; 4]);
    bytes.push(lengths.len() as u8);
    bytes.extend(lengths);
    packets.iter().for_each(|p| bytes.extend(*p));
    let sum = checksum(&bytes);
    bytes[22..26].copy_from_slice(&sum.to_le_bytes());
    bytes
}

const TABLE: [u32; 256] = {
    let mut table = [0; 256];
    let mut i = 0;
    while i < 256 {
        let mut sum = (i as u32) << 24;
        let mut bit = 0;
        while bit < 8 {
            sum = sum << 1 ^ if sum >> 31 == 1 { 0x04c1_1db7 } else { 0 };
            bit += 1;
        }
        table[i] = sum;
        i += 1;
    }
    table
};

fn checksum(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0, |sum, byte| {
        sum << 8 ^ TABLE[(sum >> 24) as usize ^ usize::from(*byte)]
    })
}
