// SPDX-License-Identifier: MPL-2.0

//! Programs that speak to Ham Radio Deluxe.

mod desk;

use desk::{Program, Station};
use perfect_sdr_serve::Way;

fn ask(program: &mut Program, text: &str) -> String {
    let text: Vec<u8> = text
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    let mut message = Vec::new();
    for number in [16 + text.len() as u32, 0x1234_ABCD, 0xABCD_1234, 0] {
        message.extend(number.to_le_bytes());
    }
    message.extend(text);
    program.send(message);
    let size = |h: &[u8]| Some(u32::from_le_bytes(h.get(..4)?.try_into().ok()?) as usize);
    let answer = program.hear(|h| size(h).filter(|s| h.len() >= *s));
    assert_eq!(
        answer[4..12],
        [0xCD, 0xAB, 0x34, 0x12, 0x34, 0x12, 0xCD, 0xAB]
    );
    let units: Vec<u16> = answer[16..]
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let (last, text) = units.split_last().unwrap();
    assert_eq!(*last, 0);
    String::from_utf16(text).unwrap()
}

/// In the order of the traces that users of WSJT-X have sent to its mailing list.
#[test]
fn wsjt_x_connects_and_transmits() {
    let station = Station::new("icom-ic-7300");
    let server = station.serve(Way::Hrd);
    let mut p = Program::connect(&server);
    let context = ask(&mut p, "get context");
    assert!(ask(&mut p, "get id").starts_with("Ham Radio Deluxe"));
    assert!(ask(&mut p, "get version").starts_with("v6."));
    let radios = ask(&mut p, "get radios");
    let (number, name) = radios.split_once(':').unwrap();
    assert_eq!(
        (number, ask(&mut p, "get radio")),
        (context.as_str(), name.into())
    );
    assert_eq!(ask(&mut p, "get vfo-count"), "2");
    let buttons = ask(&mut p, "get buttons");
    let buttons: Vec<&str> = buttons.split(',').collect();
    for button in ["TX", "Split", "Noise blanker"] {
        assert!(buttons.contains(&button), "{buttons:?}");
    }
    let dropdowns = ask(&mut p, "get dropdowns");
    assert!(dropdowns.starts_with("Mode,"), "{dropdowns}");
    for name in dropdowns.split(',') {
        let list = ask(&mut p, &format!("get dropdown-list {{{name}}}"));
        assert!(list.contains(','), "{name}: {list}");
    }
    let modes = ask(&mut p, "get dropdown-list {Mode}");
    let data = modes.split(',').position(|m| m == "DIG-U").unwrap();
    for slider in ask(&mut p, "get sliders").split(',') {
        let range = ask(&mut p, &format!("get slider-range {name} {slider}"));
        let (low, high) = range.split_once(',').unwrap();
        assert!(
            low.parse::<f64>().unwrap() < high.parse().unwrap(),
            "{slider}"
        );
    }

    // From here on with the number of the radio. It finds out what steps the radio can be tuned in.
    for hz in [14_074_055, 14_074_000] {
        assert_eq!(
            ask(&mut p, &format!("[{context}] set frequency-hz {hz}")),
            "OK"
        );
        assert_eq!(
            ask(&mut p, &format!("[{context}] get frequency")),
            hz.to_string()
        );
    }
    assert_eq!(ask(&mut p, "[1] get dropdown-text {Mode}"), "Mode: USB");
    assert_eq!(
        ask(&mut p, &format!("[1] set dropdown Mode DIG-U {data}")),
        "OK"
    );
    assert_eq!(ask(&mut p, "[1] get dropdown-text {Mode}"), "Mode: DIG-U");
    assert_eq!(ask(&mut p, "[1] set button-select Split 1"), "OK");
    assert_eq!(ask(&mut p, "[1] get button-select Split"), "1");
    assert_eq!(
        ask(&mut p, "[1] set frequencies-hz 14074000 14075500"),
        "OK"
    );
    assert_eq!(ask(&mut p, "[1] get frequencies"), "14074000-14075500");
    assert_eq!(ask(&mut p, "[1] get button-select TX"), "0");
    assert_eq!(ask(&mut p, "[1] set button-select TX 1"), "ERROR");
    station.allow();
    assert_eq!(ask(&mut p, "[1] set button-select TX 1"), "OK");
    assert_eq!(ask(&mut p, "[1] get button-select TX"), "1");
    station.until("keyed", |s| s.keyed);
    assert_eq!(ask(&mut p, "[1] set button-select TX 0"), "OK");
    station.until("let go", |s| !s.sending);
    // As JTDX does it, with the sound of the computer.
    assert_eq!(ask(&mut p, "[1] set button-select TX~Data 1"), "OK");
    station.until("keyed", |s| s.keyed);
    drop(p);
    station.until("let go", |s| !s.sending);
}

#[test]
fn the_words_of_its_manual() {
    let station = Station::new("icom-ic-7300");
    let server = station.serve(Way::Hrd);
    let mut p = Program::connect(&server);
    let radio = ask(&mut p, "Get Radio");
    for (command, answer) in [
        ("Get Contexts", "1"),
        ("Set Frequency-Hz 7100000", "OK"),
        ("Get Frequency", "7100000"),
        ("Set Dropdown {AGC} Slow 2", "OK"),
        ("Get Dropdown-Text {AGC}", "AGC: Slow"),
        ("Set Dropdown AGC Fast", "OK"),
        ("Get Dropdown-Text AGC", "AGC: Fast"),
        ("Set Button-Select {Noise blanker} 1", "OK"),
        ("Get Button-Select Noise~blanker", "1"),
        ("Set Frequency-Hz 5", "ERROR"),
        ("Set Dropdown Mode Nonsense", "ERROR"),
        ("Get Nonsense", ""),
        ("Dance", "ERROR"),
    ] {
        assert_eq!(ask(&mut p, command), answer, "{command}");
    }
    assert_eq!(
        ask(&mut p, &format!("Set Slider-Pos {radio} Power 30")),
        "OK"
    );
    let position = ask(&mut p, &format!("Get Slider-Pos {radio} Power"));
    assert_eq!(position, "30,30");
}

#[test]
fn older_programs_send_lines() {
    let station = Station::new("icom-ic-7300");
    let server = station.serve(Way::Hrd);
    let mut p = Program::connect(&server);
    p.send("get context\r");
    assert_eq!(p.until("\r"), "1\r");
    p.send("[1] set frequency-hz 3573000\r\n[1] get frequency\r\n");
    assert_eq!(p.until("OK\r"), "OK\r");
    assert_eq!(p.until("\r"), "3573000\r");
    // Neither the one nor the other.
    let mut noise = Program::connect(&server);
    noise.send([0; 32]);
    assert!(noise.is_closed());
}
