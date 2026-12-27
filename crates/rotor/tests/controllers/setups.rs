// SPDX-License-Identifier: MPL-2.0

//! What can be set beside the protocol, and the record of what is said.

use perfect_sdr_rotor::{Class, Entry, Parity, Serial};

use super::*;

const SOUTH: Limits = Limits {
    left: -180.0,
    right: 180.0,
    elevation: None,
};

fn put(motors: &Shared, azimuth: f64) {
    let mut motors = motors.lock().unwrap();
    (motors.now[0], motors.goal[0]) = (azimuth, azimuth);
}

/// A controller with 0 in the south is the same as one with its left end there.
#[test]
fn a_controller_that_counts_from_the_south() {
    let (address, motors) = serve(yaesu_a);
    motors.lock().unwrap().pace = 400.0;
    let rotor = Rotor::connect(Setup {
        offset: (180.0, 0.0),
        ..setup(Protocol::Yaesu, &address, SOUTH)
    });
    // It says 100, which is 100 beyond south.
    assert!(is_at(&connected(&rotor), -80.0, None));
    for (azimuth, aim, told) in [
        (60.0, 60.0, "M240"),
        (300.0, -60.0, "M120"),
        (180.0, -180.0, "M000"),
        (190.0, -170.0, "M010"),
        (170.0, 170.0, "M350"),
        (180.0, 180.0, "M360"),
    ] {
        let from = rotor.status().position;
        let plain = SOUTH.aim(azimuth, None, from).unwrap();
        let there = rotor.turn(azimuth, None).unwrap();
        assert_eq!(there, plain);
        assert_eq!(there.azimuth, aim, "{azimuth}");
        wait_for_word(&motors, told);
        // Both ends are south, and it knows at which one it is.
        wait(&rotor, |s| !s.moving && is_at(s, aim, None));
    }
}

#[test]
fn an_offset_with_overlap_and_elevation() {
    let (address, motors) = serve(yaesu_b);
    put(&motors, 440.0);
    let rotor = Rotor::connect(Setup {
        offset: (180.0, -3.0),
        ..setup(
            Protocol::Yaesu,
            &address,
            Limits {
                left: -180.0,
                right: 270.0,
                elevation: Some((0.0, 90.0)),
            },
        )
    });
    assert!(is_at(&connected(&rotor), 260.0, Some(7.0)));
    let aim = rotor.turn(268.0, Some(20.0)).unwrap();
    assert_eq!((aim.azimuth, aim.elevation), (268.0, Some(20.0)));
    wait_for_word(&motors, "W448 023");
    wait(&rotor, |s| is_at(s, 268.0, Some(20.0)));
    // A place of a route is a real direction too.
    rotor
        .go(Aim {
            azimuth: 90.0,
            elevation: Some(0.0),
        })
        .unwrap();
    wait_for_word(&motors, "W270 003");
}

/// An antenna that sits a little askew.
#[test]
fn a_small_offset_goes_around_north() {
    let (address, motors) = serve(yaesu_a);
    put(&motors, 357.0);
    let rotor = Rotor::connect(Setup {
        offset: (10.0, 0.0),
        ..setup(Protocol::Yaesu, &address, FLAT)
    });
    assert!(is_at(&connected(&rotor), 7.0, None));
    rotor.turn(90.0, None).unwrap();
    wait_for_word(&motors, "M080");
    rotor.turn(4.0, None).unwrap();
    wait_for_word(&motors, "M354");
}

#[test]
fn a_second_controller_for_the_elevation() {
    let (address, across) = serve(yaesu_a);
    let (above, up) = serve(yaesu_b);
    put(&up, 10.0);
    let rotor = Rotor::connect(Setup {
        elevation_address: Some(above),
        ..setup(Protocol::Yaesu, &address, BOTH)
    });
    assert!(is_at(&connected(&rotor), 100.0, Some(10.0)));
    rotor.turn(200.0, Some(80.0)).unwrap();
    wait_for_word(&across, "M200");
    wait_for_word(&up, "M080");
    rotor.stop().unwrap();
    wait_for_word(&across, "S");
    wait_for_word(&up, "S");

    rotor.send_to_elevation("O2").unwrap();
    wait_for_word(&up, "O2");
    assert!(!across.lock().unwrap().told.contains(&"O2".into()));
    let log = wait_for_entry(&rotor, |e| e.text == "Elevation: ?><0d><0a>");
    assert!(log.iter().any(|e| e.text == "Elevation: M080<0d>"));

    rotor.close();
    // Without elevation there is nothing for it to do, wherever it is.
    let rotor = Rotor::connect(Setup {
        elevation_address: Some("127.0.0.1:1".into()),
        ..setup(Protocol::Yaesu, &address, FLAT)
    });
    connected(&rotor);
    assert!(rotor.send_to_elevation("C").is_err());
    rotor.close();
    // With it, both have to be there.
    let rotor = Rotor::connect(Setup {
        elevation_address: Some("127.0.0.1:1".into()),
        ..setup(Protocol::Yaesu, &address, BOTH)
    });
    wait(&rotor, |s| matches!(s.connection, Connection::Retrying(_)));
}

#[track_caller]
fn wait_for_entry(rotor: &Rotor, wanted: impl Fn(&Entry) -> bool) -> Vec<Entry> {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let log = rotor.log();
        if log.iter().any(&wanted) {
            return log;
        }
        assert!(Instant::now() < end, "{log:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn everything_said_is_in_the_record() {
    let (address, motors) = serve(yaesu_a);
    let rotor = Rotor::connect(setup(Protocol::Yaesu, &address, FLAT));
    assert!(rotor.send("C").is_err(), "not connected yet");
    connected(&rotor);
    let log = wait_for_entry(&rotor, |e| e.text == "+0100<0d><0a>");
    assert!(log.iter().all(|e| e.routine || e.class == Class::Note));
    assert!(
        log.iter()
            .any(|e| e.class == Class::Note && e.text == "Connected")
    );
    assert!(log[0].class == Class::Sent && log[0].text == "C<0d>");

    rotor.turn(120.0, None).unwrap();
    wait_for_entry(&rotor, |e| {
        e.text == "M120<0d>" && !e.routine && e.class == Class::Sent
    });
    // The answer to what was typed is not one of the regular ones, even if it looks the same.
    rotor.send("C2").unwrap();
    let log = wait_for_entry(&rotor, |e| {
        !e.routine && e.class == Class::Received && e.text.starts_with("+01")
    });
    assert!(log.is_sorted_by_key(|e| e.time));
    rotor.set_speed(2).unwrap();
    wait_for_word(&motors, "X2");
    // This one does not know it.
    wait(&rotor, |_| rotor.take_rejected().is_some());
    assert!(rotor.set_speed(5).is_err());
    assert!(rotor.send("  ").is_err());
    rotor.clear_log();
    assert!(rotor.log().len() < 4);
}

#[test]
fn the_record_goes_on_after_a_lost_connection() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = server.local_addr().unwrap().to_string();
    let motors = Motors::new();
    std::thread::spawn(move || {
        // The first connection ends after its first answer.
        let mut first = server.accept().unwrap().0;
        let _ = first.read(&mut [0; 64]);
        let _ = first.write_all(b"+0100\r\n");
        drop(first);
        for stream in server.incoming() {
            talk(stream.unwrap(), yaesu_a, &motors);
        }
    });
    let rotor = Rotor::connect(setup(Protocol::Yaesu, &address, FLAT));
    let notes = |rotor: &Rotor| -> Vec<String> {
        let log = rotor.log().into_iter();
        log.filter(|e| e.class == Class::Note)
            .map(|e| e.text)
            .collect()
    };
    let end = Instant::now() + Duration::from_secs(15);
    while notes(&rotor).len() < 3 {
        assert!(Instant::now() < end, "{:?}", rotor.log());
        std::thread::sleep(Duration::from_millis(20));
    }
    let notes = notes(&rotor);
    assert_eq!(
        (notes[0].as_str(), notes[2].as_str()),
        ("Connected", "Connected")
    );
    assert!(notes[1].starts_with("No connection: "), "{notes:?}");

    let refused = Rotor::connect(setup(Protocol::Yaesu, "", FLAT));
    let log = wait_for_entry(&refused, |e| e.class == Class::Note);
    assert_eq!(log[0].text, "Not possible: The address is missing");
}

#[test]
fn typed_commands_for_programs_and_spid() {
    let (address, motors) = serve(rotctld);
    let rotor = Rotor::connect(setup(Protocol::Rotctld, &address, BOTH));
    connected(&rotor);
    rotor.send("S").unwrap();
    wait_for_word(&motors, "S");
    let log = wait_for_entry(&rotor, |e| e.text == "RPRT 0<0a>" && !e.routine);
    assert!(log.iter().any(|e| e.text == "S<0a>"));
    assert!(log.iter().any(|e| e.text == "100.000000<0a>" && e.routine));
    // It still understands the regular answers after that.
    rotor.turn(120.0, Some(20.0)).unwrap();
    wait(&rotor, |s| is_at(s, 120.0, Some(20.0)));

    let (address, motors) = serve(spid);
    let rotor = Rotor::connect(setup(Protocol::Spid, &address, BOTH));
    connected(&rotor);
    assert!(rotor.send("stop").unwrap_err().contains("57 00 1f 20"));
    rotor
        .send("57 00 00 00 00 00 00 00 00 00 00 0f 20")
        .unwrap();
    wait_for_word(&motors, "stop");
    wait_for_entry(&rotor, |e| !e.routine && e.class == Class::Received);
    assert!(rotor.set_speed(1).is_err());
}

#[test]
fn looks_as_often_as_it_should() {
    let count = |poll| {
        let (address, _motors) = serve(yaesu_a);
        let rotor = Rotor::connect(Setup {
            poll,
            ..setup(Protocol::Yaesu, &address, FLAT)
        });
        connected(&rotor);
        std::thread::sleep(Duration::from_millis(1500));
        let log = rotor.log();
        log.iter().filter(|e| e.class == Class::Sent).count()
    };
    let often = count(Duration::from_millis(100));
    // One to find it, and one more at once.
    let seldom = count(Duration::from_secs(30));
    assert_eq!(seldom, 2);
    assert!(often >= 6, "{often}");
}

#[test]
fn an_antenna_that_works_backwards() {
    let (address, motors) = serve(yaesu_a);
    let rotor = Rotor::connect(Setup {
        both_ways: true,
        ..setup(Protocol::Yaesu, &address, FLAT)
    });
    connected(&rotor);
    assert_eq!(rotor.turn(290.0, None).unwrap().azimuth, 110.0);
    wait_for_word(&motors, "M110");
    wait(&rotor, |s| is_at(s, 110.0, None));
    assert_eq!(rotor.turn(150.0, None).unwrap().azimuth, 150.0);
    assert!(rotor.turn(f64::NAN, None).is_err());

    // Its back does not look up where the front does.
    let (address, _motors) = serve(yaesu_a);
    let rotor = Rotor::connect(Setup {
        both_ways: true,
        ..setup(Protocol::Yaesu, &address, BOTH)
    });
    connected(&rotor);
    assert_eq!(rotor.turn(290.0, Some(40.0)).unwrap().azimuth, 290.0);
}

/// The details of a real serial port of the system.
#[cfg(target_os = "linux")]
#[test]
fn the_serial_port_is_set_as_it_should_be() {
    use std::os::fd::AsRawFd;
    let (mut far, near) = serial2::SerialPort::pair().unwrap();
    far.set_read_timeout(Duration::from_millis(50)).unwrap();
    let name = std::fs::read_link(format!("/proc/self/fd/{}", near.as_raw_fd())).unwrap();
    let motors = Motors::new();
    std::thread::spawn(move || talk(far, yaesu_a, &motors));
    let rotor = Rotor::connect(Setup {
        serial: Serial {
            stop_bits: 2,
            dtr: false,
            ..Serial::default()
        },
        baud: 4800,
        ..setup(Protocol::Yaesu, name.to_str().unwrap(), FLAT)
    });
    connected(&rotor);
    let now = near.get_configuration().unwrap();
    assert_eq!(now.get_stop_bits().unwrap(), serial2::StopBits::Two);
    assert_eq!(now.get_baud_rate().unwrap(), 4800);
    assert_eq!(Protocol::YaesuRadio.usual_serial().stop_bits, 2);
    assert_eq!(Protocol::Yaesu.usual_serial().parity, Parity::None);
}
