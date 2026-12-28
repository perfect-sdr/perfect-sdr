// SPDX-License-Identifier: MPL-2.0

//! The texts of the info buttons about the saved radios and how they are connected.

use super::garage::*;

pub const HELP: &[(&str, &str)] = &[
    (
        "Saved radios",
        "The radios you use, each with its own settings. A click on one makes it the active one, which everything else in the app \
         works with. Several can be connected at the same time; the others go on in the background and are never keyed.",
    ),
    (
        "Active radio",
        "The settings here belong to the radio with this name. The others are on the page Connections of the Transceiver screen.",
    ),
    (
        NAME,
        "What you call this radio. Without a name it is called like its model.",
    ),
    (
        FIND,
        "Type a part of the name, such as 7300 or ft-8, or choose the maker first.",
    ),
    (
        "Set up your radio",
        "What has to be chosen in the menu of the radio, from the manual of its maker. The names are those the radio shows.",
    ),
    (
        "Find my radio",
        "Asks at all serial ports whether the chosen model is there, at each of its speeds. Only a harmless question is sent, \
         nothing is changed, and the radio does not transmit. Ports that other radios use here are left out.",
    ),
    (
        AT_START,
        "Connects this radio when the app starts. Without it you connect it yourself.",
    ),
    (
        ASK_OFF,
        "When you disconnect the radio, the app asks whether it shall also switch it off, if the radio can do that.",
    ),
    (
        FULL,
        "The window fills the screen whenever the app starts. Without it the app opens as you left it.",
    ),
    (
        ROUND,
        "How often the app looks at frequency, mode and meters. A longer time helps with a slow cable or when other programs use \
         the same radio.",
    ),
    (
        IN_FRONT,
        "While you use another program, the app does not ask the radio for anything, so that it does not get in the way. While \
         something is sent it always looks.",
    ),
    (
        PATIENCE,
        "How long the app waits for an answer. A longer time helps if the connection breaks again and again.",
    ),
    (
        FLOW,
        "With flow control the radio stops the computer over two wires of the cable while it is busy. Only change it if the cable \
         or its adapter needs something else.",
    ),
    (
        RTS_WIRE,
        "Whether this wire of the serial port is on while the radio is connected. Some interfaces take their power from it, others \
         key the radio with it. Then it must be off.",
    ),
    (
        DTR_WIRE,
        "Whether this wire of the serial port is on while the radio is connected. Some interfaces take their power from it, others \
         key the radio with it. Then it must be off.",
    ),
    (
        S_OFFSET,
        "Added to the S meter, if it shows too little or too much. 6 dB are one S unit.",
    ),
    (
        S_SCALE,
        "Stretches the S meter around S9: with 110 everything is a tenth farther from S9.",
    ),
    (
        ROLE,
        "Keeps several radios on the same frequency and mode. One leads, and the others follow when it is tuned. Nothing is sent \
         with them because of that.",
    ),
    (
        WHAT,
        "Whether this radio takes over the frequency, the mode or both from the one that leads.",
    ),
    (
        SHIFT,
        "How far this radio stands from the one that leads, for example 116000000 for a transverter from 28 to 144 MHz. Below it \
         with a minus.",
    ),
    (
        BACK,
        "Tuning this radio also moves the one that leads, and with it all others.",
    ),
];
