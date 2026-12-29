// SPDX-License-Identifier: MPL-2.0

//! How the BF-888S, the BF-T1 and the UV-B5 talk over their cable: 9600 baud.
//!
//! The word `PROGRAM` begins, the radio agrees with [`YES`]. It says what it is after a 2, and agrees once more. Then `R`,
//! an address and a length read a piece, and `W`, an address, a length and the bytes write one. The radio answers a
//! reading with a `W` too.

use std::time::Duration;

use crate::family::Family;
use crate::job::{Radio, SILENT};
use crate::port::Port;

const YES: u8 = 6;
const TRIES: usize = 6;
const PATIENCE: Duration = Duration::from_millis(1500);
/// The radio needs a moment to keep what it was given.
const REST: Duration = Duration::from_millis(30);

/// How each of them begins to say what it is.
pub(crate) const NAMES: [(Family, &[u8]); 3] = [
    (Family::Bf888s, b"P3107"),
    (Family::BfT1, b" BF9100S"),
    (Family::UvB5, b"HKT511"),
];

pub(crate) struct Talk(pub Family);

impl Radio for Talk {
    fn greet(&mut self, port: &mut Port) -> Result<Vec<u8>, String> {
        for number in 0..TRIES {
            port.clear()?;
            // Some of the BF-888S want a 2 before the word.
            if self.0 == Family::Bf888s && number % 2 == 1 {
                port.send(&[2])?;
            }
            port.send(b"PROGRAM")?;
            if port.byte(PATIENCE)? != Some(YES) {
                port.rest(Duration::from_millis(500));
                continue;
            }
            port.send(&[2])?;
            let Some(ident) = port.bytes(8, PATIENCE)? else {
                continue;
            };
            let found = NAMES.iter().find(|n| ident.starts_with(n.1));
            match found.map(|n| n.0) {
                Some(family) if family == self.0 => {}
                Some(other) => {
                    return Err(format!(
                        "The radio on the cable is a {}, not a {}. Choose what it is in its details",
                        other.model(),
                        self.0.model()
                    ));
                }
                None => {
                    return Err(
                        "This radio is of a kind that is not known here. Nothing was written"
                            .into(),
                    );
                }
            }
            port.send(&[YES])?;
            if port.byte(PATIENCE)? != Some(YES) {
                return Err("The radio does not let its memory be read".into());
            }
            return Ok(ident);
        }
        Err(SILENT.into())
    }

    fn piece(&mut self, port: &mut Port, address: usize, count: usize) -> Result<Vec<u8>, String> {
        let [high, low] = (address as u16).to_be_bytes();
        port.send(&[b'R', high, low, count as u8])?;
        let silent = || format!("The radio went silent at {address:04X}");
        let head = port.bytes(4, PATIENCE)?.ok_or_else(silent)?;
        if head != [b'W', high, low, count as u8] {
            return Err(format!(
                "The radio answered something else at {address:04X}"
            ));
        }
        let piece = port.bytes(count, PATIENCE)?.ok_or_else(silent)?;
        // The BF-T1 does not want to hear that it arrived. The UV-B5 answers that with changing bytes.
        if self.0 != Family::BfT1 {
            port.send(&[YES])?;
            port.byte(PATIENCE)?.ok_or_else(silent)?;
        }
        Ok(piece)
    }

    fn write(&mut self, port: &mut Port, address: usize, row: &[u8]) -> Result<(), String> {
        let piece = self.0.facts().piece;
        for (number, part) in row.chunks(piece).enumerate() {
            let address = address + number * piece;
            let [high, low] = (address as u16).to_be_bytes();
            port.send(&[&[b'W', high, low, part.len() as u8], part].concat())?;
            let answer = port.byte(PATIENCE)?;
            port.rest(REST);
            match answer {
                Some(YES) => {}
                Some(_) => {
                    return Err(format!(
                        "The radio refused what was written at {address:04X}"
                    ));
                }
                None => return Err(format!("The radio went silent at {address:04X}")),
            }
        }
        Ok(())
    }

    fn end(&mut self, port: &mut Port, is_changed: bool) -> Result<(), String> {
        // The BF-T1 begins anew after this and answers with a zero. All is written and checked by then.
        if self.0 == Family::BfT1 && is_changed {
            port.send(b"b")?;
            port.byte(PATIENCE)?;
        }
        Ok(())
    }
}
