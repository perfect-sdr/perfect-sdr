// SPDX-License-Identifier: MPL-2.0

//! A made-up Pluto behind a dish with a made-up QO-100, to try sending without a radio. Nothing leaves an antenna.
//!
//! cargo run --release -p perfect-sdr-engine --example pluto -- [port] [drift in Hz]
//!
//! Connect the app to pluto://127.0.0.1 and follow QO-100. What the app sends comes back a little weaker than the beacon at
//! about -30 dB.

use std::time::Duration;

use perfect_sdr_dsp::qo100::test_signal::Transponder;
use perfect_sdr_engine::pluto::made_up::{MadeUp, Setup};

/// Where the beacon arrives behind a converter for 9750 MHz.
const BEACON: f64 = 739_750_000.0;
/// What comes down is lower than what was sent.
const SHIFT: f64 = 8_089_500_000.0 - 9_750_000_000.0;

fn main() {
    let mut args = std::env::args().skip(1);
    let port: u16 = args.next().map_or(30_431, |a| a.parse().expect("port"));
    let drift: f64 = args.next().map_or(23_400.0, |a| a.parse().expect("drift"));
    let mut sky: Option<Transponder> = None;
    let radio = MadeUp::start_on(
        port,
        Setup {
            shift: SHIFT + drift,
            echo: 0.2,
            sky: Some(Box::new(move |rate, center, count| {
                let sky = match &mut sky {
                    Some(sky) if sky.rate() == f64::from(rate) => sky,
                    sky => {
                        let new = sky.insert(Transponder::new(rate, 0.0, 45.0));
                        new.crowd();
                        new
                    }
                };
                sky.offset = BEACON + drift - center;
                sky.block(count)
            })),
            ..Setup::default()
        },
    )
    .expect("the port is in use");
    println!(
        "Connect to {}. The converter is off by {drift} Hz.",
        radio.address()
    );
    loop {
        std::thread::sleep(Duration::from_secs(60));
    }
}
