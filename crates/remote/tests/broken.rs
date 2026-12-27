// SPDX-License-Identifier: MPL-2.0

//! Messages that are damaged or made up by somebody who means no good. Nothing of them may end the app.

use perfect_sdr_remote::{About, Decoder, Message, View, Wave};

/// Numbers that look random and are the same in every run.
struct Chance(u64);

impl Chance {
    fn below(&mut self, end: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as usize % end.max(1)
    }
}

#[test]
fn messages() {
    let small = Wave::Small {
        every: 2,
        start: -5,
        step: 40,
        codes: vec![0x7f; 60],
    };
    let view = View {
        center: 14.1e6,
        sample_rate: 960_000,
        levels: vec![-90.0; 64],
    };
    let mut all = vec![
        Message::About(About {
            name: "Shack".into(),
            version: "1".into(),
            ..Default::default()
        })
        .bytes(),
        Message::Speak(small).bytes(),
        Message::Speak(Wave::Plain(vec![9; 60])).bytes(),
        Message::Speak(Wave::Silence(65_535)).bytes(),
        Message::View(view).bytes(),
        Message::End(true).bytes(),
    ];
    // Every kind there may be, with something that is right in form and wrong in all else.
    for kind in 0..=255u8 {
        for text in [
            "{}",
            "[]",
            "null",
            "{\"number\":-1,\"frequency\":1e308,\"center\":null,\"mode\":\"\"}",
        ] {
            all.push([&[kind], text.as_bytes()].concat());
        }
    }
    let mut chance = Chance(0x5dee_ce66_d1ce_4e5b);
    let mut decoder = Decoder::default();
    let mut sound = Vec::new();
    for round in 0..200_000 {
        let mut bytes = all[round % all.len()].clone();
        if round >= all.len() {
            for _ in 0..=chance.below(4) {
                let at = chance.below(bytes.len());
                match chance.below(3) {
                    0 => bytes[at] = chance.below(256) as u8,
                    1 => bytes[at] = 0xff,
                    _ => bytes.truncate(at.max(1)),
                }
            }
        }
        if let Ok(Message::Speak(wave)) = Message::read(&bytes) {
            sound.clear();
            decoder.decode(&wave, &mut sound);
            assert!(sound.iter().all(|x| x.is_finite()));
        }
    }
    assert!(Message::read(&[]).is_err());
}
