// SPDX-License-Identifier: MPL-2.0

//! Radios with commands of letters that share them with no other maker: what goes out, byte by byte, and what comes back.

use super::*;

/// Answers a command that ends like this with what the function says.
fn answering(
    end: &'static [u8],
    answer: impl Fn(&str) -> Vec<u8> + Send + 'static,
) -> (Brain, Told) {
    let told = Told::default();
    let shared = told.clone();
    let brain = move |heard: &mut Vec<u8>| {
        let mut out = Vec::new();
        while let Some(at) = heard.windows(end.len()).position(|w| w == end) {
            let command: Vec<u8> = heard.drain(..at + end.len()).collect();
            shared.lock().unwrap().push(command.clone());
            out.extend(answer(&String::from_utf8_lossy(&command[..at])));
        }
        out
    };
    (Box::new(brain), told)
}

/// Connects and waits until the radio has said these values too.
fn connected(id: &str, brain: Brain, values: &[&str]) -> (Rig, Status) {
    let rig = Rig::connect(serve(id, brain));
    let status = wait(&rig, |s| {
        let level = s.level.is_some() || !values.contains(&"s");
        let has = |v: &&str| *v == "s" || s.values.contains_key(*v);
        s.settled && level && values.iter().all(has)
    });
    assert_eq!(status.connection, Connection::Connected, "{id}");
    (rig, status)
}

fn like(status: &Status) -> Option<Mode> {
    status.mode.as_ref().and_then(|m| m.like)
}

#[test]
fn receivers_and_radios_of_jrc() {
    let state = |command: &str| match command {
        "I1" | "I" => b"I012071000000\r".to_vec(),
        "M" => b"M100\r".to_vec(),
        "Q" => b"Q0\r".to_vec(),
        _ => Vec::new(),
    };
    let (brain, told) = answering(b"\r", state);
    let (rig, status) = connected("jrc-nrd-535", brain, &["s", "filter", "busy"]);
    assert_eq!(status.frequency, Some(7.1e6));
    assert_eq!((like(&status), status.level), (Some(Mode::Usb), Some(0.0)));
    assert_eq!((status.values["filter"], status.values["busy"]), (1.0, 1.0));
    assert_eq!(told.lock().unwrap()[0], b"H1\r");
    rig.set_frequency(14_195_500.0);
    rig.set_mode_named("LSB");
    rig.set("shift", -300.0).unwrap();
    rig.set("width", 1500.0).unwrap();
    rig.set("memory", 7.0).unwrap();
    wait(&rig, |_| has(&told, b"C007\r"));
    for command in [&b"F14195500\r"[..], b"D3\r", b"P-0300\r", b"W1500\r"] {
        assert!(has(&told, command), "{command:?}");
    }
    drop(rig);
    let end = Instant::now() + Duration::from_secs(5);
    while !has(&told, b"H0\r") {
        assert!(Instant::now() < end, "its knobs stay locked");
        std::thread::sleep(Duration::from_millis(5));
    }

    let (brain, told) = answering(b"\r", state);
    let (rig, status) = connected("jrc-jst-245", brain, &[]);
    assert_eq!(
        (status.frequency, like(&status)),
        (Some(7.1e6), Some(Mode::Usb))
    );
    assert!(!status.portrait.keys);
    rig.set_frequency(7_050_000.0);
    wait(&rig, |_| has(&told, b"F07050000A\r"));
}

#[test]
fn an_alinco() {
    let (brain, told) = answering(b"\r", |command| match command {
        "AL3H" => b"AL3H000000100000710000000000000000\r".to_vec(),
        _ => Vec::new(),
    });
    let (rig, status) = connected("alinco-dx-77", brain, &[]);
    assert_eq!(
        (status.frequency, like(&status)),
        (Some(7.1e6), Some(Mode::Usb))
    );
    rig.set_frequency(14_050_000.0);
    rig.set_mode_named("CW-L");
    // The mode goes first if the frequency still waits.
    wait(&rig, |_| {
        has(&told, b"AL2G2\r") && has(&told, b"AL0B0014050000\r")
    });
}

#[test]
fn a_pcr_1000() {
    let (brain, told) = answering(b"\r\n", |command| {
        match command {
            "H1?" => "H101\r\n",
            "I1?" => "I190\r\n",
            "I0?" => "I007\r\n",
            _ => "G000\r\n",
        }
        .into()
    });
    let rig = Rig::connect(serve("icom-pcr-1000", brain));
    let status = wait(&rig, |s| s.level.is_some() && s.values.contains_key("busy"));
    // It does not say where it is.
    assert_eq!((status.frequency, status.level), (None, Some(0.0)));
    assert_eq!(status.values["busy"], 1.0);
    rig.set_frequency(100_300_000.0);
    wait(&rig, |_| has(&told, b"K00100300000050200\r\n"));
    // Each of the three goes out together with the other two.
    rig.set_mode_named("WFM");
    rig.set("filter", 4.0).unwrap();
    wait(&rig, |_| has(&told, b"K00100300000060400\r\n"));
    rig.set("af", 50.0).unwrap();
    rig.set("nr", 16.0).unwrap();
    wait(&rig, |_| has(&told, b"J8210\r\n"));
    assert!(has(&told, b"J4080\r\n"));
    let told = told.lock().unwrap();
    assert_eq!(told[1..3], [b"H101\r\n".to_vec(), b"G300\r\n".to_vec()]);
}

#[test]
fn an_eagle_and_an_argonaut() {
    for (id, cw) in [
        ("ten-tec-eagle", &b"*RMM2\r"[..]),
        ("ten-tec-argonaut-vi", b"*RMM3\r"),
    ] {
        let (brain, told) = answering(b"\r", |command| {
            match command {
                "?AF" => "@AF07100000\r",
                "?BF" => "@BF07150000\r",
                "?RMM" => "@RMM1\r",
                "?KV" => "@KVAAB\r",
                "?S" => "@SRM-73\r",
                "?RMNN" => "@RMNN4\r",
                "?RMP" => "@RMP-250\r",
                c if c.starts_with('?') => "Z\r",
                _ => "",
            }
            .into()
        });
        let (rig, status) = connected(id, brain, &["s", "split", "nr", "shift"]);
        assert_eq!(
            (status.frequency, like(&status)),
            (Some(7.1e6), Some(Mode::Lsb))
        );
        assert_eq!((status.level, status.values["split"]), (Some(0.0), 1.0));
        assert_eq!((status.values["nr"], status.values["shift"]), (4.0, -250.0));
        rig.set_mode_named("CW");
        rig.set("notch", 1.0).unwrap();
        wait(&rig, |_| has(&told, b"*RMNA1\r"));
        assert!(has(&told, cw), "{id}");
    }
}

#[test]
fn a_jupiter() {
    let (brain, told) = ten_tec(
        &[
            ("A", &7_100_000u32.to_be_bytes()),
            ("B", &7_150_000u32.to_be_bytes()),
            ("M", b"21"),
            ("S", b"0900"),
            ("W", &[15]),
            ("K", &[5, 1, 0]),
            ("P", &(-1000i16).to_be_bytes()),
            ("G", b"3"),
            ("V", b""),
        ],
        "",
        &["R", "S"],
    );
    let (rig, status) = connected(
        "ten-tec-jupiter",
        brain,
        &["width", "shift", "nb", "notch", "nr"],
    );
    assert_eq!(
        (status.frequency, like(&status)),
        (Some(7.1e6), Some(Mode::Lsb))
    );
    let values = &status.values;
    assert_eq!((values["width"], values["shift"]), (2400.0, -1000.0));
    assert_eq!(
        (values["nb"], values["notch"], values["nr"]),
        (5.0, 1.0, 0.0)
    );
    assert!(!status.portrait.keys);
    rig.set("width", 500.0).unwrap();
    rig.set("shift", 1000.0).unwrap();
    wait(&rig, |_| has(&told, b"*P\x03\xe8\r"));
    assert!(has(&told, b"*W\x1d\r"));
}

#[test]
fn an_omni_vii_in_its_remote_mode() {
    let (brain, told) = ten_tec(
        &[
            ("A", &7_100_000u32.to_be_bytes()),
            ("B", &7_150_000u32.to_be_bytes()),
            ("M", b"22"),
            ("N", &[0]),
            ("S", b"0900"),
            ("V", b""),
            ("C1X", &[127, 0, 0]),
            // The number 45 is the character "-".
            ("C1G", &[45]),
            ("C1T", &[5, 2]),
            ("C2L", &[40]),
        ],
        "",
        &["T", "C2A", "C2K"],
    );
    let (rig, status) = connected(
        "ten-tec-omni-vii-remote",
        brain,
        &["power", "tone_hz", "roofing", "speed"],
    );
    let values = &status.values;
    assert_eq!((values["power"], values["tone_hz"]), (100.0, 45.0));
    assert_eq!((values["roofing"], values["speed"].round()), (5.0, 20.0));
    rig.set("tone_hz", 32.0).unwrap();
    rig.set("power", 50.0).unwrap();
    wait(&rig, |_| has(&told, b"*C1X\x40\r"));
    assert!(has(&told, b"*C1G\x20\r"));
}

/// Its state is one byte without the command in front, which is not what other radios on this bus do.
#[test]
fn an_omni_vi() {
    let told = Told::default();
    let shared = told.clone();
    let mut state = 0b0100_0001u8;
    let brain: Brain = Box::new(move |heard| {
        let mut out = Vec::new();
        while let Some(end) = heard.iter().position(|b| *b == 0xfd) {
            let frame: Vec<u8> = heard.drain(..=end).collect();
            out.extend(&frame);
            let command = &frame[4..end];
            shared.lock().unwrap().push(command.to_vec());
            let answer = match command {
                [0x03] => vec![0x03, 0, 0, 0x10, 0x07],
                [0x04] => vec![0x04, 0, 2],
                [0x17] => vec![state],
                [0x16, on] => {
                    state = if *on == 1 { state | 4 } else { state & !4 };
                    vec![0xfb]
                }
                [0x05 | 0x06 | 0x07 | 0x08 | 0x0f, ..] => vec![0xfb],
                _ => vec![0xfa],
            };
            out.extend([&[0xfe, 0xfe, 0xe0, 0x04], answer.as_slice(), &[0xfd]].concat());
        }
        out
    });
    let (rig, status) = connected("ten-tec-omni-vi", brain, &["split", "lock", "rit"]);
    assert_eq!(
        (status.frequency, like(&status)),
        (Some(7.1e6), Some(Mode::Lsb))
    );
    let values = &status.values;
    assert_eq!(
        (values["split"], values["lock"], values["rit"]),
        (1.0, 1.0, 0.0)
    );
    rig.set_frequency(14_035_670.0);
    rig.set("memory", 42.0).unwrap();
    wait(&rig, |_| has(&told, &[0x08, 0x42]));
    assert!(has(&told, &[0x05, 0x70, 0x56, 0x03, 0x14]));
    rig.allow_sending(true);
    rig.key(true, false).unwrap();
    wait(&rig, |s| s.sending);
    rig.key(false, false).unwrap();
    wait(&rig, |s| !s.sending);
    assert!(has(&told, &[0x16, 0x01]) && has(&told, &[0x16, 0x02]));
}

#[test]
fn a_perseus_and_an_ic_f8101() {
    let (brain, told) = civ(
        0xe1,
        &[
            (&[0x03], &[0, 0, 0x10, 0x07, 0]),
            (&[0x04], &[2, 1]),
            (&[0x15, 0x02], &[0x01, 0x01]),
            (&[0x70, 0x0a], &[0]),
            (&[0x70, 0x06], &[0]),
        ],
    );
    let (rig, status) = connected("microtelecom-perseus", brain, &["s"]);
    assert_eq!(
        (like(&status), status.level.map(f32::round)),
        (Some(Mode::Am), Some(0.0))
    );
    rig.set("af", 100.0).unwrap();
    rig.set("nb", 3.0).unwrap();
    wait(&rig, |_| has(&told, &[0x70, 0x06, 0x03]));
    assert!(has(&told, &[0x70, 0x0a, 250]));

    let (brain, told) = civ(
        0x8a,
        &[
            (&[0x03], &[0, 0, 0x10, 0x07, 0]),
            (&[0x1a, 0x34], &[0, 0x19]),
            (&[0x1a, 0x35], &[]),
            (&[0x1a, 0x36], &[]),
            (&[0x1a, 0x37], &[0, 0]),
            (&[0x1c, 0x00], &[0]),
            (&[0x1a, 0x05, 0x03, 0x06], &[0, 3]),
        ],
    );
    let (rig, status) = connected("icom-ic-f8101", brain, &["agc"]);
    assert_eq!(
        status.mode.as_ref().map(|m| m.name.as_str()),
        Some("USB-D1")
    );
    assert_eq!(status.values["agc"], 3.0);
    rig.set_frequency(5_258_500.0);
    rig.set_mode_named("CW");
    rig.set("agc", 1.0).unwrap();
    wait(&rig, |_| has(&told, &[0x1a, 0x05, 0x03, 0x06, 0, 1]));
    assert!(has(&told, &[0x1a, 0x35, 0, 0x85, 0x25, 0x05, 0]));
    assert!(has(&told, &[0x1a, 0x36, 0, 3]));
}

#[test]
fn a_sienna() {
    let (brain, told) = letters(
        &[
            ("ID", "710"),
            ("FA", "00007100000"),
            ("FB", "00007150000"),
            ("MD", "6"),
            ("FT", "0"),
            ("SM", "0008"),
            ("AC", "011"),
            ("MC", " 12"),
            ("IS", "-0200"),
        ],
        &["TX", "RX"],
    );
    let (rig, status) = connected("dzkit-sienna", brain, &["s", "tuner", "memory", "shift"]);
    assert_eq!((status.level, like(&status)), (Some(0.0), Some(Mode::Usb)));
    let values = &status.values;
    assert_eq!(
        (values["tuner"], values["memory"], values["shift"]),
        (1.0, 12.0, -200.0)
    );
    rig.set("tuner", 0.0).unwrap();
    rig.set("memory", 13.0).unwrap();
    wait(&rig, |_| has(&told, b"MC 13;"));
    assert!(has(&told, b"AC 00;"));
}
