// SPDX-License-Identifier: MPL-2.0

//! A serial port on the network. The port is made up, and the test is what is connected to it.

#![cfg(any(target_os = "linux", target_os = "macos"))]

mod desk;

use std::fs::File;
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::sync::Arc;
use std::time::Duration;

use desk::Program;
use perfect_sdr_serve::{Port, Server, Setup, Way};
use serialport::{SerialPort, TTYPort};

/// What is connected to the port, the port held open, and who shares it.
fn serve(telnet: bool) -> (TTYPort, File, Server) {
    let (mut near, mut far) = TTYPort::pair().unwrap();
    near.set_timeout(Duration::from_secs(10)).unwrap();
    far.set_exclusive(false).unwrap();
    let name = far.name().unwrap();
    // The library locks what it opens, so the end that is held open is opened without it, and not as our terminal.
    let no_terminal = if cfg!(target_os = "macos") {
        0x20000
    } else {
        0x100
    };
    let mut how = File::options();
    how.read(true).write(true).custom_flags(no_terminal);
    let held = how.open(&name).unwrap();
    drop(far);
    let setup = Setup {
        way: Way::Serial {
            port: Port::new(&name, 1200),
            telnet,
        },
        port: 0,
        open: false,
    };
    let server = Server::start(&setup, Arc::default()).unwrap();
    (near, held, server)
}

#[test]
fn bytes_go_through_both_ways() {
    let (mut keyer, _open, server) = serve(false);
    let mut one = Program::connect(&server);
    one.send([0, 2, 255]);
    let mut heard = [0; 3];
    keyer.read_exact(&mut heard).unwrap();
    assert_eq!(heard, [0, 2, 255]);
    let mut two = Program::connect(&server);
    let end = std::time::Instant::now() + Duration::from_secs(10);
    while server.about().clients.len() < 2 {
        assert!(std::time::Instant::now() < end);
        std::thread::sleep(Duration::from_millis(5));
    }
    // A question that is answered shows that both are listened to by now.
    two.send("x");
    keyer.read_exact(&mut heard[..1]).unwrap();
    keyer.write_all(&[23, 255]).unwrap();
    for program in [&mut one, &mut two] {
        let all = program.hear(|h| (h.len() >= 2).then_some(2));
        assert_eq!(all, [23, 255]);
    }
    let trace = server.trace();
    assert_eq!(
        (trace[0].into, &trace[0].bytes[..]),
        (true, &[0, 2, 255][..])
    );
    let out: Vec<u8> = trace
        .iter()
        .filter(|t| !t.into)
        .flat_map(|t| t.bytes.clone())
        .collect();
    assert_eq!(out, [23, 255]);
}

#[test]
fn a_program_sets_the_port() {
    let (mut keyer, _open, server) = serve(true);
    let mut p = Program::connect(&server);
    // It offers to speak about the port, and asks for something nobody needs.
    p.send([255, 251, 44, 255, 253, 1]);
    assert_eq!(
        p.hear(|h| (h.len() >= 6).then_some(6)),
        [255, 253, 44, 255, 252, 1]
    );
    let mut set = |command: u8, value: &[u8]| {
        let mut all = vec![255, 250, 44, command];
        all.extend(value);
        all.extend([255, 240]);
        p.send(all);
        let end = |h: &[u8]| h.windows(2).position(|w| w == [255, 240]).map(|e| e + 2);
        let answer = p.hear(end);
        assert_eq!(answer[..4], [255, 250, 44, command + 100]);
        answer[4..answer.len() - 2].to_vec()
    };
    assert_eq!(set(1, &[0, 0, 0, 0]), 1200u32.to_be_bytes());
    assert_eq!(set(1, &9600u32.to_be_bytes()), 9600u32.to_be_bytes());
    // A made-up port of a Mac has no speed.
    let has_speed = cfg!(target_os = "linux");
    if has_speed {
        assert_eq!(keyer.baud_rate().unwrap(), 9600);
    }
    assert_eq!(set(2, &[0]), [8]);
    assert_eq!(set(3, &[0]), [1]);
    assert_eq!(set(4, &[2]), [2]);
    assert_eq!(set(5, &[8]), [8]);
    assert_eq!(set(5, &[7]), [8]);
    assert_eq!(set(5, &[12]), [12]);
    assert_eq!(set(0, &[]), b"Perfect SDR");
    // This byte is sent twice, in both directions.
    p.send([65, 255, 255]);
    let mut heard = [0; 2];
    keyer.read_exact(&mut heard).unwrap();
    assert_eq!(heard, [65, 255]);
    keyer.write_all(&[255, 66]).unwrap();
    assert_eq!(p.hear(|h| (h.len() >= 3).then_some(3)), [255, 255, 66]);
    // The next one finds it as it was set up.
    drop(p);
    let end = std::time::Instant::now() + Duration::from_secs(10);
    while has_speed && keyer.baud_rate().unwrap() != 1200 {
        assert!(std::time::Instant::now() < end);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_port_that_is_not_there_says_so() {
    let setup = Setup {
        way: Way::Serial {
            port: Port::new("/dev/no-such-port", 1200),
            telnet: false,
        },
        port: 0,
        open: false,
    };
    let Err(reason) = Server::start(&setup, Arc::default()) else {
        panic!("it was opened");
    };
    assert!(reason.contains("no-such-port"), "{reason}");
}
