// SPDX-License-Identifier: MPL-2.0

//! Commands for a radio as people type them, and as Ham Radio Deluxe writes them in its macros.
//!
//! | Radio                   | Typed                                        |
//! |-------------------------|----------------------------------------------|
//! | commands of letters     | `MD2` or `MD2;`, several in a line with `;`  |
//! | Ten-Tec                 | `*M1`, and `*Ox01`: bytes in hex after the x |
//! | Icom, older Yaesu       | `06 01`, `0601` or `06-01`                   |

use crate::definition::{Definition, Protocol};
use crate::pattern::{Content, Pattern};

/// What Ten-Tec ends its commands with.
const RETURN: u8 = b'\r';

/// The bytes of a command somebody has typed, one piece for each command.
pub fn typed(radio: &Definition, text: &str) -> Option<Vec<Vec<u8>>> {
    let text = text.trim();
    let bytes: Vec<u8> = match radio.protocol {
        Protocol::Nothing => return None,
        Protocol::Text => {
            if radio.end == RETURN
                && let Some(command) = with_hex(text)
            {
                return Some(vec![command]);
            }
            let mut bytes = text.replace("\\r", "\r").replace("\\n", "\n").into_bytes();
            if bytes.last() != Some(&radio.end) {
                bytes.push(radio.end);
            }
            bytes
        }
        _ => Pattern::read(&text.replace('-', " "), true)
            .ok()?
            .write(&Content::default())
            .filter(|b| !b.is_empty())?,
    };
    Some(match radio.protocol {
        Protocol::Five => {
            let (all, rest) = bytes.as_chunks::<5>();
            if !rest.is_empty() {
                return None;
            }
            all.iter().map(|c| c.to_vec()).collect()
        }
        Protocol::Civ => bytes
            .split(|b| *b == 0xfd)
            .map(|c| match c {
                // With its envelope, as in many lists of commands.
                [0xfe, 0xfe, _, _, content @ ..] => content.to_vec(),
                content => content.to_vec(),
            })
            .filter(|c| !c.is_empty())
            .collect(),
        _ => bytes
            .split_inclusive(|b| *b == radio.end)
            .map(<[u8]>::to_vec)
            .collect(),
    })
}

/// A command of Ten-Tec with bytes in hex after a small x. The end is not written.
fn with_hex(text: &str) -> Option<Vec<u8>> {
    let (letters, digits) = text.split_once('x')?;
    let digits = digits.as_bytes();
    let (pairs, rest) = digits.as_chunks::<2>();
    if !letters.starts_with(['*', '?']) || pairs.is_empty() || !rest.is_empty() {
        return None;
    }
    let digit = |d: u8| char::from(d).to_digit(16);
    let mut command = letters.as_bytes().to_vec();
    for [a, b] in pairs {
        command.push((digit(*a)? * 16 + digit(*b)?) as u8);
    }
    command.push(RETURN);
    Some(command)
}

/// Whether that command makes the radio transmit, or might.
pub fn makes_it_send(radio: &Definition, text: &str) -> bool {
    // What cannot be read might do anything.
    let Some(commands) = typed(radio, text) else {
        return true;
    };
    commands.iter().any(|command| {
        let command = command.to_ascii_uppercase();
        let command = command.trim_ascii_start();
        radio.transmits.iter().any(|t| match radio.protocol {
            Protocol::Five => command.ends_with(t),
            _ => command.starts_with(t),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::definition::definition;

    fn bytes(radio: &str, text: &str) -> Option<Vec<Vec<u8>>> {
        typed(&definition(radio).unwrap(), text)
    }

    /// Everything the manual of Ham Radio Deluxe has as an example.
    #[test]
    fn reads_the_notations_of_ham_radio_deluxe() {
        let one = |b: &[u8]| Some(vec![b.to_vec()]);
        for (text, sent) in [
            ("MD1", "MD1;"),
            ("MD2", "MD2;"),
            ("AG0000", "AG0000;"),
            ("AG0100", "AG0100;"),
            ("FT1", "FT1;"),
            ("FA00050150000", "FA00050150000;"),
        ] {
            assert_eq!(bytes("kenwood-ts-480", text), one(sent.as_bytes()));
            assert_eq!(bytes("elecraft-k3", sent), one(sent.as_bytes()));
        }
        for (text, sent) in [
            ("06-00", &[0x06, 0x00][..]),
            ("06-01", &[0x06, 0x01]),
            ("14-01-00", &[0x14, 0x01, 0x00]),
            ("16-02-02", &[0x16, 0x02, 0x02]),
            ("1A-05-00-31-00", &[0x1a, 0x05, 0x00, 0x31, 0x00]),
            ("1a 05 00 31 07", &[0x1a, 0x05, 0x00, 0x31, 0x07]),
        ] {
            assert_eq!(bytes("icom-ic-7800", text), one(sent), "{text}");
        }
        for (text, sent) in [
            ("*M2", &b"*M2\r"[..]),
            ("*Ox01", b"*O\x01\r"),
            ("*Ox00", b"*O\x00\r"),
            ("*Ux20", b"*U\x20\r"),
            ("*Wx1D", b"*W\x1d\r"),
            ("*Ax00D8", b"*A\x00\xd8\r"),
            // The end may be among the bytes.
            ("*Wx0D", b"*W\r\r"),
        ] {
            assert_eq!(bytes("ten-tec-omni-vii", text), one(sent), "{text}");
        }
        for (text, sent) in [
            ("00-00-00-00-07", [0, 0, 0, 0, 7]),
            ("01-00-00-00-07", [1, 0, 0, 0, 7]),
            ("00-00-00-00-02", [0, 0, 0, 0, 2]),
        ] {
            assert_eq!(bytes("yaesu-ft-817", text), one(&sent), "{text}");
        }
        for (radio, wrong) in [
            ("icom-ic-7300", "MD2;"),
            ("icom-ic-7300", ""),
            ("yaesu-ft-817", "00-07"),
        ] {
            assert_eq!(bytes(radio, wrong), None, "{wrong}");
        }
    }

    #[test]
    fn notices_what_transmits_however_it_is_written() {
        let sends = |radio: &str, text: &str| makes_it_send(&definition(radio).unwrap(), text);
        for (radio, text) in [
            ("kenwood-ts-480", "tx1"),
            ("kenwood-ts-480", "MD2;TX;"),
            ("icom-ic-7300", "1C-00-01"),
            ("icom-ic-7300", "FE FE 94 E0 1C 00 01 FD"),
            ("yaesu-ft-817", "00-00-00-00-08"),
            ("ten-tec-omni-vii", "*Tx0400"),
            ("icom-ic-7300", "nonsense"),
        ] {
            assert!(sends(radio, text), "{text}");
        }
        assert!(!sends("kenwood-ts-480", "MD2"));
        assert!(!sends("icom-ic-7300", "06-01"));
        assert!(!sends("ten-tec-omni-vii", "*Ox01"));
    }
}
