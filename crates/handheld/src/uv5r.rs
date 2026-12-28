// SPDX-License-Identifier: MPL-2.0

//! How a UV-5R talks over its cable: 9600 baud. The program asks, the radio only answers.
//!
//! Seven magic bytes begin, the radio agrees with [`YES`]. It says what it is after a 2, and agrees once more. Then
//! `S`, an address and a length read a piece, and `X`, an address, a length and the bytes write one.

use std::time::Duration;

use crate::image::{EXTRA, Image, MAIN};
use crate::port::Port;

const YES: u8 = 6;
/// Of radios since 2012, and of the first ones.
const HELLO: [[u8; 7]; 2] = [
    [0x50, 0xbb, 0xff, 0x20, 0x12, 0x07, 0x25],
    [0x50, 0xbb, 0xff, 0x01, 0x25, 0x98, 0x4d],
];
const TRIES: usize = 3;
/// Bytes that are read and written at once.
const PIECE: usize = 0x40;
pub const ROW: usize = 0x10;

const PATIENCE: Duration = Duration::from_millis(1500);
/// The radio needs a moment to keep what it was given.
const REST: Duration = Duration::from_millis(50);

/// Pieces of a whole reading.
pub const PIECES: usize = (MAIN.end - MAIN.start + EXTRA.end - EXTRA.start) / PIECE;

pub struct Radio<'a> {
    port: &'a mut Port,
    ident: [u8; 8],
}

impl<'a> Radio<'a> {
    pub fn greet(port: &'a mut Port) -> Result<Self, String> {
        let ident = greet(port)?;
        Ok(Self { port, ident })
    }

    /// Begins once more after something went wrong.
    pub fn greet_again(&mut self) -> Result<(), String> {
        self.ident = greet(self.port)?;
        Ok(())
    }

    fn piece(&mut self, address: usize) -> Result<Vec<u8>, String> {
        let [high, low] = (address as u16).to_be_bytes();
        self.port.send(&[b'S', high, low, PIECE as u8])?;
        let silent = || format!("The radio went silent at {address:04X}");
        let mut first = self.port.byte(PATIENCE)?;
        // Some agree with the piece before only now.
        if first == Some(YES) {
            first = self.port.byte(PATIENCE)?;
        }
        let head = self.port.bytes(3, PATIENCE)?.ok_or_else(silent)?;
        if first != Some(b'X') || head != [high, low, PIECE as u8] {
            return Err(format!(
                "The radio answered something else at {address:04X}"
            ));
        }
        let piece = self.port.bytes(PIECE, PATIENCE)?.ok_or_else(silent)?;
        self.port.send(&[YES])?;
        self.port.byte(Duration::from_millis(200))?;
        Ok(piece)
    }

    /// Everything the radio has. `step` is called after each piece and says whether to go on.
    pub fn read(&mut self, mut step: impl FnMut(usize) -> bool) -> Result<Image, String> {
        let mut image = Image::empty(self.ident);
        let addresses = MAIN.chain(EXTRA).step_by(PIECE);
        for (number, address) in addresses.enumerate() {
            let piece = self.piece(address)?;
            image.put(address, &piece);
            if !step(number + 1) {
                return Err("Stopped. Nothing was written".into());
            }
        }
        Ok(image)
    }

    /// Reads again the pieces in which these rows are.
    pub fn look_again(&mut self, rows: &[usize], image: &mut Image) -> Result<(), String> {
        let mut pieces: Vec<_> = rows.iter().map(|r| r / PIECE * PIECE).collect();
        pieces.dedup();
        for address in pieces {
            let piece = self.piece(address)?;
            image.put(address, &piece);
        }
        Ok(())
    }

    pub fn write(&mut self, address: usize, row: &[u8]) -> Result<(), String> {
        let [high, low] = (address as u16).to_be_bytes();
        let mut message = vec![b'X', high, low, row.len() as u8];
        message.extend(row);
        self.port.send(&message)?;
        let answer = self.port.byte(PATIENCE)?;
        self.port.rest(REST);
        match answer {
            Some(YES) => Ok(()),
            Some(_) => Err(format!(
                "The radio refused what was written at {address:04X}"
            )),
            None => Err(format!("The radio went silent at {address:04X}")),
        }
    }
}

/// Some radios say what they are with twelve bytes instead of eight.
fn short(ident: &[u8]) -> Option<[u8; 8]> {
    if ident.last() != Some(&0xdd) {
        return None;
    }
    match ident {
        [a, _, _, b, _, c, _, rest @ ..] if ident.len() == 12 => {
            [&[*a, *b, *c], rest].concat().try_into().ok()
        }
        _ => ident.try_into().ok(),
    }
}

/// Returns what the radio says it is.
fn greet(port: &mut Port) -> Result<[u8; 8], String> {
    for number in 0..TRIES * HELLO.len() {
        port.clear()?;
        // It misses some if they come at full speed.
        for byte in HELLO[number % HELLO.len()] {
            port.send(&[byte])?;
            port.rest(Duration::from_millis(10));
        }
        if port.byte(PATIENCE)? != Some(YES) {
            port.rest(Duration::from_millis(300));
            continue;
        }
        port.send(&[2])?;
        let mut ident = Vec::new();
        while ident.len() < 12 && ident.last() != Some(&0xdd) {
            match port.byte(PATIENCE)? {
                Some(byte) => ident.push(byte),
                None => break,
            }
        }
        let ident = short(&ident).ok_or(
            "This radio is of a kind that is not known here. Nothing was written".to_string(),
        )?;
        port.send(&[YES])?;
        if port.byte(PATIENCE)? != Some(YES) {
            return Err("The radio does not let its memory be read".into());
        }
        return Ok(ident);
    }
    Err("The radio does not answer. Switch it on, turn up its volume and push the plug in until it clicks".into())
}
