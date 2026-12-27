// SPDX-License-Identifier: MPL-2.0

//! Files and packets of other programs that are damaged. Nothing of them may end the app.

use perfect_sdr_logbook::{adif, link};

/// Numbers that look random and are the same in every run.
struct Chance(u64);

impl Chance {
    fn below(&mut self, end: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as usize % end.max(1)
    }

    fn damage(&mut self, good: &[u8]) -> Vec<u8> {
        let mut bytes = good.to_vec();
        for _ in 0..=self.below(4) {
            if bytes.is_empty() {
                break;
            }
            let at = self.below(bytes.len());
            let end = (at + 1 + self.below(8)).min(bytes.len());
            match self.below(6) {
                0 => bytes.truncate(at),
                1 => bytes[at..end].fill(0xff),
                2 => bytes[at..end].fill(b'9'),
                3 => drop(bytes.drain(at..end)),
                4 => bytes.extend_from_within(at..end),
                _ => bytes[at] = self.below(256) as u8,
            }
        }
        bytes
    }
}

#[test]
fn packets() {
    let text = |t: &str| [&(t.len() as u32).to_be_bytes()[..], t.as_bytes()].concat();
    let moment = [
        &2_461_399i64.to_be_bytes()[..],
        &78_450_000u32.to_be_bytes(),
        &[2],
        &3600i32.to_be_bytes(),
    ]
    .concat();
    let head = |kind: u32| [0xadbc_cbda_u32, 2, kind].map(u32::to_be_bytes).concat();
    let mut wsjtx = [head(5), text("WSJT-X"), moment.clone()].concat();
    wsjtx.extend(
        [
            text("Q1ABC"),
            text("JO40"),
            14_074_000u64.to_be_bytes().into(),
        ]
        .concat(),
    );
    for field in ["FT8", "-10", "+03", "5W", "ğü", ""] {
        wsjtx.extend(text(field));
    }
    wsjtx.extend(moment);
    let adif = "<CALL:5>Q1ABC <QSO_DATE:8>20261224 <TIME_ON:4>2146 <MODE:3>FT8 <EOR>";
    let logged = [head(12), text("WSJT-X"), text(adif)].concat();
    let xml = "<?xml version=\"1.0\"?><contactinfo><app>N1MM</app><timestamp>2026-12-24 21:46:30</timestamp>\
               <call>Q1ABC</call><rxfreq>352519</rxfreq><mode>CW</mode><ID>f9ff</ID></contactinfo>";
    let mut chance = Chance(0x5dee_ce66_d1ce_4e5b);
    for good in [&wsjtx[..], &logged, xml.as_bytes(), adif.as_bytes()] {
        assert!(link::understand(good).is_some());
        for _ in 0..20_000 {
            let _ = link::understand(&chance.damage(good));
        }
    }
}

#[test]
fn files() {
    let plain = "Made by hand <ADIF_VER:5>3.1.6 <USERDEF1:8:E>QRP_ARCI,{A,B} <EOH>\n<CALL:5>Q1ABC <NAME:5>Jörg \
                 <NAME_INTL:4>Jörg <FREQ:6>14.074 <QSO_DATE:8>20261224 <TIME_ON:6>214630 <MODE:5>PSK31 <EOR>\n\
                 <CALL:5>Q2XYZ <QSO_DATE:8:D>20261225 <TIME_ON:4>0001 <BAND:3>20M <EOR>";
    let xml = "<?xml version=\"1.0\" encoding=\"UTF-8\"?><ADX><HEADER><ADIF_VER>3.1.6</ADIF_VER></HEADER><RECORDS>\
               <RECORD><CALL>Q1ABC</CALL><QSO_DATE>20261224</QSO_DATE><APP PROGRAMID=\"X\" FIELDNAME=\"Y\">1</APP>\
               </RECORD></RECORDS></ADX>";
    let mut chance = Chance(0x1234_5678_9abc_def1);
    for good in [plain, xml] {
        assert!(!adif::read(good.as_bytes()).unwrap().is_empty());
        for _ in 0..10_000 {
            let _ = adif::read(&chance.damage(good.as_bytes()));
        }
    }
    // Lengths that no file has.
    let long = "<CALL:18446744073709551615>Q1ABC <CALL:99999999999999999999999>Q1ABC <EOR>";
    let _ = adif::read(long.as_bytes());
}
