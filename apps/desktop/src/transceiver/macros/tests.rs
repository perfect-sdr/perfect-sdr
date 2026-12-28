// SPDX-License-Identifier: MPL-2.0

//! No file of Ham Radio Deluxe was at hand. These are made up in the forms its guides and forums describe the parts in.

use perfect_sdr_rig::definition;

use super::hrd::{Became, Found, decoded, files_in, radio_of, read, step};
use super::*;

fn found(name: &str, group: &str, about: &str, lines: &[&str]) -> Found {
    Found {
        name: name.into(),
        group: group.into(),
        about: about.into(),
        lines: lines.iter().map(|l| l.to_string()).collect(),
    }
}

#[test]
fn old_macros_are_for_all_radios() {
    let all = read_all(r#"[["Low power","PC005;"],["Broken"],{"name":""},7]"#);
    let old = Macro {
        name: "Low power".into(),
        steps: "PC005;".into(),
        button: true,
        ..Default::default()
    };
    assert_eq!(all, [old.clone()]);
    assert_eq!(read_all(&write_all(&all).to_string()), [old]);
    assert!(read_all("").is_empty() && read_all("nonsense").is_empty());
}

#[test]
fn sections_columns_names_and_xml_are_read() {
    let macros = [
        found(
            "50.150 MHz USB",
            "Macros: Simple",
            "Change frequency",
            &["Dropdown Button: Mode: USB", "Frequency: 50.150.000"],
        ),
        found("20M PSK", "Macros: PSK", "", &["Frequency: 14.070.000"]),
    ];
    let sections = "[50.150 MHz USB]\r\nGroup=Macros: Simple\r\nDescription=Change frequency\r\n\
        Entry1=Dropdown Button: Mode: USB\r\nEntry2=Frequency: 50.150.000\r\n\r\n\
        [20M PSK]\r\nGroup=Macros: PSK\r\nEntry1=Frequency: 14.070.000\r\n";
    assert_eq!(read(sections), macros);
    let counted = "[Macros]\nCount=2\nTitle1=50.150 MHz USB\nGroup1=Macros: Simple\nDescription1=Change frequency\n\
        Command1=Dropdown Button: Mode: USB|Frequency: 50.150.000\nTitle2=20M PSK\nGroup2=Macros: PSK\n\
        Command2=Frequency: 14.070.000\n";
    assert_eq!(read(counted), macros);
    let named = "Group: Macros: Simple\nTitle: 50.150 MHz USB\nDescription: Change frequency\n\
        Dropdown Button: Mode: USB\nFrequency: 50.150.000\n\
        Group: Macros: PSK\nTitle: 20M PSK\nFrequency: 14.070.000\n";
    assert_eq!(read(named), macros);
    let xml = "<?xml version=\"1.0\"?><Macros><Macro Title=\"50.150 MHz USB\" Group=\"Macros: Simple\" \
        Description=\"Change frequency\"><Entry>Dropdown Button: Mode: USB</Entry><Entry>Frequency: 50.150.000</Entry>\
        </Macro><Macro><Title>20M PSK</Title><Group>Macros: PSK</Group>\
        <Command>Frequency: 14.070.000</Command></Macro></Macros>";
    assert_eq!(read(xml), macros);

    let commands = [
        found("USB", "", "Set the mode", &["# Set mode to USB.", "MD2"]),
        found("Slow", "", "", &["AG0000", "@ 250", "AG0100"]),
    ];
    let titled = "Title\tCAT Command\tDescription\nUSB\t# Set mode to USB.\\nMD2\tSet the mode\nSlow\tAG0000|@ 250|AG0100\t\n";
    assert_eq!(read(titled), commands);
    let plain = "USB\t# Set mode to USB.\\nMD2\tSet the mode\nSlow\tAG0000|@ 250|AG0100\n";
    assert_eq!(read(plain), commands);

    // An entry with its own title is no macro.
    let xml = "<List><Item><Title>Low</Title><Entries><E Type=\"Advanced / Slider\" Title=\"RF Power\" Value=\"5\"/>\
        <E Type=\"Delay\" Value=\"100\"/></Entries></Item></List>";
    let low = found(
        "Low",
        "",
        "",
        &["Advanced / Slider\tRF Power\t5", "Delay\t100"],
    );
    assert_eq!(read(xml), [low]);
    assert!(read("").is_empty() && read("<broken").is_empty() && read("[Empty]\n").is_empty());
}

#[test]
fn every_way_of_writing_letters_is_read() {
    let text = "[Ger\u{e4}t]\r\nMD2\r\n";
    let wide = |order: fn(u16) -> [u8; 2]| text.encode_utf16().flat_map(order).collect::<Vec<u8>>();
    let little = wide(u16::to_le_bytes);
    let latin: Vec<u8> = text.chars().map(|c| c as u8).collect();
    for bytes in [
        text.as_bytes().to_vec(),
        [&[0xef, 0xbb, 0xbf], text.as_bytes()].concat(),
        [&[0xff, 0xfe], &little[..]].concat(),
        little.clone(),
        [&[0xfe, 0xff], &wide(u16::to_be_bytes)[..]].concat(),
        latin,
    ] {
        assert_eq!(decoded(&bytes), text);
    }
}

#[test]
fn fields_become_steps() {
    let radio = definition("icom-ic-7300").unwrap();
    let controls = radio.controls();
    let modes: Vec<String> = radio.modes.iter().map(|m| m.0.clone()).collect();
    let became = |line: &str| step(line, Some(&controls), &modes);
    for (line, wanted) in [
        ("Dropdown Button\t\tMode : USB", "mode USB"),
        ("1\tDropdown Button\t\tMode : USB", "mode USB"),
        (
            "0\tDropdown Button\t\tMode : USB",
            "# Was off: Dropdown Button  Mode : USB",
        ),
        ("Dropdown Button: Mode: usb", "mode USB"),
        ("Set dropdown Main~Mode USB 1", "mode USB"),
        ("DROP Mode=LSB", "mode LSB"),
        ("MODE CW", "mode CW"),
        ("Frequency\t\t14.235.000", "frequency 14.235000 MHz"),
        ("Frequency 1", ""),
        ("Set frequency-hz 14070000", "frequency 14.070000 MHz"),
        ("FREQ 14070000", "frequency 14.070000 MHz"),
        ("Standard Button, NB: Switch ON", "nb on"),
        ("Standard Button\tNR\tOFF", "nr off"),
        ("Standard Button\tNB\tAlways", "nb toggle"),
        ("Set button-select NB 1", "nb on"),
        ("BUTN Split=on", "split on"),
        ("Standard Button, TX: Switch ON", "transmit on"),
        ("Dropdown Button: AGC: fast", "agc Fast"),
        ("Delay (millisecs)\t100", "@ 100"),
        ("06-01", "06-01"),
        ("# text", "# text"),
        ("@ 250", "@ 250"),
    ] {
        match wanted {
            "" => assert!(matches!(became(line), Became::Nothing(_)), "{line}"),
            _ => assert_eq!(became(line), Became::Step(wanted.into()), "{line}"),
        }
    }
    let unsure = |step: &str| Became::Unsure(step.into());
    assert_eq!(became("Advanced / Slider: RF Power: 5"), unsure("power 5"));
    assert_eq!(
        became("Set slider-pos IC-7300 AF~gain 20 // AF gain = 20"),
        unsure("af 20")
    );
    for line in [
        "Dropdown Button: Mode: USER-U",
        "Band Layout: 160m-10m (Region1)",
        "Advanced / Slider: AF gain: 200",
        "Standard Button: Coffee: ON",
        "Dropdown Button: AGC: sometimes",
        "center-on 1300",
        "something else",
    ] {
        assert!(
            matches!(became(line), Became::Nothing(_)),
            "{line}: {:?}",
            became(line)
        );
    }
    // Without a radio only what some radio has counts.
    assert_eq!(
        step("Standard Button: NB: ON", None, &[]),
        Became::Step("nb on".into())
    );
    assert!(matches!(
        step("Dropdown Button: AGC: sometimes", None, &[]),
        Became::Nothing(_)
    ));
}

#[test]
fn files_tell_their_radio_and_are_found() {
    assert_eq!(radio_of("HRD Macros - TS-480.txt"), Some("TS-480"));
    let place = r"C:\Users\x\AppData\Roaming\HRDLLC\Ham Radio Deluxe\HRD Custom Defs - IC-7300.txt";
    assert_eq!(radio_of(place), Some("IC-7300"));
    for other in [
        "HRD Logbook - x.txt",
        "HRD Macros.txt",
        "HRD Macros - .txt",
        "",
    ] {
        assert_eq!(radio_of(other), None, "{other}");
    }
    let folder = std::env::temp_dir().join(format!("perfect-sdr-hrd-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    for name in [
        "HRD Macros - TS-480.txt",
        "HRD Bands 02.txt",
        "HRD Macros - TS-480.bak",
    ] {
        std::fs::write(folder.join(name), "MD2").unwrap();
    }
    let all = files_in([folder.join("missing"), folder.clone()]);
    assert_eq!(all, [folder.join("HRD Macros - TS-480.txt")]);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn nothing_that_transmits_is_in_a_snapshot() {
    for name in ["ptt", "vox", "tune", "tuner", "break_in"] {
        assert!(can_send(name), "{name}");
    }
    assert!(!can_send("nb") && !can_send("power"));
}

#[test]
fn bytes_are_spelled() {
    let (hex, text) = spelled(b"FA;\r\xfd");
    assert_eq!((hex.as_str(), text.as_str()), ("46 41 3B 0D FD", "FA;.."));
}
