// SPDX-License-Identifier: MPL-2.0

//! Every maker has names of his own for the same modes, and so has every program.

use Plain::*;

/// The modes the programs know.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Plain {
    Lsb,
    Usb,
    Cw,
    CwReversed,
    Am,
    Fm,
    Wfm,
    Rtty,
    RttyReversed,
    /// With the sound of the computer.
    DataLsb,
    DataUsb,
    DataFm,
    DataAm,
}

/// What a mode of a radio is, by its name there. Nothing for those only one maker has, such as C4FM.
pub fn plain(name: &str) -> Option<Plain> {
    Some(match name.to_uppercase().as_str() {
        "LSB" => Lsb,
        "USB" => Usb,
        "CW" | "CW-U" | "CW-N" | "CWU" => Cw,
        "CW-R" | "CW-L" | "CW-RN" | "CWR" | "CWL" => CwReversed,
        "AM" | "AM-N" => Am,
        "FM" | "FM-N" | "NFM" | "FMN" => Fm,
        "WFM" => Wfm,
        "RTTY" | "FSK" | "RTTY-L" => Rtty,
        "RTTY-R" | "FSK-R" | "RTTY-U" | "RTTYR" => RttyReversed,
        "LSB-D" | "LSB-D1" | "LSB-D2" | "LSB-D3" | "DATA-L" | "DATA-LSB" | "DIGL" | "DIG-L"
        | "PKT-L" | "PKTLSB" => DataLsb,
        "USB-D" | "USB-D1" | "USB-D2" | "USB-D3" | "DATA-U" | "DATA-USB" | "DIGU" | "DIG-U"
        | "PKT-U" | "PKTUSB" | "DATA" | "DIG" => DataUsb,
        "FM-D" | "DATA-FM" | "DATA-FM-N" | "PKT-FM" | "PKTFM" | "PKT" => DataFm,
        "AM-D" | "DATA-AM" | "PKTAM" => DataAm,
        _ => return None,
    })
}

/// The name this radio has for a mode, or for the one that sounds the same.
pub fn named(modes: &[String], wanted: Plain) -> Option<&String> {
    let find = |wanted| modes.iter().find(|m| plain(m) == Some(wanted));
    find(wanted).or_else(|| {
        find(match wanted {
            DataLsb => Lsb,
            DataUsb => Usb,
            DataFm => Fm,
            DataAm => Am,
            CwReversed => Cw,
            RttyReversed => Rtty,
            Rtty => DataLsb,
            _ => return None,
        })
    })
}

/// How wide it usually is, in Hz, for programs that want to know it of a radio that does not tell.
pub fn usual_width(mode: Option<Plain>) -> u32 {
    match mode {
        Some(Lsb | Usb | DataLsb | DataUsb) => 2400,
        Some(Cw | CwReversed | Rtty | RttyReversed) => 500,
        Some(Am | DataAm) => 6000,
        Some(Fm | DataFm) => 15_000,
        Some(Wfm) => 230_000,
        None => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_radio_has_its_own_names() {
        for (maker, data, cw) in [
            (vec!["USB", "CW", "USB-D", "CW-R"], "USB-D", "CW-R"),
            (vec!["USB", "CW-U", "CW-L", "DATA-U"], "DATA-U", "CW-L"),
            (vec!["USB", "CW"], "USB", "CW"),
        ] {
            let modes: Vec<String> = maker.into_iter().map(String::from).collect();
            assert_eq!(named(&modes, DataUsb).unwrap(), data);
            assert_eq!(named(&modes, CwReversed).unwrap(), cw);
            assert_eq!(named(&modes, Wfm), None);
        }
        assert_eq!(plain("C4FM"), None);
    }

    #[test]
    fn all_modes_of_the_radios_are_known_but_those_of_one_maker() {
        let own = [
            "PSK", "PSK-R", "DV", "DD", "C4FM", "C4FM-DN", "C4FM-VW", "ATV", "DATA-R", "SAM",
            "AM-SYNC", "FAX", "DRM", "ECSS-L", "ECSS-U",
        ];
        for radio in perfect_sdr_rig::definitions() {
            for (name, _) in &radio.modes {
                let known = plain(name).is_some() || own.contains(&name.as_str());
                assert!(known, "{}: {name}", radio.name);
            }
        }
    }
}
