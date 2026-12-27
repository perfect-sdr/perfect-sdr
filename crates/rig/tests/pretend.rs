// SPDX-License-Identifier: MPL-2.0

//! The made-up radio inside the program.

use std::time::{Duration, Instant};

use perfect_sdr_rig::{Address, Connection, Kind, Rig, Status, definition, definitions};

fn wait(rig: &Rig, wanted: impl Fn(&Status) -> bool) -> Status {
    let end = Instant::now() + Duration::from_secs(12);
    loop {
        let status = rig.status();
        if wanted(&status) {
            return status;
        }
        assert!(Instant::now() < end, "still {status:?}");
        std::thread::sleep(Duration::from_millis(3));
    }
}

#[test]
fn it_does_what_it_is_told() {
    let rig = Rig::connect(Address::Pretend(definition("yaesu-ftdx10").unwrap()));
    let status = wait(&rig, |s| s.settled && s.level.is_some());
    assert_eq!(status.connection, Connection::Connected);
    rig.set_frequency(7.1e6);
    rig.set_mode_named("LSB");
    rig.set("nb", 1.0).unwrap();
    rig.set("power", 30.0).unwrap();
    let status = wait(&rig, |s| s.settled && s.frequency == Some(7.1e6));
    assert_eq!(status.mode.unwrap().name, "LSB");
    assert_eq!((status.values["nb"], status.values["power"]), (1.0, 30.0));

    rig.set("swap", 1.0).unwrap();
    wait(&rig, |s| {
        s.frequency == Some(14.25e6) && s.values["b"] == 7.1e6
    });

    // It obeys the same rules as a real one.
    assert!(rig.key(true, false).is_err());
    rig.allow_sending(true);
    rig.key(true, false).unwrap();
    let status = wait(&rig, |s| s.sending && s.values.contains_key("power_out"));
    assert!(status.keyed && status.level.is_none());
    rig.stop_sending();
    wait(&rig, |s| !s.sending);
}

#[test]
fn it_shows_a_spectrum_around_its_frequency() {
    let rig = Rig::connect(Address::Pretend(definition("icom-ic-7300").unwrap()));
    wait(&rig, |s| s.settled);
    rig.show_spectrum(true).unwrap();
    let end = Instant::now() + Duration::from_secs(5);
    let sweep = loop {
        if let Some(sweep) = rig.take_sweep() {
            break sweep;
        }
        assert!(Instant::now() < end);
        rig.status();
        std::thread::sleep(Duration::from_millis(5));
    };
    assert!(sweep.from < 14.2e6 && sweep.to > 14.2e6 && sweep.levels.len() > 100);
}

#[test]
fn every_radio_can_be_made_up() {
    for radio in definitions() {
        let rig = Rig::connect(Address::Pretend(radio.clone()));
        let status = wait(&rig, |s| s.connection == Connection::Connected && s.settled);
        for control in &status.portrait.controls {
            let value = status.values.get(&control.name);
            if let (Kind::Level { low, high, .. }, Some(value)) = (&control.kind, value) {
                assert!(
                    (low..=high).contains(&value),
                    "{} {}",
                    radio.id,
                    control.name
                );
            }
        }
    }
}
