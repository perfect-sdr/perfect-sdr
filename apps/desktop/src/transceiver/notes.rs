// SPDX-License-Identifier: MPL-2.0

//! How a radio has to be set so that a computer can control it, for the models people ask about most.
//!
//! The facts are from the manuals of the makers. The names of menus and what is chosen there stand here as the radio
//! shows them, and are not translated. A model that is not here gets the note of its maker.

/// What is said about a radio.
#[derive(Debug)]
pub struct Note {
    /// The files in `crates/rig/src/radios` this is about.
    pub of: &'static [&'static str],
    /// The cable, and what has to be installed for it.
    pub cable: &'static str,
    /// Entries of its menu: name and what to choose.
    pub menu: &'static [(&'static str, &'static str)],
    pub more: &'static [&'static str],
}

const ICOM_USB: &str = "A USB cable leads to the radio. On Windows, install the USB driver from the website of Icom before you plug it in.";
const CIV: &str = "The radio needs a CI-V cable at its REMOTE jack: one with a USB plug, or the CT-17 of Icom at a serial port.";
const YAESU_USB: &str = "A USB cable leads to the radio. On Windows, install the driver for virtual COM ports from the website of Yaesu before \
     you plug it in.";
const YAESU_CAT: &str = "The radio needs a CAT cable at its round jack with eight pins: the CT-62 of Yaesu or one with a USB plug.";
const KENWOOD_USB: &str = "A USB cable leads to the radio. On Windows, install the driver for virtual COM ports from the website of Kenwood before \
     you plug it in.";
const SERIAL: &str = "The radio has a serial port. It needs a straight serial cable, and a USB adapter if the computer has no such port.";
const USB: &str = "A USB cable leads to the radio.";

const ENHANCED: &str = "The radio shows two ports. Choose the one with Enhanced in its name.";
const FIRST: &str = "The radio shows two ports. Choose the first one.";
const FAST: &str = "Its spectrum needs the speed 115200.";
const TRANSCEIVE: &str = "CI-V Transceive can stay as it is.";
const WIRE: &str = "Commands cannot make this radio transmit. Choose RTS or DTR at Transceiver keying if your cable can do that.";
const DATA: &str = "The sound for digital modes goes through the same USB cable.";
const NETWORK: &str = "It can also be reached over the network.";

/// For the others of a maker, by the name of the maker.
pub const MAKERS: &[(&str, Note)] = &[
    (
        "Icom",
        Note {
            of: &[],
            cable: "Newer radios have a USB port and need the driver of Icom on Windows. Older ones need a CI-V cable at their REMOTE jack.",
            menu: &[("CI-V Baud Rate", "Auto")],
            more: &[
                "The CI-V address in the menu of the radio has to be the usual one, or be typed here.",
                TRANSCEIVE,
            ],
        },
    ),
    (
        "Yaesu",
        Note {
            of: &[],
            cable: "Newer radios have a USB port and need the driver of Yaesu on Windows. Older ones need a CAT cable.",
            menu: &[("CAT RATE", "38400 bps"), ("CAT RTS", "ENABLE")],
            more: &[ENHANCED],
        },
    ),
    (
        "Kenwood",
        Note {
            of: &[],
            cable: "Newer radios have a USB port and need the driver of Kenwood on Windows. Older ones need a serial cable.",
            menu: &[],
            more: &["The speed is in the menu of the radio. Any of them works."],
        },
    ),
    (
        "Elecraft",
        Note {
            of: &[],
            cable: "Use the cable of Elecraft that belongs to the radio, or its own USB port.",
            menu: &[("RS232", "38400")],
            more: &[],
        },
    ),
    (
        "Xiegu",
        Note {
            of: &[],
            cable: "Use the cable that came with the radio, or its own USB port.",
            menu: &[],
            more: &["The speed is 19200."],
        },
    ),
];

pub const MODELS: &[Note] = &[
    Note {
        of: &["icom-ic-7300", "icom-ic-7300mk2"],
        cable: ICOM_USB,
        menu: &[
            (
                "SET > Connectors > CI-V > CI-V USB Port",
                "Unlink from [REMOTE]",
            ),
            ("SET > Connectors > CI-V > CI-V USB Baud Rate", "115200"),
            ("SET > Connectors > USB SEND/Keying > USB SEND", "OFF"),
            ("SET > Connectors > DATA MOD", "USB"),
        ],
        more: &[FAST, DATA, TRANSCEIVE],
    },
    Note {
        of: &["icom-ic-7610"],
        cable: ICOM_USB,
        menu: &[
            (
                "SET > Connectors > CI-V > CI-V USB Port",
                "Unlink from [REMOTE]",
            ),
            ("SET > Connectors > CI-V > CI-V USB Baud Rate", "115200"),
            ("SET > Connectors > USB SEND/Keying > USB SEND", "OFF"),
            ("SET > Connectors > DATA1 MOD", "USB"),
        ],
        more: &[FAST, DATA, TRANSCEIVE, NETWORK],
    },
    Note {
        of: &["icom-ic-705"],
        cable: ICOM_USB,
        menu: &[
            ("SET > Connectors > USB SEND/Keying > USB SEND", "OFF"),
            ("SET > Connectors > DATA MOD", "USB"),
        ],
        more: &[FIRST, FAST, DATA, TRANSCEIVE, NETWORK],
    },
    Note {
        of: &["icom-ic-9700"],
        cable: ICOM_USB,
        menu: &[
            (
                "SET > Connectors > CI-V > CI-V USB Port",
                "Unlink from [REMOTE]",
            ),
            ("SET > Connectors > CI-V > CI-V USB Baud Rate", "115200"),
            ("SET > Connectors > USB SEND/Keying > USB SEND", "OFF"),
            ("SET > Connectors > DATA MOD", "USB"),
        ],
        more: &[FIRST, FAST, DATA, TRANSCEIVE, NETWORK],
    },
    Note {
        of: &["icom-ic-7100"],
        cable: ICOM_USB,
        menu: &[
            ("SET > Connectors > CI-V > CI-V Baud Rate", "Auto"),
            ("SET > Connectors > CI-V > CI-V Address", "88h"),
            ("SET > Connectors > DATA MOD", "USB"),
        ],
        more: &[FIRST, DATA, TRANSCEIVE],
    },
    Note {
        of: &["icom-ic-7600"],
        cable: ICOM_USB,
        menu: &[
            ("CI-V Baud Rate", "Auto"),
            ("CI-V Address", "7Ah"),
            ("USB Serial Function", "CI-V"),
            ("DATA1 MOD", "USB"),
        ],
        more: &[DATA, TRANSCEIVE],
    },
    Note {
        of: &["icom-ic-7200"],
        cable: ICOM_USB,
        menu: &[("CI-V Baud Rate", "Auto"), ("CI-V Address", "76h")],
        more: &[TRANSCEIVE],
    },
    Note {
        of: &["icom-ic-706mk2g"],
        cable: CIV,
        menu: &[("34 CI-V ADDRESS", "58H"), ("35 CI-V BAUD", "Auto")],
        more: &[
            "This menu comes when the radio is switched on while LOCK is held.",
            WIRE,
        ],
    },
    Note {
        of: &[
            "icom-ic-706",
            "icom-ic-706mk2",
            "icom-ic-725",
            "icom-ic-735",
        ],
        cable: CIV,
        menu: &[],
        more: &[WIRE],
    },
    Note {
        of: &["yaesu-ft-991a", "yaesu-ft-991"],
        cable: YAESU_USB,
        menu: &[
            ("031 CAT RATE", "38400 bps"),
            ("033 CAT RTS", "ENABLE"),
            ("070 DATA IN SELECT", "REAR"),
            ("072 DATA PORT SELECT", "USB"),
        ],
        more: &[ENHANCED, DATA],
    },
    Note {
        of: &["yaesu-ft-710"],
        cable: YAESU_USB,
        menu: &[("OPERATION SETTING > GENERAL > CAT-1 RATE", "38400bps")],
        more: &[ENHANCED, DATA],
    },
    Note {
        of: &["yaesu-ft-891"],
        cable: YAESU_USB,
        menu: &[("05-06 CAT RATE", "38400 bps"), ("05-08 CAT RTS", "ENABLE")],
        more: &[
            ENHANCED,
            "The USB cable carries no sound. Digital modes need an interface at the DATA jack.",
        ],
    },
    Note {
        of: &["yaesu-ftdx10", "yaesu-ftdx101d", "yaesu-ftdx101mp"],
        cable: YAESU_USB,
        menu: &[
            ("OPERATION SETTING > GENERAL > CAT RATE", "38400bps"),
            ("OPERATION SETTING > GENERAL > CAT RTS", "ENABLE"),
        ],
        more: &[ENHANCED, DATA],
    },
    Note {
        of: &["yaesu-ftdx3000"],
        cable: YAESU_USB,
        menu: &[
            ("037 CAT SELECT", "USB"),
            ("038 CAT RATE", "38400 bps"),
            ("040 CAT RTS", "ENABLE"),
            ("075 DATA IN SELECT", "USB"),
        ],
        more: &[ENHANCED, DATA],
    },
    Note {
        of: &["yaesu-ftdx1200"],
        cable: "The radio has a serial port. The SCU-17 of Yaesu connects it with a USB cable and also carries the sound.",
        menu: &[("039 CAT RATE", "38400 bps"), ("041 CAT RTS", "ENABLE")],
        more: &["With the SCU-17, choose the port with Enhanced in its name."],
    },
    Note {
        of: &["yaesu-ft-817"],
        cable: YAESU_CAT,
        menu: &[("14 CAT RATE", "38400")],
        more: &["A lower speed works too, but everything is shown later."],
    },
    Note {
        of: &["yaesu-ft-857", "yaesu-ft-897"],
        cable: YAESU_CAT,
        menu: &[("019 CAT RATE", "38400bps"), ("020 CAT/LIN/TUN", "CAT")],
        more: &["A lower speed works too, but everything is shown later."],
    },
    Note {
        of: &["kenwood-ts-480", "kenwood-ts-2000"],
        cable: SERIAL,
        menu: &[("56", "57600")],
        more: &["Switch the radio off and on after you have changed the speed."],
    },
    Note {
        of: &["kenwood-ts-590s"],
        cable: KENWOOD_USB,
        menu: &[
            ("61 (COM)", "115200"),
            ("62 (USB)", "115200"),
            ("63", "USB"),
        ],
        more: &[DATA],
    },
    Note {
        of: &["kenwood-ts-590sg"],
        cable: KENWOOD_USB,
        menu: &[
            ("67 (COM)", "115200"),
            ("68 (USB)", "115200"),
            ("69", "USB"),
        ],
        more: &[DATA],
    },
    Note {
        of: &["kenwood-ts-890s"],
        cable: KENWOOD_USB,
        menu: &[
            ("7-00 Baud Rate (COM Port)", "115200"),
            ("7-01 Baud Rate (Virtual Standard COM)", "115200"),
        ],
        more: &[FAST, DATA, NETWORK],
    },
    Note {
        of: &["usdx"],
        cable: "A micro USB cable that carries data leads to the (tr)uSDX. Some cables only charge. Windows and a Mac may need the driver of the \
             CH340 chip.",
        menu: &[],
        more: &[
            "With firmware 2.00u or newer the sound for digital modes, pictures and your voice goes through the same USB cable, without a sound card.",
            "From USB alone it transmits with about 0.5 W. The full power needs a supply at its other socket.",
        ],
    },
    Note {
        of: &["elecraft-k3"],
        cable: "The K3S has a USB port. The K3 has a serial port and needs a serial cable or the USB adapter of Elecraft.",
        menu: &[("CONFIG:RS232", "38400 / USB")],
        more: &["Choose USB in this menu only for the USB port of the K3S."],
    },
    Note {
        of: &["elecraft-k4"],
        cable: USB,
        menu: &[],
        more: &[NETWORK],
    },
    Note {
        of: &["elecraft-kx3"],
        cable: "The radio needs the USB cable of Elecraft that belongs to it.",
        menu: &[("MENU:RS232", "38400")],
        more: &["It begins with 4800, which works too, but everything is shown later."],
    },
    Note {
        of: &["qrp-labs-qmx"],
        cable: USB,
        menu: &[],
        more: &["The speed does not matter on this cable.", DATA],
    },
    Note {
        of: &["xiegu-g90"],
        cable: "Use the cable that came with the radio. It goes into the COM jack.",
        menu: &[],
        more: &["The speed is 19200."],
    },
    Note {
        of: &["xiegu-x6100"],
        cable: "Use the USB port of the radio that is marked DEV. Windows may need the driver for the chip CH342.",
        menu: &[],
        more: &[FIRST, "The speed is 19200.", DATA],
    },
    Note {
        of: &["lab599-tx-500"],
        cable: "The radio needs its CAT-USB cable at the CAT jack.",
        menu: &[],
        more: &["The speed is 9600."],
    },
];

/// The note about this radio, or the one for its maker.
pub fn note(id: &str, maker: &str) -> Option<&'static Note> {
    let own = MODELS.iter().find(|n| n.of.contains(&id));
    own.or_else(|| MAKERS.iter().find(|m| m.0 == maker).map(|m| &m.1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::{Language, set_language, t};

    #[test]
    fn every_note_is_about_a_radio_that_is_there() {
        let all = perfect_sdr_rig::definitions();
        let mut seen = Vec::new();
        for id in MODELS.iter().flat_map(|n| n.of) {
            assert!(all.iter().any(|d| d.id == *id), "{id}");
            assert!(!seen.contains(&id), "{id} is there twice");
            seen.push(id);
        }
        for (maker, _) in MAKERS {
            assert!(all.iter().any(|d| d.maker == *maker), "{maker}");
        }
        assert!(note("icom-ic-7850", "Icom").is_some());
        assert!(note("ptt-cable", "").is_none());
    }

    #[test]
    fn the_notes_are_translated() {
        let notes = MODELS.iter().chain(MAKERS.iter().map(|m| &m.1));
        let texts: Vec<_> = notes
            .flat_map(|n| n.more.iter().chain([&n.cable]))
            .copied()
            .collect();
        for language in [Language::German, Language::Turkish] {
            set_language(language);
            for text in &texts {
                assert_ne!(t(*text).as_ref(), *text, "{language:?}");
            }
        }
        set_language(Language::English);
    }
}
