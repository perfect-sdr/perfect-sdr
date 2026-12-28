// SPDX-License-Identifier: MPL-2.0

//! The texts of the info buttons for the tools.

use super::{devices, dstar, files, if_output, scan, sweep, tune, voice, web};

pub const TUNE: &str = "Tune with a carrier";
pub const RANGE: &str = "Range";
pub const SWEEP: &str = "Sweep with the S meter";
pub const SCAN: &str = "Search with the transceiver";
pub const VOICE: &str = "Voice messages of the app";
pub const DSTAR: &str = "D-STAR";
pub const DEVICES: &str = "Devices beside the radio";
pub const IF: &str = "SDR at the IF output";
pub const FILES: &str = "Own radio files";
pub const WEB: &str = "Radio files from the website";

pub const HELP: &[(&str, &str)] = &[
    (
        TUNE,
        "Sends a weak carrier so that you can tune an amplifier or an antenna tuner. It ends by itself, and then power and mode \
         are as they were. It needs Allow transmitting. Listen first whether the frequency is free.",
    ),
    (
        tune::POWER,
        "The part of the full power of the radio. Tuners and amplifiers need little; look into their manual.",
    ),
    (
        tune::TIME,
        "The carrier is off after this time at the latest.",
    ),
    (
        tune::MODE,
        "The mode in which the radio sends a carrier. By itself takes FM, AM or RTTY, whichever the radio has. In CW many radios \
         send nothing until the Morse key is down.",
    ),
    (
        tune::WITH_DEVICE,
        "Starts the antenna tuner beside the radio together with the carrier, and ends the carrier when the tuner is ready.",
    ),
    (RANGE, "What the sweep and the search go through."),
    (
        sweep::RANGE,
        "A ham band, or your own range from one frequency to another.",
    ),
    (
        sweep::STEP,
        "The distance between two frequencies. Take about the width of the filter, so that nothing is missed.",
    ),
    (
        SWEEP,
        "The radio steps through the range and its S meter draws a picture of it. This works with every radio that tells how strong \
         a signal is. It only listens. At the end the radio goes back to where it was. Click into the picture to listen there.",
    ),
    (
        sweep::DWELL,
        "How long the radio stays on each step. The highest level counts, so more time also finds signals with breaks.",
    ),
    (
        sweep::PASSES,
        "Once ends after one pass. Otherwise it goes on until you stop it, and the waterfall gets a line for each pass.",
    ),
    (
        SCAN,
        "The radio goes from one frequency to the next until it hears a signal, and lists what it has found. If you stop it on a \
         signal the radio stays there, otherwise it goes back to where it was.",
    ),
    (
        scan::WHERE,
        "Range goes through the range above. Memories goes through your saved frequencies.",
    ),
    (
        scan::THRESHOLD,
        "How strong a signal has to be. Squelch opens works with radios that tell the state of their squelch.",
    ),
    (scan::GO_ON, "When the search leaves a signal by itself."),
    (
        scan::SKIPPED,
        "Frequencies at which the search never stops, such as disturbances. Skip in the list adds one.",
    ),
    (
        VOICE,
        "Up to 12 messages, such as your CQ call. Record them here or take a WAV file. They leave through the transceiver while \
         Allow transmitting is on. Without a transceiver they leave through the SDR, or go into a recording.",
    ),
    (
        voice::REPEAT,
        "How long to listen before the message is sent again. Any key ends it, and so does the key of the radio.",
    ),
    (
        voice::ENDS,
        "Ends the repeating as soon as somebody answers this strongly.",
    ),
    (
        voice::NAME,
        "Type a name here, then press Name at a message.",
    ),
    (
        DSTAR,
        "For Icom radios with D-STAR, such as IC-705, IC-7100, IC-9100 and IC-9700. Read shows what is set in the radio, \
         Set the radio changes it. Nothing is transmitted by that.",
    ),
    (
        dstar::FIELDS[0],
        "Your callsign as the radio sends it. Behind a / there can be a note of up to 4 letters.",
    ),
    (
        dstar::FIELDS[1],
        "CQCQCQ is for everybody. A callsign finds that station through the gateways.",
    ),
    (
        dstar::FIELDS[2],
        "The callsign of the repeater. The letter for its port is the eighth sign.",
    ),
    (
        dstar::FIELDS[3],
        "The repeater the signal goes on to. With G as the eighth sign it is the gateway.",
    ),
    (
        dstar::FIELDS[4],
        "Up to 20 letters that are sent with your voice.",
    ),
    (
        dstar::LISTEN,
        "Asks the radio again and again who is received.",
    ),
    (
        dstar::REPEATER,
        "Keeps the two repeaters above with the frequency of the radio under this name.",
    ),
    (
        DEVICES,
        "Antenna tuners, amplifiers and antenna switches with a serial port or a network port. Their state is shown here, and \
         they can be switched. Tuning needs Allow transmitting.",
    ),
    (
        devices::SWITCH,
        "Connects the devices that are chosen below.",
    ),
    (
        devices::TELLS,
        "Tells them where the radio is, so that they are ready before you transmit.",
    ),
    (
        devices::CHOOSES,
        "Switches to the antenna for the band as soon as the radio changes the band, but never while it transmits.",
    ),
    (
        devices::ANTENNAS,
        "Which antenna belongs to which band, such as 80 m 1, 40 m 1, 20 m 2.",
    ),
    (
        devices::SLOTS[0].model,
        "The LDG needs an adapter for 3.3 or 5 V at the jack for its meter.",
    ),
    (
        devices::SLOTS[1].model,
        "Choose yours. The speed of the serial port is found by itself.",
    ),
    (
        devices::SLOTS[2].model,
        "The app switches port A of the Antenna Genius.",
    ),
    (
        devices::SLOTS[0].address,
        "The serial port, such as COM3 or /dev/ttyUSB0, or an address in the network, such as 192.168.1.30:4001.",
    ),
    (
        devices::SLOTS[1].address,
        "The serial port, such as COM3 or /dev/ttyUSB0, or an address in the network, such as 192.168.1.31.",
    ),
    (
        devices::SLOTS[2].address,
        "Its address in the network, such as 192.168.1.32.",
    ),
    (
        IF,
        "For an SDR that is connected to the IF output of the radio. Its receiver stays at the IF, and the picture shows what is \
         around the frequency of the radio. Tuning the receiver tunes the radio.",
    ),
    (
        if_output::SWITCH,
        "Holds the selected receiver at the IF. Follow transceiver rests meanwhile.",
    ),
    (
        if_output::TURNED,
        "For radios whose IF has higher frequencies at its lower end. If the picture runs the wrong way when you tune the radio, change \
         this.",
    ),
    (
        if_output::MIDDLE,
        "The frequency at the IF output, from the manual of the radio.",
    ),
    (
        if_output::OFFSETS,
        "How far the IF moves in a mode, such as LSB 1500, USB -1500, CW 700.",
    ),
    (
        FILES,
        "A radio that the app does not know needs a text file and no program. Start from the file of a similar radio, change its lines, \
         try them with your radio and save it. Then its name is in the list of models.",
    ),
    (
        files::NAME,
        "Small letters, digits and -. With the name of a file of the app yours takes its place.",
    ),
    (
        files::LINE,
        "The line that is chosen below. Enter begins a new line.",
    ),
    (
        WEB,
        "Brings files for new radios and corrections without a new version of the app. Only files with the signature of the project are \
         taken.",
    ),
    (
        web::BY_ITSELF,
        "Asks perfect-sdr.github.io once a day. Nothing about you or your radio is sent.",
    ),
];
