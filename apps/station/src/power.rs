// SPDX-License-Identifier: MPL-2.0

//! Whether the computer gets enough power. A Raspberry Pi on a weak power supply or a power bank becomes slow, loses its
//! USB receiver, or stops.

use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::lock;

/// The warning stays for so long, because the voltage often drops only for moments.
const STAYS: Duration = Duration::from_secs(60);

/// What the owner reads.
pub const WEAK: &str = "The computer gets too little power. Use a stronger power supply or a better cable, or the radio may stop";

/// When the voltage was too low last.
static LAST: Mutex<Option<Instant>> = Mutex::new(None);

/// Looks at the sensor. Is to be called about once a second. True if it has just become weak.
pub fn look() -> bool {
    let is_low = cfg!(target_os = "linux") && is_low(Path::new("/sys/class/hwmon"));
    if !is_low {
        return false;
    }
    let was_weak = is_weak();
    *lock(&LAST) = Some(Instant::now());
    !was_weak
}

/// Whether the voltage was too low a moment ago.
pub fn is_weak() -> bool {
    lock(&LAST).is_some_and(|last| last.elapsed() < STAYS)
}

/// The kernel of a Raspberry Pi tells there whether the voltage was too low since it looked last.
fn is_low(sensors: &Path) -> bool {
    let sensors = std::fs::read_dir(sensors).into_iter().flatten().flatten();
    let says = |file: &Path, what: &str| {
        std::fs::read_to_string(file).is_ok_and(|text| text.trim() == what)
    };
    sensors.map(|sensor| sensor.path()).any(|sensor| {
        says(&sensor.join("name"), "rpi_volt") && says(&sensor.join("in0_lcrit_alarm"), "1")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_sensor_of_a_raspberry_pi() {
        let folder = std::env::temp_dir().join(format!("psdr-power-{}", std::process::id()));
        for (sensor, name) in [("hwmon0", "cpu_thermal"), ("hwmon1", "rpi_volt")] {
            std::fs::create_dir_all(folder.join(sensor)).unwrap();
            std::fs::write(folder.join(sensor).join("name"), format!("{name}\n")).unwrap();
        }
        assert!(!is_low(&folder));
        let alarm = folder.join("hwmon1/in0_lcrit_alarm");
        std::fs::write(&alarm, "0\n").unwrap();
        assert!(!is_low(&folder));
        std::fs::write(&alarm, "1\n").unwrap();
        assert!(is_low(&folder));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
