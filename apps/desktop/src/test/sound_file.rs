// SPDX-License-Identifier: MPL-2.0

//! SSTV pictures out of a sound file from anywhere, without any radio.

use std::path::Path;

use gpui::TestAppContext;
use perfect_sdr_dsp::sstv::Mode;
use perfect_sdr_dsp::sstv::test_signal::{picture, sound};
use serde_json::json;

use super::{Device, Running};
use crate::commands::Outcome;
use crate::sstv::from_file::OPEN;

/// A WAV file with 16 bits as a phone or another program writes it, with the sound at the left only.
fn wav(path: &Path, sound: &[f32]) {
    let mut data = Vec::new();
    for x in sound {
        data.extend(((x * 32_767.0) as i16).to_le_bytes());
        data.extend(0i16.to_le_bytes());
    }
    let mut file = b"RIFF".to_vec();
    file.extend((36 + data.len() as u32).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16u32.to_le_bytes());
    file.extend(1u16.to_le_bytes());
    file.extend(2u16.to_le_bytes());
    file.extend(48_000u32.to_le_bytes());
    file.extend(192_000u32.to_le_bytes());
    file.extend(4u16.to_le_bytes());
    file.extend(16u16.to_le_bytes());
    file.extend(b"data");
    file.extend((data.len() as u32).to_le_bytes());
    file.extend(data);
    std::fs::write(path, file).unwrap();
}

#[gpui::test]
fn pictures_come_out_of_a_sound_file(cx: &mut TestAppContext) {
    let mut app = Running::start_new(cx, Device::Computer);
    app.call("show", json!({"screen": "SSTV"}));
    assert!(app.state()["radios"].as_array().is_none_or(Vec::is_empty));
    assert_eq!(app.state()["sstv_sound_file"], json!(null));
    assert_eq!(app.look(|s| s.shown_picture().source), Some("No radio"));

    let quiet = vec![0.0; 24_000];
    let one = |mode: Mode| sound(mode, &picture(mode), 0.0, 0.0);
    let two = [
        quiet.clone(),
        one(Mode::Robot36),
        quiet.clone(),
        one(Mode::Martin2),
        quiet,
    ]
    .concat();
    let path = app.home.join("from a phone.wav");
    wav(&path, &two);
    let answer = app.call("sstv", json!({"sound_file": path}));
    assert_eq!(answer["sound_file"]["file"], "from a phone.wav");
    assert_eq!(answer["sound_file"]["reading"], true);
    assert!(app.look(|s| s.is_reading_sound_file()));
    let (source, title) = app.look(|s| {
        let shown = s.shown_picture();
        (shown.source, shown.title)
    });
    assert_eq!(source, Some("Sound file"));
    assert!(title.starts_with("Reading"), "{title}");

    let state = app.until("the file is not read", |s| {
        s["sstv_sound_file"]["reading"] == false
    });
    let file = &state["sstv_sound_file"];
    assert_eq!(file["error"], json!(null), "{file:#}");
    assert_eq!(file["read_percent"], 100.0, "{file:#}");
    let seconds = file["sound_seconds"].as_f64().unwrap();
    assert!((seconds - 96.5).abs() < 1.5, "{seconds}");
    let names: Vec<&str> = file["pictures"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n.as_str().unwrap())
        .collect();
    assert_eq!(names.len(), 2, "{file:#}");
    assert!(names[0].ends_with("_0Hz_Robot36.png"), "{names:?}");
    assert!(names[1].ends_with("_0Hz_Martin2.png"), "{names:?}");
    // The newest first, like the received ones.
    let saved = &state["saved_pictures"];
    assert_eq!(saved, &json!([names[1], names[0]]));
    let notice = app.look(|s| s.notice.clone()).unwrap().0;
    assert!(notice.contains("2 pictures found in"), "{notice}");
    // The last one is shown.
    app.wait(0.2);
    let shown = app.look(|s| s.shown_picture());
    assert_eq!(shown.title, "Saved picture");
    assert_eq!(shown.source, Some("Saved picture"));
    assert_eq!(shown.note, names[1]);

    let Ok(Outcome::Image(Some(png), _)) = app.run("sstv", json!({"picture": names[0]})) else {
        panic!("no picture");
    };
    let got = image::load_from_memory(&png).unwrap().to_rgb8();
    assert_eq!(got.dimensions(), (320, 240));
    let sent = picture(Mode::Robot36);
    let wrong: u64 = (got.iter().zip(&sent))
        .map(|(a, b)| u64::from(a.abs_diff(*b)))
        .sum();
    assert!(wrong / (sent.len() as u64) < 5, "{wrong}");

    // The button ends it, and what is no sound is told.
    app.call("sstv", json!({"sound_file": path}));
    app.listen();
    let label = |app: &mut Running| {
        let nodes = app.heard();
        let has = |name: &str| nodes.iter().any(|n| n.name == name);
        (has(OPEN), has("Stop reading"))
    };
    assert_eq!(label(&mut app), (false, true));
    let answer = app.call("sstv", json!({"sound_file": "stop"}));
    assert_eq!(answer["sound_file"]["reading"], false);
    assert_eq!(label(&mut app), (true, false));

    let missing = app.home.join("missing.wav");
    let error = app.try_call("sstv", json!({"sound_file": missing}));
    assert!(error.unwrap_err().contains("Cannot read missing.wav"));
    let letter = app.home.join("letter.txt");
    std::fs::write(
        &letter,
        "Dear Q1ABC, thank you for the picture. ".repeat(400),
    )
    .unwrap();
    app.call("sstv", json!({"sound_file": letter}));
    let state = app.until("the letter is not read", |s| {
        s["sstv_sound_file"]["reading"] == false
    });
    let error = state["sstv_sound_file"]["error"].as_str().unwrap();
    assert!(error.contains("no sound file"), "{error}");
    assert_eq!(state["saved_pictures"].as_array().unwrap().len(), 2);
}

#[gpui::test]
fn sstv_labels_the_sample_and_offers_one_file_picker(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = Running::start(cx, device);
        app.call("show", json!({"screen": "SSTV"}));
        app.listen();
        let nodes = app.heard();
        let has_text = |text: &str| nodes.iter().any(|n| n.name == text || n.value == text);
        assert!(has_text("Sample picture"), "{device:?}");
        assert!(!has_text("Receiving PD120"), "{device:?}");
        assert_eq!(
            nodes
                .iter()
                .filter(|n| n.role == "Button" && n.name == OPEN)
                .count(),
            1,
            "{device:?}"
        );
        let shown = app.look(|s| s.shown_picture());
        assert_eq!(shown.title, "PD120");
        assert_eq!(shown.source, Some("Sample signals"));
        assert!(shown.progress > 0.0 && shown.progress < 1.0);
    }
}
