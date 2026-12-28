// SPDX-License-Identifier: MPL-2.0

//! The texts of the info buttons for everything a transceiver can do.

use super::{beside, face, menu, send, setup};

pub const HELP: &[(&str, &str)] = &[
    (
        "Transceiver tab",
        "The radio beside your computer or on the network: what it is tuned to, its meters, buttons and sliders. It needs no SDR.",
    ),
    (
        super::PAGE,
        "Radio has the controls, Menu the settings in the menu of the radio, Macros your own buttons, Connections the radios you use, Programs lets other programs use \
         the radio through this one, and Tools has the rest.",
    ),
    (
        "Transmitting",
        "Makes your radio transmit. Everything here works only while Allow transmitting is on.",
    ),
    (
        "Transceiver transmit",
        "Holds the key of the radio, which sends what its own microphone hears. Press again to let it go. It also ends after the \
         longest time that is set under Transmit in the settings.",
    ),
    (
        "Transceiver speak",
        "Sends your voice from the microphone of this device through the radio. Press again to end it.",
    ),
    (
        "Transceiver stop",
        "Ends everything that is being sent, at once.",
    ),
    (
        "Transceiver controls",
        "What the connected radio can do by itself: its modes, switches and values, and your macros. A macro is a command from the \
         manual of the radio that you keep under a name.",
    ),
    (
        "Frequencies of the radio",
        "Turn a digit with the mouse wheel, or press above it for more and below it for less. Holding goes on. With the keyboard, \
         left and right go from digit to digit and up and down change it. Type a frequency in MHz to go there at once. ALT makes \
         everything that tunes on this page turn the second frequency.",
    ),
    (
        "Meters of the radio",
        "The signal while the radio receives. While it sends, everything it measures then, such as power, SWR and ALC. The thin line \
         is the highest value of the last seconds.",
    ),
    (
        "Tuning bars",
        "Pull the scale past the mark to tune finely, or go one step with the arrow keys. Below, every band has a line with the place of \
         the radio in it; press one to go there. Band spread shows the present band in 2, 4 or 8 parts, so each is easier to hit.",
    ),
    (
        "Sets of sliders",
        "A set shows only the sliders that are needed for one thing, such as speech or Morse code. All shows every slider of the radio.",
    ),
    (
        "Layout of the page",
        "Hide what you do not need, change the order and the groups, and make buttons of your own: for a mode, a value, a macro or a \
         command. Every radio model has a layout of its own. It can be saved as a file and given to others.",
    ),
    (
        face::CLOCK,
        "How the clock on the transceiver page shows the time.",
    ),
    (
        face::DATE,
        "How the clock on the transceiver page shows the date.",
    ),
    (
        beside::SPECTRUM,
        "Newer radios, such as the IC-7300, IC-705 and TS-890, send the spectrum of their own screen. It becomes a radio of the app with \
         its own waterfall. A click in it tunes your radio if Follow transceiver is Both ways. It has no sound; that comes from the \
         radio. On a USB cable the speed must be 115200.",
    ),
    (
        beside::SUB_SPECTRUM,
        "Radios with two receivers, such as the IC-7610 and IC-9700, can send the spectrum of the second one too. It becomes a radio \
         of the app like the first one, and a click in it tunes the second frequency.",
    ),
    (
        menu::FIND,
        "The settings your radio has in its own menu, read and changed from here. For some radios the app knows them all by name; for \
         the others use the numbers in the manual. A value is written as the radio has it, for example with zeros in front. Note the \
         old value before you change one.",
    ),
    (
        beside::UPLINK,
        "While the satellite you follow is above the horizon, your radio gets the frequency to send on, corrected for the Doppler shift \
         again and again. Second frequency suits a radio that also receives; split is switched on for the pass. Main frequency suits a \
         radio that only sends while the app receives. Sub band is for radios with two receivers, XIT for a send frequency close by. \
         With Main frequency while sending a radio with one frequency goes there when you transmit through the app, and back afterwards.",
    ),
    (
        setup::MODEL,
        "The radio on the cable or in the network. If yours is not in the list, take the most similar one of the same maker, or \
         put a file for it into the folder of own radio files.",
    ),
    (
        setup::PORT,
        "The serial port of the cable. Many radios show two on one USB cable; the first is usually the one for commands. Plug the \
         cable out and in again to see which one it is.",
    ),
    (
        setup::SPEED,
        "By itself tries the usual speeds of the radio. Choose one only if that does not work, the same as in its menu.",
    ),
    (
        setup::CIV,
        "The address of an Icom or Xiegu radio on its bus, as 94 for an IC-7300. Empty is the usual one of the model.",
    ),
    (
        send::ALLOWED,
        "Lets the app make your radio transmit, for example for your voice, Morse code or digital modes. It is off after every start, \
         and only you can switch it on, not a program that controls the app. You need a licence for the frequency you send on.",
    ),
    (
        setup::KEYING,
        "Command tells the radio over its connection to transmit. RTS and DTR do it with a wire of the serial port, as older \
         interfaces need it. With VOX the radio hears the sound and does it by itself, which has to be switched on in its menu.",
    ),
    (
        setup::KEY_PORT,
        "The serial port with the RTS or DTR wire, if it is another one than that of the radio.",
    ),
    (
        send::SOUND,
        "The sound card that leads into the radio: the one inside the radio, which appears with its USB cable, or an interface \
         between them. Nothing that is to be sent ever comes out of another loudspeaker.",
    ),
    (
        send::LEVEL,
        "How loud the sound for the radio is. Turn it up until the ALC of the radio begins to move and then a little back. Too loud \
         makes a broad and ugly signal.",
    ),
];
