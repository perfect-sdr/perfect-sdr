// SPDX-License-Identifier: MPL-2.0

//! Programs that speak to rigctld.

mod desk;

use desk::{Program, Station};
use perfect_sdr_serve::Way;

/// Asks and expects exactly this answer.
#[track_caller]
fn says(program: &mut Program, question: &str, answer: &str) {
    program.send(format!("{question}\n"));
    let lines = answer.matches('\n').count();
    let heard = program.hear(|h| {
        let ends = h.iter().enumerate().filter(|b| *b.1 == b'\n');
        Some(ends.map(|e| e.0).nth(lines.max(1) - 1)? + 1)
    });
    assert_eq!(String::from_utf8(heard).unwrap(), answer, "{question}");
}

/// What the client of Hamlib in WSJT-X, JTDX, fldigi, CQRLog and others asks, as it was seen with a real one: first
/// this to connect, then a transmission of FT8 on two frequencies.
#[test]
fn wsjt_x_connects_and_transmits() {
    let station = Station::new("icom-ic-7300");
    let server = station.serve(Way::Rigctld);
    let mut wsjtx = Program::connect(&server);
    says(&mut wsjtx, "\\get_powerstat", "1\n");
    says(&mut wsjtx, "\\chk_vfo", "0\n");
    wsjtx.send("\\dump_state\n");
    let state = wsjtx.until("\ndone\n");
    let lines: Vec<&str> = state.lines().collect();
    assert_eq!(lines[..3], ["1", "2", "0"]);
    // One range to listen, one to send, each list with an end.
    assert_eq!(lines[3].split(' ').count(), 7);
    assert_eq!(lines[4], "0 0 0 0 0 0 0");
    assert_eq!(lines[6], "0 0 0 0 0 0 0");
    let ends = lines.iter().filter(|l| **l == "0 0").count();
    assert_eq!(ends, 2, "{state}");
    // From the filters on there are 12 lines, and then those with a name.
    let last = lines.iter().rposition(|l| *l == "0 0").unwrap();
    let named = lines.iter().position(|l| l.contains('=')).unwrap();
    assert_eq!(named - last - 1, 12, "{state}");
    assert!(state.contains("\nhas_get_vfo=1\n"));
    says(&mut wsjtx, "v", "VFOA\n");
    says(&mut wsjtx, "f", "14200000\n");
    says(&mut wsjtx, "s", "0\nVFOA\n");
    says(&mut wsjtx, "m", "USB\n2400\n");
    says(&mut wsjtx, "\\get_lock_mode", "0\nRPRT 0\n");

    says(&mut wsjtx, "F 14074000.000000", "RPRT 0\n");
    // At once what was asked for.
    says(&mut wsjtx, "f", "14074000\n");
    says(&mut wsjtx, "M PKTUSB 0", "RPRT 0\n");
    says(&mut wsjtx, "m", "PKTUSB\n2400\n");
    says(&mut wsjtx, "S 1 VFOB", "RPRT 0\n");
    says(&mut wsjtx, "I 14075500.000000", "RPRT 0\n");
    says(&mut wsjtx, "X PKTUSB 0", "RPRT 0\n");
    says(&mut wsjtx, "i", "14075500\n");
    says(&mut wsjtx, "s", "1\nVFOB\n");
    // The person has not allowed it.
    says(&mut wsjtx, "T 1", "RPRT -9\n");
    says(&mut wsjtx, "t", "0\n");
    station.allow();
    says(&mut wsjtx, "T 1", "RPRT 0\n");
    says(&mut wsjtx, "t", "1\n");
    station.until("keyed", |s| s.keyed && s.values["b"] == 14_075_500.0);
    says(&mut wsjtx, "T 0", "RPRT 0\n");
    says(&mut wsjtx, "t", "0\n");
    station.until("let go", |s| !s.sending);
    says(&mut wsjtx, "q", "RPRT 0\n");
    assert!(wsjtx.is_closed());
    let about = server.about();
    assert!(
        about
            .requests
            .iter()
            .any(|r| r.text == "T 1" && r.count == 2)
    );
}

#[test]
fn both_forms_of_every_command() {
    let station = Station::new("icom-ic-7300");
    let server = station.serve(Way::Rigctld);
    let mut p = Program::connect(&server);
    for (question, answer) in [
        ("+f", "get_freq:\nFrequency: 14200000\nRPRT 0\n"),
        ("+\\get_freq", "get_freq:\nFrequency: 14200000\nRPRT 0\n"),
        (";f", "get_freq:;Frequency: 14200000;RPRT 0\n"),
        ("|m", "get_mode:|Mode: USB|Passband: 2400|RPRT 0\n"),
        ("+F 7074000", "set_freq: 7074000\nRPRT 0\n"),
        ("\\set_freq 7074000", "RPRT 0\n"),
        ("+M LSB 2400", "set_mode: LSB 2400\nRPRT 0\n"),
        ("+s", "get_split_vfo:\nSplit: 0\nTX VFO: VFOA\nRPRT 0\n"),
        ("+\\chk_vfo", "chk_vfo:\nChkVFO: 0\nRPRT 0\n"),
        // Several in one line.
        ("fm", "7074000\nLSB\n2400\n"),
        ("F 7075000 M USB 2400", "RPRT 0\nRPRT 0\n"),
        ("# nothing\nf", "7075000\n"),
        // With the name of the VFO, as the option --vfo sends it.
        ("\\set_vfo_opt 1", "RPRT 0\n"),
        ("\\chk_vfo", "1\n"),
        ("f VFOA", "7075000\n"),
        ("F VFOB 7090000", "RPRT 0\n"),
        ("f VFOB", "7090000\n"),
        ("t VFOA", "0\n"),
        ("S VFOA 0 VFOA", "RPRT 0\n"),
        ("+l VFOA RFPOWER", "get_level: RFPOWER\n0.500000\nRPRT 0\n"),
        // As GPredict does it.
        ("V Sub", "RPRT 0\n"),
        ("f", "7090000\n"),
        ("V Main", "RPRT 0\n"),
        ("f", "7075000\n"),
        ("L RFPOWER 0.3", "RPRT 0\n"),
        ("l RFPOWER", "0.300000\n"),
        ("L KEYSPD 25", "RPRT 0\n"),
        ("l KEYSPD", "25\n"),
        ("L AGC 3", "RPRT 0\n"),
        ("l AGC", "3\n"),
        ("L ATT 20", "RPRT 0\n"),
        ("l ATT", "20\n"),
        ("U NB 1", "RPRT 0\n"),
        ("u NB", "1\n"),
        ("U FBKIN 1", "RPRT 0\n"),
        ("u FBKIN", "1\n"),
        ("u SBKIN", "0\n"),
        ("G XCHG", "RPRT 0\n"),
        ("f", "7090000\n"),
        ("w FE FE 94", "FE FE 94\n"),
        ("\\get_vfo_info VFOA", "7090000\nUSB\n2400\n0\n0\n"),
        // What cannot be.
        ("F 5", "RPRT -1\n"),
        ("F much", "RPRT -1\n"),
        ("F", "RPRT -1\n"),
        ("M NONSENSE 0", "RPRT -1\n"),
        ("l NONSENSE", "RPRT -1\n"),
        ("S 1 VFOA", "RPRT -1\n"),
        ("R +", "RPRT -11\n"),
        ("\\nonsense", "RPRT -4\n"),
        ("b CQ", "RPRT -9\n"),
    ] {
        says(&mut p, question, answer);
    }
    p.send("l ?\nM ?\n");
    let lists = p.until("RPRT 0\n");
    assert!(
        lists.contains("STRENGTH ") && lists.contains("PKTUSB "),
        "{lists}"
    );
}

#[test]
fn an_old_client_gets_the_short_answer() {
    let station = Station::new("kenwood-ts-590s");
    let server = station.serve(Way::Rigctld);
    let mut p = Program::connect(&server);
    p.send("\\dump_state\nf\n");
    let state = p.until("14200000\n");
    assert!(!state.contains('='), "{state}");
}

#[test]
fn the_key_is_let_go_when_a_program_leaves() {
    let station = Station::new("icom-ic-7300");
    station.allow();
    let server = station.serve(Way::Rigctld);
    let (mut one, mut two) = (Program::connect(&server), Program::connect(&server));
    says(&mut one, "T 3", "RPRT 0\n");
    station.until("keyed", |s| s.keyed);
    says(&mut two, "t", "1\n");
    // Only one at a time.
    says(&mut two, "T 1", "RPRT -9\n");
    says(&mut one, "T 1", "RPRT 0\n");
    assert_eq!(server.about().clients.len(), 2);
    drop(one);
    station.until("let go", |s| !s.sending);
    assert!(!station.hub.is_keyed());
    says(&mut two, "T 1", "RPRT 0\n");
    station.until("keyed again", |s| s.keyed);
    // The same when the way is switched off.
    drop(server);
    station.until("let go again", |s| !s.sending);
    assert!(two.is_closed());
}

#[test]
fn a_radio_that_only_listens_is_not_keyed() {
    let station = Station::new("icom-ic-r8600");
    station.allow();
    let server = station.serve(Way::Rigctld);
    let mut p = Program::connect(&server);
    says(&mut p, "T 1", "RPRT -11\n");
    says(&mut p, "T 0", "RPRT 0\n");
    says(&mut p, "S 0 VFOA", "RPRT 0\n");
    says(&mut p, "S 1 VFOB", "RPRT -11\n");
}

#[test]
fn a_web_page_cannot_tune() {
    let station = Station::new("icom-ic-7300");
    let server = station.serve(Way::Rigctld);
    let mut page = Program::connect(&server);
    page.send("POST / HTTP/1.1\r\nHost: localhost\r\n\r\nF 7000000\n");
    assert!(page.is_closed());
    assert!(station.wishes.lock().unwrap().is_empty());
}
