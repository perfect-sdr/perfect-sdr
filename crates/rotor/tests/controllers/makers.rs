// SPDX-License-Identifier: MPL-2.0

//! The controllers of other makers than Yaesu and SPID, each made up as its manual describes it.

use super::*;

/// Takes one command that ends with this byte, without it.
fn until(heard: &mut Vec<u8>, end: u8) -> Option<String> {
    let place = heard.iter().position(|b| *b == end)?;
    let mut bytes: Vec<u8> = heard.drain(..=place).collect();
    bytes.pop();
    Some(String::from_utf8(bytes).unwrap())
}

#[derive(Clone, Copy, PartialEq)]
enum Dcu {
    /// Never answers.
    HyGain,
    /// ";120"
    Idiom,
    /// "120.5;"
    Green,
    /// "0S120.5;"
    M2,
}

fn dcu(heard: &mut Vec<u8>, motors: &mut Motors, kind: Dcu) -> Vec<u8> {
    let mut answer = String::new();
    while let Some(command) = until(heard, b';') {
        let [a, _] = motors.look();
        match command.as_str() {
            "AI1" if kind == Dcu::Idiom => answer += &format!(";{a:03.0}"),
            "AI1" if kind == Dcu::HyGain => {}
            "BI1" if kind == Dcu::Green => answer += &format!("\x01{a:05.1};"),
            "BI1" if kind == Dcu::M2 => {
                let state = if motors.broken { 'E' } else { 'S' };
                answer += &format!("0{state}{a:.1};");
            }
            command => {
                motors.told.push(format!("{command};"));
                match command {
                    "" => motors.stop(),
                    // It only turns now, to what it was told before.
                    "AM1" => {
                        let last = motors.told.iter().rev().nth(1).unwrap();
                        let to = last.strip_prefix("AP1").unwrap().trim_end_matches(';');
                        let to = to.parse().unwrap();
                        motors.turn(to, None);
                    }
                    _ => {
                        let to = command.strip_prefix("AP1").unwrap();
                        if let Some(now) = to.strip_suffix('\r') {
                            motors.turn(now.parse().unwrap(), None);
                        }
                    }
                }
            }
        }
    }
    answer.into_bytes()
}

fn idiom(heard: &mut Vec<u8>, motors: &mut Motors) -> Vec<u8> {
    dcu(heard, motors, Dcu::Idiom)
}

fn hy_gain(heard: &mut Vec<u8>, motors: &mut Motors) -> Vec<u8> {
    dcu(heard, motors, Dcu::HyGain)
}

fn green_heron(heard: &mut Vec<u8>, motors: &mut Motors) -> Vec<u8> {
    dcu(heard, motors, Dcu::Green)
}

fn prkx(heard: &mut Vec<u8>, motors: &mut Motors) -> Vec<u8> {
    dcu(heard, motors, Dcu::M2)
}

/// Both axes on one line, of which the letter chooses one. It tells its position without being asked while it turns.
fn rc2800(heard: &mut Vec<u8>, motors: &mut Motors) -> Vec<u8> {
    let mut answer = String::new();
    while let Some(line) = until(heard, b'\r') {
        let now = motors.look();
        let chosen = usize::from(motors.broken);
        let state = ["S", "M"][usize::from(now != motors.goal)];
        let mut tell = |axis: usize| {
            let letter = ["A", "E"][axis];
            answer += &format!("{letter}={:.1} S=9 {state}\n\r", now[axis]);
        };
        let axis = match line.get(..1) {
            Some("A") => 0,
            Some("E") => 1,
            _ => chosen,
        };
        // Which one is chosen is kept in the switch that this controller does not need.
        motors.broken = axis == 1;
        match line.trim_start_matches(['A', 'E']) {
            "" if line.is_empty() => tell(axis),
            "" => {}
            "S" => {
                motors.told.push(format!("stop {axis}"));
                motors.goal[axis] = now[axis];
            }
            speed if speed.starts_with('S') => motors.told.push(format!("{speed} {axis}")),
            number => match number.parse() {
                Ok(to) => {
                    motors.told.push(line.clone());
                    motors.goal[axis] = to;
                }
                Err(_) => answer += "ERR=03\n\r",
            },
        }
    }
    answer.into_bytes()
}

fn cbox(heard: &mut Vec<u8>, motors: &mut Motors) -> Vec<u8> {
    let mut answer = String::new();
    while let Some(command) = until(heard, b'\r') {
        let command = command.strip_prefix('\x02').unwrap();
        let now = motors.look();
        let (letter, rest) = command.split_at(1);
        let axis = usize::from(letter == "E");
        if let Some(to) = rest.strip_prefix('G') {
            motors.told.push(command.into());
            match to.parse::<u32>().unwrap() {
                977 | 999 => motors.goal[axis] = now[axis],
                270 => {
                    answer += &format!("\x02{letter},G,E,00005\r");
                    continue;
                }
                to => motors.goal[axis] = f64::from(to),
            }
            answer += &format!("\x02{letter},G,R\r");
        } else {
            assert_eq!(rest, "?");
        }
        let state = ["R", "B"][usize::from(now != motors.goal)];
        answer += &format!("\x02{letter},?,{:03.0},{state}\r", now[axis]);
    }
    answer.into_bytes()
}

/// A box that has no elevation, or calls it the direction.
fn cbox_without_elevation(heard: &mut Vec<u8>, motors: &mut Motors) -> Vec<u8> {
    if heard.starts_with(b"\x02E?\r") {
        heard.drain(..4);
        return b"\x02E,?,E,00003\r".to_vec();
    }
    cbox(heard, motors)
}

fn radant(heard: &mut Vec<u8>, motors: &mut Motors) -> Vec<u8> {
    let mut answer = String::new();
    while let Some(line) = until(heard, b'\r') {
        let [a, e] = motors.look();
        if line == "Y" {
            answer += &format!("OK{a:.1} {e:.1}\r");
            continue;
        }
        motors.told.push(line.clone());
        if line == "S" {
            motors.stop();
            continue;
        }
        let mut angles = line.strip_prefix('Q').unwrap().split(' ');
        let mut next = || angles.next()?.parse().ok();
        let azimuth = next().unwrap();
        answer += match azimuth == 270.0 {
            true => "ERR\r",
            false => {
                motors.turn(azimuth, next());
                "ACK\r"
            }
        };
    }
    answer.into_bytes()
}

fn rot1prog(heard: &mut Vec<u8>, motors: &mut Motors) -> Vec<u8> {
    let mut answer = Vec::new();
    while heard.len() >= 13 {
        let bytes: Vec<u8> = heard.drain(..13).collect();
        let [a, _] = motors.look();
        match bytes[11] {
            0x2f => {
                let digits = std::str::from_utf8(&bytes[1..4]).unwrap();
                let to = digits.parse::<f64>().unwrap() - 360.0;
                motors.told.push(format!("{to}"));
                motors.turn(to, None);
                continue;
            }
            0x0f => {
                motors.told.push("stop".into());
                motors.stop();
            }
            _ => {}
        }
        let value = (a + 360.0).round() as u32;
        answer.push(b'W');
        answer.extend([100, 10, 1].map(|p| (value / p % 10) as u8));
        answer.push(b' ');
    }
    answer
}

/// A radio that only knows left, right and stop.
fn radio(heard: &mut Vec<u8>, motors: &mut Motors) -> Vec<u8> {
    let mut answer = String::new();
    while let Some(command) = until(heard, b';') {
        let [a, _] = motors.look();
        match command.as_str() {
            "RO" => {
                let turns = match motors.goal[0] - motors.now[0] {
                    0.0 => 0,
                    way if way < 0.0 => 1,
                    _ => 2,
                };
                answer += &format!("RO{turns}{a:03.0}050;");
                continue;
            }
            "RO0" => motors.stop(),
            // The motor hangs.
            _ if motors.broken => {}
            "RO1" => motors.turn(0.0, None),
            "RO2" => motors.turn(450.0, None),
            _ => panic!("{command}"),
        }
        motors.told.push(command);
    }
    answer.into_bytes()
}

/// What every controller for the direction alone has to do. Returns what it was told.
#[track_caller]
fn turns_the_direction(protocol: Protocol, brain: Brain) -> Vec<String> {
    let (address, motors) = serve(brain);
    let rotor = Rotor::connect(setup(protocol, &address, FLAT));
    assert!(is_at(&connected(&rotor), 100.0, None));
    assert!(motors.lock().unwrap().told.is_empty());
    rotor.turn(130.0, None).unwrap();
    wait(&rotor, |s| !s.moving && is_at(s, 130.0, None));
    rotor.turn(350.0, None).unwrap();
    wait(&rotor, |s| s.position.unwrap().azimuth > 150.0);
    rotor.stop().unwrap();
    let status = wait(&rotor, |s| !s.moving);
    assert!(status.position.unwrap().azimuth < 340.0, "{status:?}");
    let told = motors.lock().unwrap().told.clone();

    // It needs a second one for the elevation.
    let rotor = Rotor::connect(setup(protocol, &address, BOTH));
    let status = wait(&rotor, |s| s.connection != Connection::Connecting);
    assert!(matches!(status.connection, Connection::Refused(_)));
    told
}

#[test]
fn rotor_ez_and_erc() {
    let told = turns_the_direction(Protocol::Dcu1, idiom);
    assert_eq!(told, ["AP1130;", "AM1;", "AP1350;", "AM1;", ";"]);
}

#[test]
fn green_heron_with_tenths() {
    let told = turns_the_direction(Protocol::GreenHeron, green_heron);
    assert_eq!(told, ["AP1130.0;", "AM1;", "AP1350.0;", "AM1;", ";"]);
}

#[test]
fn m2_with_two_ports() {
    let told = turns_the_direction(Protocol::M2Prkx, prkx);
    // The end of the line belongs to the command.
    assert_eq!(told, ["AP1130.0\r;", "AP1350.0\r;", ";"]);
    let (address, motors) = serve(prkx);
    motors.lock().unwrap().broken = true;
    let rotor = Rotor::connect(setup(Protocol::M2Prkx, &address, FLAT));
    let status = wait(&rotor, |s| s.fault.is_some());
    assert_eq!(status.fault.as_deref(), Some("it reports a fault"));
}

#[test]
fn older_spid() {
    let told = turns_the_direction(Protocol::Rot1Prog, rot1prog);
    assert_eq!(told, ["130", "350", "stop"]);
}

/// The ones of Hy-Gain itself do not tell where the antenna is.
#[test]
fn hy_gain_turns_without_an_answer() {
    let (address, motors) = serve(hy_gain);
    let rotor = Rotor::connect(setup(Protocol::Dcu1, &address, FLAT));
    assert_eq!(connected(&rotor).position, None);
    rotor.turn(9.0, None).unwrap();
    wait_for_word(&motors, "AM1;");
    assert_eq!(motors.lock().unwrap().told, ["AP1009;", "AM1;"]);
}

#[test]
fn yaesu_that_says_nothing() {
    let (address, motors) = serve(mute);
    let rotor = Rotor::connect(setup(Protocol::YaesuSilent, &address, BOTH));
    assert_eq!(connected(&rotor).position, None);
    rotor.turn(250.0, Some(5.0)).unwrap();
    wait_for_word(&motors, "W250 005");
    rotor.stop().unwrap();
    wait_for_word(&motors, "S");
    // It is not even asked.
    assert_eq!(motors.lock().unwrap().told, ["W250 005", "S"]);
}

#[test]
fn m2_with_both_axes_and_speeds() {
    let (address, motors) = serve(rc2800);
    let rotor = Rotor::connect(setup(Protocol::M2, &address, BOTH));
    turns_and_stops(&rotor, &motors);
    assert_eq!(Protocol::M2.speeds(), 9);
    rotor.set_speed(4).unwrap();
    wait_for_word(&motors, "S4 1");
    assert!(rotor.set_speed(10).is_err() && rotor.set_speed(0).is_err());
    let told = motors.lock().unwrap().told.clone();
    assert_eq!(
        told,
        [
            "A130.0", "E40.0", "A350.0", "E40.0", "stop 0", "stop 1", "S4 0", "S4 1"
        ]
    );
}

#[test]
fn prosistel_with_both_axes() {
    let (address, motors) = serve(cbox);
    let rotor = Rotor::connect(setup(Protocol::Prosistel, &address, BOTH));
    turns_and_stops(&rotor, &motors);
    let told = motors.lock().unwrap().told.clone();
    assert_eq!(told, ["AG130", "EG040", "AG350", "EG040", "AG977", "EG977"]);
    // This one refuses the west.
    rotor.turn(270.0, None).unwrap();
    wait(&rotor, |_| rotor.take_rejected().is_some());
}

/// Two boxes, of which the second calls what it turns the direction.
#[test]
fn prosistel_with_two_boxes() {
    let (address, across) = serve(cbox_without_elevation);
    let (above, up) = serve(cbox_without_elevation);
    up.lock().unwrap().now[0] = 10.0;
    up.lock().unwrap().goal[0] = 10.0;
    let rotor = Rotor::connect(Setup {
        elevation_address: Some(above),
        ..setup(Protocol::Prosistel, &address, BOTH)
    });
    assert!(is_at(&connected(&rotor), 100.0, Some(10.0)));
    rotor.turn(120.0, Some(30.0)).unwrap();
    wait(&rotor, |s| is_at(s, 120.0, Some(30.0)));
    assert_eq!(across.lock().unwrap().told, ["AG120"]);
    assert_eq!(up.lock().unwrap().told, ["AG030"]);
}

#[test]
fn radant_with_and_without_elevation() {
    let (address, motors) = serve(radant);
    let rotor = Rotor::connect(setup(Protocol::Radant, &address, BOTH));
    turns_and_stops(&rotor, &motors);
    let told = motors.lock().unwrap().told.clone();
    assert_eq!(told, ["Q130.0 40.0", "Q350.0 40.0", "S"]);
    rotor.close();
    let rotor = Rotor::connect(setup(Protocol::Radant, &address, FLAT));
    connected(&rotor);
    rotor.turn(270.0, None).unwrap();
    wait(&rotor, |_| rotor.take_rejected().is_some());
    assert_eq!(motors.lock().unwrap().told[3], "Q270.0 ");
}

/// The radio does not stop by itself, so the app has to.
#[test]
fn a_rotator_behind_a_radio() {
    let (address, motors) = serve(radio);
    motors.lock().unwrap().pace = 15.0;
    let mut setup = setup(Protocol::YaesuRadio, &address, FLAT);
    // It is watched closely all the same.
    setup.poll = Duration::from_secs(5);
    let rotor = Rotor::connect(setup.clone());
    connected(&rotor);
    rotor.turn(120.0, None).unwrap();
    wait(&rotor, |s| s.moving);
    wait_for_word(&motors, "RO0");
    let there = motors.lock().unwrap().look()[0];
    assert!((there - 120.0).abs() < 6.0, "{there}");
    rotor.turn(60.0, None).unwrap();
    wait_for_word(&motors, "RO1");
    rotor.stop().unwrap();
    let told = || motors.lock().unwrap().told.clone();
    while told().len() < 4 {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(told(), ["RO2", "RO0", "RO1", "RO0"]);

    // It also stops when the connection ends in the middle.
    rotor.turn(300.0, None).unwrap();
    while told().len() < 5 {
        std::thread::sleep(Duration::from_millis(5));
    }
    rotor.close();
    while told().len() < 6 {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(told()[4..], ["RO2", "RO0"]);

    // And when the motor does not turn.
    motors.lock().unwrap().broken = true;
    let rotor = Rotor::connect(setup);
    connected(&rotor);
    rotor.turn(20.0, None).unwrap();
    let status = wait(&rotor, |s| s.fault.is_some());
    assert!(status.fault.unwrap().contains("was stopped"));
    assert_eq!(told()[6..], ["RO1", "RO0"]);
}
