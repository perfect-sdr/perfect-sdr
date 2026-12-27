// SPDX-License-Identifier: MPL-2.0

//! A station and an app in the same private network. Needs a server, so it is only run by `headscale.sh` beside this file.

use std::io::{ErrorKind, Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use perfect_sdr_tailnet::{APP, STATION, Settings, State, Tailnet};

fn settings(folder: &std::path::Path, name: &str) -> Settings {
    Settings {
        file: folder.join(format!("{name}.json")),
        server: "https://localhost:18443".into(),
        name: name.into(),
        key: String::new(),
    }
}

fn wait(what: &str, tailnet: &Tailnet, wanted: impl Fn(&State) -> bool) -> State {
    let start = Instant::now();
    loop {
        let state = tailnet.state();
        if wanted(&state) {
            println!("{what} after {:?}", start.elapsed());
            return state;
        }
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "{what}: {state:?}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Does what a person does on the page.
fn sign_in(tailnet: &Tailnet) {
    let State::SignIn(page) = wait("asked", tailnet, |s| matches!(s, State::SignIn(_))) else {
        unreachable!()
    };
    let id = page.rsplit('/').next().unwrap();
    let config = std::env::var("HEADSCALE_CONFIG_FILE").unwrap();
    let done = Command::new("headscale")
        .args([
            "-c",
            &config,
            "auth",
            "register",
            "--user",
            "me",
            "--auth-id",
            id,
        ])
        .output()
        .unwrap();
    assert!(done.status.success(), "{done:?}");
    wait("let in", tailnet, |s| matches!(s, State::Ready(_)));
}

#[test]
#[ignore = "needs a Headscale server"]
fn the_app_reaches_the_station() {
    let folder: PathBuf = std::env::temp_dir().join(format!("psdr-tailnet-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    // The door of the station: it says everything back.
    let door = TcpListener::bind("127.0.0.1:0").unwrap();
    let near = door.local_addr().unwrap();
    std::thread::spawn(move || {
        for guest in door.incoming() {
            let mut guest = guest.unwrap();
            std::thread::spawn(move || {
                let mut heard = [0; 4096];
                while let Ok(count @ 1..) = guest.read(&mut heard) {
                    guest.write_all(&heard[..count]).unwrap();
                }
            });
        }
    });
    let station = Tailnet::start(settings(&folder, STATION)).unwrap();
    station.share(near, 7388);
    sign_in(&station);
    let State::Ready(place) = station.state() else {
        unreachable!()
    };

    let app = Tailnet::start(settings(&folder, APP)).unwrap();
    assert!(app.stations().is_empty(), "nobody is signed in");
    sign_in(&app);
    let found = app.stations();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!((found[0].name.as_str(), found[0].address), (STATION, place));

    for host in [
        place.to_string(),
        STATION.into(),
        format!("{STATION}.home.example"),
    ] {
        let start = Instant::now();
        let mut line = app.dial(&host, 7388).unwrap().unwrap();
        println!("{host} connected after {:?}", start.elapsed());
        line.set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let start = Instant::now();
        let said: Vec<u8> = (0..200_000_u32).map(|i| i as u8).collect();
        let (mut mouth, copy) = (line.try_clone().unwrap(), said.clone());
        std::thread::spawn(move || mouth.write_all(&copy).unwrap());
        let mut heard = vec![0; said.len()];
        line.read_exact(&mut heard).unwrap();
        assert!(heard == said);
        println!("200 kB there and back after {:?}", start.elapsed());
    }
    // Everything else goes the usual way.
    assert!(app.dial("192.168.1.2", 7388).is_none());
    assert!(app.dial("shack.local", 7388).is_none());
    assert!(app.dial("100.99.99.99", 7388).is_none());
    let closed = app.dial(&place.to_string(), 7389).unwrap().unwrap_err();
    assert!(matches!(
        closed.kind(),
        ErrorKind::ConnectionRefused | ErrorKind::TimedOut
    ));

    // It is known the next time.
    drop(app);
    let app = Tailnet::start(settings(&folder, APP)).unwrap();
    let start = Instant::now();
    assert!(app.dial(&place.to_string(), 7388).unwrap().is_ok());
    println!("again after {:?}", start.elapsed());
    drop((app, station));
    std::fs::remove_dir_all(folder).unwrap();
}
