// SPDX-License-Identifier: MPL-2.0

//! Lines of a DX cluster that are damaged. Nothing of them may end the app.

use perfect_sdr_cluster::{is_call, read_line, reference_in};

#[test]
fn lines() {
    let good = [
        "DX de Q1ABC:     14025.0  Q2XYZ        CQ POTA DE-0123 21 dB 25 WPM CQ      1846Z JO40",
        "  7005.0 Q2XYZ       24-Dec-2026 2146Z  Jörg ğü                  <Q1ABC>",
        "DX de Q1ABC-#:   1e999  Q2XYZ  \u{7}\u{7} 9999Z",
    ];
    let letters: Vec<char> = "DXdeQ1/-#:.0129 Z<>ğü\u{7}\t".chars().collect();
    let mut chance = 0x5dee_ce66_d1ce_4e5b_u64;
    let mut below = |end: usize| {
        chance ^= chance << 13;
        chance ^= chance >> 7;
        chance ^= chance << 17;
        (chance >> 16) as usize % end.max(1)
    };
    for round in 0..100_000 {
        let mut line: Vec<char> = good[round % good.len()].chars().collect();
        for _ in 0..below(6) {
            let at = below(line.len());
            match below(4) {
                0 => line.truncate(at),
                1 => drop(line.drain(..at)),
                2 => line.insert(at, letters[below(letters.len())]),
                _ if at < line.len() => line[at] = letters[below(letters.len())],
                _ => {}
            }
        }
        let line: String = line.into_iter().collect();
        if let Some(spot) = read_line(&line, 1.8e9) {
            assert!(spot.frequency.is_finite(), "{line}");
        }
        let _ = (is_call(&line), reference_in(&line));
    }
}
