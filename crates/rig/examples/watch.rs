// SPDX-License-Identifier: MPL-2.0

//! Shows what a transceiver says for a while, to try it without the app:
//!
//! ```text
//! cargo run -p perfect-sdr-rig --example watch -- localhost:4532
//! cargo run -p perfect-sdr-rig --example watch -- 192.168.1.20 USER PASSWORD
//! cargo run -p perfect-sdr-rig --example watch -- /dev/ttyUSB0 icom
//! ```

use std::time::Duration;

use perfect_sdr_rig::{Address, Place, Rig, definition};

fn main() {
    let mut words = std::env::args().skip(1);
    let host = words.next().unwrap_or("localhost".into());
    let address = match (words.next(), words.next()) {
        (Some(user), Some(password)) => Address::Icom {
            host,
            user,
            password,
        },
        (Some(radio), None) => Address::Radio {
            radio: definition(&radio).expect("the name of a file in src/radios"),
            place: match host.contains(':') {
                true => Place::Network {
                    host,
                    user: String::new(),
                    password: String::new(),
                },
                false => Place::Serial {
                    port: host,
                    baud: None,
                },
            },
            civ: None,
        },
        _ => Address::Rigctld(host),
    };
    let rig = Rig::connect(address);
    let mut last = None;
    for _ in 0..600 {
        let status = rig.status();
        if last.as_ref() != Some(&status) {
            println!("{status:?}");
            last = Some(status);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    rig.close();
}
