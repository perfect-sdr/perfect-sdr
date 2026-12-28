// SPDX-License-Identifier: MPL-2.0

//! Programs that speak to a Kenwood, in the network and on a serial port.

mod desk;

use desk::{Program, Station};
use perfect_sdr_serve::{Model, Way};

#[track_caller]
fn says(program: &mut Program, command: &str, answer: &str) {
    program.send(command);
    assert_eq!(program.until(";"), answer, "{command}");
}

/// A change has no answer, so the question after it tells whether it was done.
#[track_caller]
fn becomes(program: &mut Program, command: &str, question: &str, answer: &str) {
    program.send(command);
    says(program, question, answer);
}

#[test]
fn a_logger_uses_a_ts_2000() {
    let station = Station::new("icom-ic-7300");
    let server = station.serve(Way::Kenwood(Model::Ts2000));
    let mut p = Program::connect(&server);
    says(&mut p, "ID;", "ID019;");
    says(&mut p, "PS;", "PS1;");
    says(&mut p, "AI;", "AI0;");
    says(&mut p, "FA;", "FA00014200000;");
    becomes(&mut p, "FA00014074000;", "FA;", "FA00014074000;");
    // As sloppy as programs are.
    becomes(&mut p, "\r\nfa7030000;", "FA;", "FA00007030000;");
    becomes(&mut p, "MD3;", "MD;", "MD3;");
    becomes(&mut p, "FB00007035000;", "FB;", "FB00007035000;");
    becomes(&mut p, "FR0;FT1;", "FT;", "FT1;");
    p.send("IF;");
    let all = p.until(";");
    assert_eq!(all, "IF000070300000000+0000000000030010000;");
    assert_eq!(all.len(), 38);
    // Choosing where it listens ends split.
    becomes(&mut p, "FR0;", "FT;", "FT0;");
    // The other frequency becomes the one it works with, and the radio stays where it is.
    becomes(&mut p, "FR1;", "FR;", "FR1;");
    p.send("IF;");
    assert!(p.until(";").starts_with("IF00007035000"));
    says(&mut p, "FT0;", "?;");
    becomes(&mut p, "FR0;", "FA;", "FA00007030000;");
    p.send("SM0;");
    let signal = p.until(";");
    assert_eq!((signal.len(), &signal[..3]), (8, "SM0"));
    becomes(&mut p, "PC030;", "PC;", "PC030;");
    becomes(&mut p, "AG0128;", "AG0;", "AG0128;");
    becomes(&mut p, "NB1;", "NB;", "NB1;");
    becomes(&mut p, "KS024;", "KS;", "KS024;");
    becomes(&mut p, "GT020;", "GT;", "GT020;");
    says(&mut p, "XX;", "?;");
    says(&mut p, "FA5;", "?;");
}

#[test]
fn a_data_mode_and_the_key_of_a_ts_480() {
    let station = Station::new("icom-ic-7300");
    let server = station.serve(Way::Kenwood(Model::Ts480));
    let mut p = Program::connect(&server);
    says(&mut p, "ID;", "ID020;");
    becomes(&mut p, "DA1;", "DA;", "DA1;");
    station.until("data", |s| s.mode.as_ref().unwrap().name == "USB-D");
    // USB with the sound of the computer is still USB.
    becomes(&mut p, "MD2;", "DA;", "DA1;");
    becomes(&mut p, "DA0;", "DA;", "DA0;");
    p.send("IF;");
    let all = p.until(";");
    assert_eq!((all.len(), &all[..23]), (38, "IF00014200000     +0000"));
    says(&mut p, "TX;", "?;");
    station.allow();
    p.send("TX;IF;");
    assert_eq!(&p.until(";")[28..30], "12");
    station.until("keyed", |s| s.keyed);
    p.send("RX;IF;");
    assert_eq!(&p.until(";")[28..30], "02");
    p.send("KY CQ TEST;");
    station.until("Morse", |s| s.sending);
}

#[test]
fn it_tells_what_changes() {
    let station = Station::new("icom-ic-7300");
    let server = station.serve(Way::Kenwood(Model::Ts2000));
    let (mut one, mut two) = (Program::connect(&server), Program::connect(&server));
    // The first look is what is known. Only then something can be new.
    becomes(&mut one, "AI2;", "AI;", "AI2;");
    std::thread::sleep(std::time::Duration::from_millis(400));
    becomes(&mut two, "FA00003700000;", "FA;", "FA00003700000;");
    assert!(one.until(";").starts_with("IF00003700000"));
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_made_up_serial_port_is_like_a_cable() {
    use std::io::{Read, Write};
    use std::time::Duration;

    let station = Station::new("icom-ic-7300");
    station.allow();
    let folder = std::env::temp_dir().join(format!("perfect-sdr-serve-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let link = folder.join("radio");
    let server = station.serve(Way::KenwoodMadeUp(Model::Ts2000, Some(link.clone())));
    let path = server.about().path.unwrap();
    assert_eq!(path, link.display().to_string());
    // A Mac knows no speed of a made-up port, and the library insists on it unless it is 0.
    let speed = if cfg!(target_os = "macos") { 0 } else { 9600 };
    // A program can come, go and come again.
    for hz in [7_010_000, 7_020_000] {
        let port = serialport::new(&path, speed).timeout(Duration::from_secs(10));
        let mut port = port.open().unwrap();
        port.write_all(format!("FA{hz:011};FA;").as_bytes())
            .unwrap();
        let mut answer = [0; 14];
        port.read_exact(&mut answer).unwrap();
        assert_eq!(answer, format!("FA{hz:011};").as_bytes());
    }
    drop(server);
    assert!(!link.is_symlink());
    std::fs::remove_dir_all(&folder).unwrap();
}
