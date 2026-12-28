// SPDX-License-Identifier: MPL-2.0

//! The other devices of the Tailscale or NetBird that runs on this computer beside the app.
//!
//! Such a network has too many addresses to ask each of them, but its program knows who is there.

use std::net::Ipv4Addr;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::find::is_in_tunnel;

/// A program that does not answer in this time is left alone.
const WAIT: Duration = Duration::from_millis(1500);

const TAILSCALE: &[&str] = &[
    "tailscale",
    "/Applications/Tailscale.app/Contents/MacOS/Tailscale",
    "/usr/local/bin/tailscale",
    "/opt/homebrew/bin/tailscale",
    r"C:\Program Files\Tailscale\tailscale.exe",
];
const NETBIRD: &[&str] = &[
    "netbird",
    "/usr/local/bin/netbird",
    "/opt/homebrew/bin/netbird",
    r"C:\Program Files\NetBird\netbird.exe",
];

/// Those that are switched on now. A phone does not let an app ask another one.
pub fn peers() -> Vec<Ipv4Addr> {
    if cfg!(any(target_os = "ios", target_os = "android")) {
        return Vec::new();
    }
    let both = [
        std::thread::spawn(|| told(TAILSCALE).map(|t| of_tailscale(&t))),
        std::thread::spawn(|| told(NETBIRD).map(|t| of_netbird(&t))),
    ];
    let both = both.into_iter().filter_map(|b| b.join().ok().flatten());
    let mut all: Vec<Ipv4Addr> = both.flatten().collect();
    all.sort();
    all.dedup();
    all
}

/// What the first of these programs that is installed says about its network.
fn told(programs: &[&str]) -> Option<Value> {
    let start = |program: &&str| {
        let mut command = Command::new(program);
        command
            .args(["status", "--json"])
            // Without it the Tailscale of a Mac opens its window.
            .env("TAILSCALE_BE_CLI", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // No black window for a moment.
            command.creation_flags(0x0800_0000);
        }
        command.spawn().ok()
    };
    let mut child = programs.iter().find_map(start)?;
    let mut output = child.stdout.take()?;
    // Read beside it: a long answer does not fit into the pipe, and the program would wait for ever.
    let reader = std::thread::spawn(move || {
        let mut text = Vec::new();
        std::io::Read::read_to_end(&mut output, &mut text).map(|_| text)
    });
    let end = Instant::now() + WAIT;
    while let Ok(None) = child.try_wait() {
        if Instant::now() > end {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    serde_json::from_slice(&reader.join().ok()?.ok()?).ok()
}

fn of_tailscale(told: &Value) -> Vec<Ipv4Addr> {
    let peers = told["Peer"].as_object().into_iter().flatten();
    let there = peers.filter(|(_, p)| p["Online"] == true);
    let addresses = there.flat_map(|(_, p)| p["TailscaleIPs"].as_array().into_iter().flatten());
    addresses.filter_map(address).collect()
}

fn of_netbird(told: &Value) -> Vec<Ipv4Addr> {
    let peers = told["peers"]["details"].as_array().into_iter().flatten();
    let there = peers.filter(|p| p["status"] == "Connected" || p["status"] == "Idle");
    there.filter_map(|p| address(&p["netbirdIp"])).collect()
}

/// Nobody outside of such a network is asked, whatever the program says.
fn address(told: &Value) -> Option<Ipv4Addr> {
    let text = told.as_str()?;
    let address = text.split('/').next()?.parse().ok()?;
    is_in_tunnel(address).then_some(address)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn knows_the_devices_of_both() {
        let told = json!({"Self": {"TailscaleIPs": ["100.64.0.1"]}, "Peer": {
            "a": {"Online": true, "TailscaleIPs": ["100.64.0.2", "fd7a:115c:a1e0::2"]},
            "b": {"Online": false, "TailscaleIPs": ["100.64.0.3"]},
            "c": {"Online": true, "TailscaleIPs": ["192.0.2.3"]},
        }});
        assert_eq!(of_tailscale(&told), [Ipv4Addr::new(100, 64, 0, 2)]);
        let told = json!({"peers": {"details": [
            {"netbirdIp": "100.92.10.3", "status": "Connected"},
            {"netbirdIp": "100.92.10.4/16", "status": "Idle"},
            {"netbirdIp": "100.92.10.5", "status": "Connecting"},
        ]}});
        let both = [Ipv4Addr::new(100, 92, 10, 3), Ipv4Addr::new(100, 92, 10, 4)];
        assert_eq!(of_netbird(&told), both);
        for nothing in [json!({"Peer": null}), json!({"peers": {"details": null}})] {
            assert!(of_tailscale(&nothing).is_empty() && of_netbird(&nothing).is_empty());
        }
    }

    #[test]
    fn a_program_that_is_not_there_says_nothing() {
        assert_eq!(told(&["perfect-sdr-has-no-such-program"]), None);
    }
}
