// SPDX-License-Identifier: MPL-2.0

//! Text that is sent in packets: messages, a status and the own place for APRS.

use perfect_sdr_dsp::packet::{self, Address, Packet};
use perfect_sdr_orbit::Location;

use super::*;

/// An APRS message is not longer.
const MESSAGE: usize = 67;

/// The place as APRS writes it, with the sign for a house.
fn aprs_place(latitude: f64, longitude: f64, comment: &str) -> String {
    let part = |value: f64, digits: usize, signs: [char; 2]| {
        let hundredths = (value.abs() * 6_000.0).round() as u64;
        let (degrees, rest) = (hundredths / 6_000, hundredths % 6_000);
        let sign = signs[usize::from(value < 0.0)];
        let minutes = format!("{:02}.{:02}", rest / 100, rest % 100);
        format!("{degrees:0digits$}{minutes}{sign}")
    };
    let north = part(latitude, 2, ['N', 'S']);
    let east = part(longitude, 3, ['E', 'W']);
    format!("!{north}/{east}-{comment}")
}

/// The content of an APRS message or, to nobody, of a status.
fn aprs_text(to: &str, text: &str, number: u32) -> Result<String, String> {
    if to.is_empty() {
        return Ok(format!(">{text}"));
    }
    let to: Address = to.parse().map_err(|()| {
        format!(
            "\"{to}\" is no callsign for APRS, it has up to 6 letters and digits, such as Q1ABC-9"
        )
    })?;
    if text.chars().count() > MESSAGE {
        return Err(format!("An APRS message has up to {MESSAGE} letters"));
    }
    if text.contains(['|', '~', '{']) {
        return Err("An APRS message cannot have the signs |, ~ and {".into());
    }
    Ok(format!(":{:<9}:{text}{{{number}", to.to_string()))
}

/// A callsign without what stands before or after a slash, as packets need it.
fn bare(call: &str) -> Result<Address, String> {
    let longest = call.trim().split('/').max_by_key(|p| p.len());
    let address = longest.and_then(|c| c.parse().ok());
    address.ok_or_else(|| match call.trim() {
        "" => "Enter your callsign in Settings, Station first".into(),
        call => format!("{call} does not fit into a packet, which has 6 letters and digits"),
    })
}

impl Station {
    /// Sends a text with packets, in APRS to one station or as a status.
    pub fn send_packet(&mut self, way: PacketWay, to: &str, text: &str) -> Result<(), String> {
        let content = match way {
            PacketWay::Hf300 if to.is_empty() => text.to_string(),
            _ => aprs_text(to, text, self.outgoing.number + 1)?,
        };
        self.send_frame(way, &content)?;
        self.outgoing.number = (self.outgoing.number + 1) % 9_999;
        self.note_posted(to, text);
        self.outgoing.said = match to {
            "" => text.to_string(),
            to => format!("To {to}: {text}"),
        };
        Ok(())
    }

    fn send_frame(&mut self, way: PacketWay, content: &str) -> Result<(), String> {
        let rx = self.receivers.get(self.selected_on(self.digital_place()));
        let rx = rx.ok_or("Connect a radio first")?;
        let hz = match (way, rx.mode) {
            (PacketWay::Afsk1200, Mode::Nfm) => 1_700.0,
            (PacketWay::Afsk1200, _) => return Err("Choose NFM for packets with 1200 baud".into()),
            (PacketWay::Hf300, Mode::Usb | Mode::Lsb) => {
                let hz = self.digital_offset(rx).abs();
                if !(SENT.0 + 200.0..=SENT.1 - 200.0).contains(&hz) {
                    return Err(
                        "Tune so that the packets lie 500 to 2500 Hz beside the frequency".into(),
                    );
                }
                hz
            }
            (PacketWay::Hf300, _) => return Err("Choose USB for packets with 300 baud".into()),
            (PacketWay::Fsk9600, _) => {
                return Err("Packets with 9600 baud can only be received".into());
            }
        };
        let own = bare(self.text("Callsign"))?;
        // Signs that begin with APZ are for programs without one of their own.
        let to = "APZPSD".parse().expect("a good address");
        let via = match way {
            PacketWay::Afsk1200 => vec!["WIDE1-1".parse().expect("a good address")],
            _ => Vec::new(),
        };
        let packet = Packet::broadcast(own, to, via, content);
        let sound = packet::sound(way, &packet, hz);
        self.send_load("Packet".into(), Load::Sound(sound), self.digital_place())?;
        self.outgoing.packet = Some(packet.line());
        Ok(())
    }

    /// Sends the own place with APRS.
    pub fn send_aprs_place(&mut self) -> Result<(), String> {
        let DigitalWork::Packets(way) = self.digital_work() else {
            return Err("Choose Packet 1200, APRS as the digital mode first".into());
        };
        let home = Location::from_grid(self.text("Grid locator"));
        let home = home.ok_or("Enter your grid locator in Settings, Station first")?;
        let comment = self.fill_in(self.text(TEXT).trim(), "FM")?;
        let place = aprs_place(home.latitude, home.longitude, &comment);
        self.send_frame(way, &place)?;
        self.note_posted("", &place);
        self.outgoing.said = "Your position".into();
        self.texts.insert(TEXT, String::new());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_what_aprs_expects() {
        assert_eq!(
            aprs_place(49.0583, -72.0292, "hello"),
            "!4903.50N/07201.75W-hello"
        );
        assert_eq!(aprs_place(-0.5, 9.99999, ""), "!0030.00S/01000.00E-");
        assert_eq!(aprs_text("Q1ABC-9", "hi", 7).unwrap(), ":Q1ABC-9  :hi{7");
        assert_eq!(aprs_text("", "hi", 7).unwrap(), ">hi");
        assert!(aprs_text("Q1ABCDEF", "hi", 7).is_err());
        assert!(aprs_text("Q1ABC", "a{b", 7).is_err());
        assert!(aprs_text("Q1ABC", &"x".repeat(68), 7).is_err());
    }

    #[test]
    fn a_packet_has_only_the_callsign() {
        assert_eq!(bare("EA8/q1abc/P").unwrap().to_string(), "Q1ABC");
        assert_eq!(bare("Q1ABC-7").unwrap().to_string(), "Q1ABC-7");
        assert!(bare("").is_err() && bare("Q1ABCDEFG").is_err());
    }
}
