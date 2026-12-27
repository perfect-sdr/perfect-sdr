// SPDX-License-Identifier: MPL-2.0

//! Reads the FT8 or FT4 messages in WAV files of one slot each, with 12000 samples per second, 16 bits and one channel.
//!
//! cargo run --release -p perfect-sdr-dsp --example ft8 -- [ft4] slot.wav ...

use std::time::Instant;

use perfect_sdr_dsp::ft8::{Decoder, Protocol};

/// Before the samples.
const HEADER: usize = 44;

fn main() {
    let mut files: Vec<String> = std::env::args().skip(1).collect();
    let protocol = files.first().and_then(|name| Protocol::from_name(name));
    if protocol.is_some() {
        files.remove(0);
    }
    let mut decoder = Decoder::new(protocol.unwrap_or_default());
    for file in files {
        let bytes = std::fs::read(&file).expect("the file can be read");
        let samples = bytes[HEADER.min(bytes.len())..].as_chunks::<2>().0.iter();
        let sound: Vec<f32> = samples
            .map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32_768.0)
            .collect();
        let start = Instant::now();
        let found = decoder.decode(&sound, 0.0);
        println!("{file}: {} in {:.2?}", found.len(), start.elapsed());
        for one in found {
            println!(
                "{:4.0} {:5.1} {:6.0}  {}",
                one.snr, one.late, one.hz, one.message
            );
        }
    }
}
