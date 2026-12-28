// SPDX-License-Identifier: MPL-2.0

//! Signal lights on USB, and a message in the network for programs that have a light of any other kind.
//!
//! Blynclights of Embrava and Busylights of Kuando are found by themselves. On Linux an ordinary user may only use them
//! with [`UDEV_RULE`]. Phones and tablets have none.

mod report;
mod usb;

use std::collections::HashMap;
use std::net::{ToSocketAddrs, UdpSocket};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

pub use report::{Blink, Color, Kind, music};

/// To be written to `/etc/udev/rules.d/70-signal-light.rules`, after which the light has to be plugged in again.
pub const UDEV_RULE: &str = "\
KERNEL==\"hidraw*\", ATTRS{idVendor}==\"2c0d\", TAG+=\"uaccess\"
KERNEL==\"hidraw*\", ATTRS{idVendor}==\"0e53\", TAG+=\"uaccess\"
KERNEL==\"hidraw*\", ATTRS{idVendor}==\"27bb\", TAG+=\"uaccess\"
KERNEL==\"hidraw*\", ATTRS{idVendor}==\"04d8\", ATTRS{idProduct}==\"f848\", TAG+=\"uaccess\"
";

/// How often the thread looks whether the light belongs to somebody else by now.
const LOOK: Duration = Duration::from_millis(50);

/// A light that is plugged in.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct LightInfo {
    pub kind: Kind,
    pub name: String,
    /// Where the system has it. It can change when the light is plugged in again.
    pub path: String,
}

impl LightInfo {
    /// The pieces of music that it can play. Empty if it has no loudspeaker.
    pub fn music(&self) -> &'static [&'static str] {
        music(self.kind)
    }
}

/// The lights that are plugged in, always in the same order.
pub fn find() -> Vec<LightInfo> {
    let mut lights: Vec<_> = usb::devices()
        .into_iter()
        .filter_map(|device| {
            let (kind, name) = report::known(device.vendor, device.product)?;
            Some(LightInfo {
                kind,
                name: name.into(),
                path: device.path,
            })
        })
        .collect();
    lights.sort_by(|a, b| a.path.cmp(&b.path));
    lights
}

/// Who may switch which light, by its path. The last one who wanted something has the highest number.
static TURNS: LazyLock<Mutex<HashMap<String, u64>>> = LazyLock::new(Mutex::default);

fn turns() -> MutexGuard<'static, HashMap<String, u64>> {
    TURNS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Switches a light on for so many seconds, or until [`off`] with 0. Something shown before ends. The music is the place
/// in [`LightInfo::music`], and a light without a loudspeaker ignores it. Returns when the light is on.
pub fn show(
    light: &LightInfo,
    color: Color,
    blink: Blink,
    seconds: u32,
    music: Option<usize>,
) -> Result<(), String> {
    let path = light.path.clone();
    let write = move |report: &[u8]| usb::write(&path, report);
    show_with(light, color, blink, seconds, music, write)
}

/// Switches a light off. An app does this before it ends, because some lights stay on without it.
pub fn off(light: &LightInfo) -> Result<(), String> {
    let mut turns = turns();
    *turns.entry(light.path.clone()).or_default() += 1;
    usb::write(&light.path, &report::off(light.kind))
}

fn show_with(
    light: &LightInfo,
    color: Color,
    blink: Blink,
    seconds: u32,
    music: Option<usize>,
    write: impl Fn(&[u8]) -> Result<(), String> + Send + 'static,
) -> Result<(), String> {
    let kind = light.kind;
    let path = light.path.clone();
    let turn = {
        // Held while writing, so that the end of the last one cannot switch off this one.
        let mut turns = turns();
        let turn = turns.entry(path.clone()).or_default();
        *turn += 1;
        write(&report::on(kind, color, blink, music))?;
        *turn
    };
    let start = Instant::now();
    let end = (seconds > 0).then(|| Duration::from_secs(seconds.into()));
    let alive = report::keep_alive(kind);
    if end.is_none() && alive.is_none() {
        return Ok(());
    }
    let run = move || {
        let mut last = start;
        loop {
            std::thread::sleep(LOOK);
            let turns = turns();
            if turns.get(&path) != Some(&turn) {
                return;
            }
            if end.is_some_and(|end| start.elapsed() >= end) {
                // It may be unplugged by now.
                let _ = write(&report::off(kind));
                return;
            }
            if let Some((report, pause)) = &alive
                && last.elapsed() >= *pause
            {
                last = Instant::now();
                if write(report).is_err() {
                    return;
                }
            }
        }
    };
    std::thread::Builder::new()
        .name("light".into())
        .spawn(run)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// A message for a program that has a light: one JSON object such as
/// `{"kind":"alarm","title":"New country","text":"Q1ABC on 14.025 MHz"}`. All three are texts for people except `kind`,
/// which is one word that a program can choose a color by.
pub fn message(kind: &str, title: &str, text: &str) -> String {
    serde_json::json!({"kind": kind, "title": title, "text": text}).to_string()
}

/// Sends one datagram to `host:port`. Nobody tells whether it arrived. The address may be that of a whole network, such
/// as 192.168.1.255.
pub fn udp(address: &str, text: &str) -> Result<(), String> {
    let address = address.trim();
    let target = address
        .to_socket_addrs()
        .ok()
        .and_then(|mut all| all.next())
        .ok_or_else(|| format!("\"{address}\" is no address such as 192.168.1.20:5000"))?;
    let own = if target.is_ipv4() {
        "0.0.0.0:0"
    } else {
        "[::]:0"
    };
    let send = || {
        let socket = UdpSocket::bind(own)?;
        if target.is_ipv4() {
            socket.set_broadcast(true)?;
        }
        socket.send_to(text.as_bytes(), target)
    };
    send()
        .map(|_| ())
        .map_err(|e| format!("Nothing could be sent to {address}: {e}"))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::mpsc::channel;

    use super::*;

    const RED: Color = Color(255, 0, 0);
    const SOON: Duration = Duration::from_secs(20);

    fn light(path: &str, kind: Kind) -> LightInfo {
        LightInfo {
            kind,
            name: "Test".into(),
            path: path.into(),
        }
    }

    #[test]
    fn goes_off_by_itself() {
        let light = light("test 1", Kind::Blynclight);
        let (sender, reports) = channel();
        let write = move |report: &[u8]| sender.send(report.to_vec()).map_err(|e| e.to_string());
        show_with(&light, RED, Blink::Fast, 1, None, write).unwrap();
        let on = report::on(light.kind, RED, Blink::Fast, None);
        assert_eq!(reports.try_recv().unwrap(), on);
        assert!(reports.try_recv().is_err());
        assert_eq!(reports.recv_timeout(SOON).unwrap(), report::off(light.kind));
        // The thread has ended.
        assert!(reports.recv_timeout(SOON).is_err());
    }

    #[test]
    fn the_last_one_wins() {
        let light = light("test 2", Kind::Busylight);
        let heard = Arc::new(Mutex::new(Vec::new()));
        for (color, seconds) in [(RED, 1), (Color(0, 0, 255), 0)] {
            let heard = heard.clone();
            let write = move |report: &[u8]| {
                heard.lock().unwrap().push(report.to_vec());
                Ok(())
            };
            show_with(&light, color, Blink::Steady, seconds, None, write).unwrap();
        }
        // The first one would have switched it off by now.
        std::thread::sleep(Duration::from_millis(1300));
        assert_eq!(heard.lock().unwrap().len(), 2);
        *turns().get_mut("test 2").unwrap() += 1;
    }

    #[test]
    fn tells_if_a_light_is_gone() {
        let gone = light("/no/such/light", Kind::Busylight);
        assert!(show(&gone, RED, Blink::Steady, 1, None).is_err());
        assert!(off(&gone).is_err());
    }

    #[test]
    fn sends_a_message() {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        socket.set_read_timeout(Some(SOON)).unwrap();
        let address = socket.local_addr().unwrap().to_string();
        let text = message("alarm", "New \"country\"", "Q1ABC\n14.025");
        udp(&format!(" {address} "), &text).unwrap();
        let mut heard = [0; 500];
        let count = socket.recv(&mut heard).unwrap();
        let heard: serde_json::Value = serde_json::from_slice(&heard[..count]).unwrap();
        assert_eq!(heard["kind"], "alarm");
        assert_eq!(heard["title"], "New \"country\"");
        assert_eq!(heard["text"], "Q1ABC\n14.025");
        for wrong in ["", "127.0.0.1", "127.0.0.1:x"] {
            assert!(udp(wrong, "x").is_err());
        }
    }

    #[test]
    fn the_rule_knows_every_maker() {
        for (vendor, _) in report::ids() {
            assert!(UDEV_RULE.contains(&format!("\"{vendor:04x}\"")));
        }
    }
}
