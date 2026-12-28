// SPDX-License-Identifier: MPL-2.0

//! What there is to set for a rotator, and the words about it.

use perfect_sdr_rotor::{Protocol, dde};

use crate::dialogs::Item;
use crate::station::*;

/// The switch that connects it.
pub const SWITCH: &str = "Rotator";
pub const PAGE: &str = "Rotator";
pub const NAME: &str = "Rotator name";
pub const TYPE: &str = "Rotator type";
pub const ADDRESS: &str = "Rotator address";
pub const SECOND: &str = "Elevation address";
pub const PORTS: &str = "Serial ports";
pub const BAUD: &str = "Rotator port speed";
pub const DATA_BITS: &str = "Rotator data bits";
pub const PARITY: &str = "Rotator parity";
pub const STOP_BITS: &str = "Rotator stop bits";
/// Switches, because both lines are on with almost every controller.
pub const DTR_OFF: &str = "Rotator DTR line off";
pub const RTS_OFF: &str = "Rotator RTS line off";
pub const POLL: &str = "Rotator refresh";
pub const AXES: &str = "Rotator turns";
pub const LEFT: &str = "Rotator left end";
pub const RIGHT: &str = "Rotator right end";
pub const LOWEST: &str = "Rotator lowest elevation";
pub const HIGHEST: &str = "Rotator highest elevation";
pub const OFFSET: &str = "Rotator direction offset";
pub const OFFSET_UP: &str = "Rotator elevation offset";
pub const MOTOR: &str = "Rotator motor speed";
pub const SPEED: &str = "Degrees per second";
pub const SPEED_UP: &str = "Degrees per second up";
pub const PARKING: &str = "Rotator parking place";
pub const STEP: &str = "Rotator step";
pub const WIDTH: &str = "Beam width";
/// A switch.
pub const BOTH_WAYS: &str = "Antenna works to both sides";
pub const BANDS: &str = "Bands of the antenna";
/// These are switches.
pub const BY_BAND: &str = "Choose the rotator by band";
pub const FOLLOW: &str = "Rotator follows the satellite";
pub const PARK_AFTER: &str = "Park after a pass";
/// What is typed to turn by hand.
pub const TURN: &str = "Turn the antenna to";
pub const PATH: &str = "Path of the antenna";
pub const HEADINGS: &str = "Kept directions";
/// The name of a new one.
pub const HEADING: &str = "Name of the direction";
/// All rotators, see `several.rs`.
pub const LIST: &str = "Your rotators";
pub const FACE: &str = "Dial face";
pub const MARKINGS: &str = "Dial markings";
pub const RIM: &str = "Dial rim";
pub const GLOSS: &str = "Dial gloss";
pub const PICTURE: &str = "Rotator map picture";
/// These are switches of the map and of the log.
pub const FIELDS_ON_MAP: &str = "Locators on the rotator map";
pub const NIGHT_ON_MAP: &str = "Night on the rotator map";
pub const SPOTS_ON_MAP: &str = "Spots on the rotator map";
pub const FULL_LOG: &str = "All diagnostics of the rotator";
/// What is typed to send it to the controller.
pub const COMMAND: &str = "Rotator command";
/// Switches that let other programs turn the antenna, and their ports.
pub const FOR_HAMLIB: &str = "Rotator server as Hamlib";
pub const FOR_PST: &str = "Rotator server as PstRotator";
pub const FOR_N1MM: &str = "Rotator server for N1MM";
pub const HAMLIB_AT: &str = "Hamlib port";
pub const PST_AT: &str = "PstRotator port";
pub const N1MM_AT: &str = "N1MM port";
pub const OTHERS: &str = "Other computers may turn the antenna";
pub const TRACKER: &str = "Track with";

/// Not connected again while one of them is being typed.
pub(super) const FIELDS: [&str; 9] = [
    ADDRESS, SECOND, LEFT, RIGHT, LOWEST, HIGHEST, OFFSET, OFFSET_UP, SPEED,
];
pub const TEXTS: [&str; 24] = [
    NAME, ADDRESS, SECOND, LEFT, RIGHT, LOWEST, HIGHEST, OFFSET, OFFSET_UP, SPEED, SPEED_UP,
    PARKING, WIDTH, BANDS, TURN, HEADINGS, HEADING, LIST, PICTURE, COMMAND, HAMLIB_AT, PST_AT,
    N1MM_AT, FOUND,
];
/// What the list of countries is searched for.
pub const FOUND: &str = "Find a country";
/// Those that are off at the first start, beside the first three.
pub const SWITCHES: [&str; 12] = [
    DTR_OFF,
    RTS_OFF,
    BOTH_WAYS,
    BY_BAND,
    NIGHT_ON_MAP,
    FIELDS_ON_MAP,
    SPOTS_ON_MAP,
    FULL_LOG,
    FOR_HAMLIB,
    FOR_PST,
    FOR_N1MM,
    OTHERS,
];

const YAESU: &str = "Yaesu GS-232";
const YAESU_SILENT: &str = "Yaesu GS-232, no answers";
const EASYCOMM_1: &str = "EasyComm 1";
const EASYCOMM_2: &str = "EasyComm 2";
const EASYCOMM_3: &str = "EasyComm 3, SatNOGS";
const SPID: &str = "SPID Rot2Prog, MD-01";
const ROT1PROG: &str = "SPID Rot1Prog";
const DCU: &str = "Hy-Gain DCU-1, Rotor-EZ";
const GREEN_HERON: &str = "Green Heron RT-20, RT-21";
const M2: &str = "M2 RC2800PX";
const M2_TWO: &str = "M2 RC2800PRKX2SU";
const PROSISTEL: &str = "Prosistel D, CBOX";
const RADANT: &str = "Radant AZ, AZV";
const YAESU_RADIO: &str = "Yaesu transceiver";
const HAMLIB: &str = "Hamlib";
const PST: &str = "PstRotator";
/// The one at the station whose radio is used.
pub const FAR: &str = "Remote station";
const KINDS: [(&str, Protocol); 16] = [
    (YAESU, Protocol::Yaesu),
    (YAESU_SILENT, Protocol::YaesuSilent),
    (EASYCOMM_1, Protocol::EasyComm1),
    (EASYCOMM_2, Protocol::EasyComm2),
    (EASYCOMM_3, Protocol::EasyComm3),
    (SPID, Protocol::Spid),
    (ROT1PROG, Protocol::Rot1Prog),
    (DCU, Protocol::Dcu1),
    (GREEN_HERON, Protocol::GreenHeron),
    (M2, Protocol::M2),
    (M2_TWO, Protocol::M2Prkx),
    (PROSISTEL, Protocol::Prosistel),
    (RADANT, Protocol::Radant),
    (YAESU_RADIO, Protocol::YaesuRadio),
    (HAMLIB, Protocol::Rotctld),
    (PST, Protocol::PstRotator),
];
pub const TYPES: &[&str] = &[
    YAESU,
    YAESU_SILENT,
    EASYCOMM_1,
    EASYCOMM_2,
    EASYCOMM_3,
    SPID,
    ROT1PROG,
    DCU,
    GREEN_HERON,
    M2,
    M2_TWO,
    PROSISTEL,
    RADANT,
    YAESU_RADIO,
    HAMLIB,
    PST,
    FAR,
];
pub(super) const USUAL: &str = "Usual";
pub const BAUDS: &[&str] = &[
    USUAL, "600", "1200", "2400", "4800", "9600", "19200", "38400", "57600", "115200", "460800",
];
pub const BOTH: &str = "Direction and elevation";
pub(super) const FLAT: &str = "Direction only";
pub const AXES_ALL: &[&str] = &[BOTH, FLAT];
pub const STEPS: &[&str] = &["1°", "2°", "3°", "5°", "10°"];
const POLLS: &[&str] = &["0.25 s", "0.5 s", "1 s", "2 s", "5 s"];
/// What the controller has itself.
pub(super) const AS_IT_IS: &str = "By itself";
pub const SHORT: &str = "Short path";
pub const LONG: &str = "Long path";
pub(super) const ODD: &str = "Odd";
pub(super) const EVEN: &str = "Even";
pub(super) const THEME: &str = "Theme";
/// The colors for the dials.
pub(super) const COLORS: [(&str, u32); 10] = [
    ("Black", 0x101214),
    ("Gray", 0x6b7178),
    ("Silver", 0xc3c8ce),
    ("White", 0xf6f7f8),
    ("Cream", 0xf3ead2),
    ("Brass", 0xb08d4c),
    ("Red", 0xc23b35),
    ("Orange", 0xe8923a),
    ("Green", 0x2f9e62),
    ("Blue", 0x2f6fb5),
];
const COLOR_NAMES: &[&str] = &[
    THEME, "Black", "Gray", "Silver", "White", "Cream", "Brass", "Red", "Orange", "Green", "Blue",
];
pub const NOBODY: &str = "Nobody";

/// The values of the options at the first start.
pub const OPTIONS: [(&str, &str); 15] = [
    (TYPE, YAESU),
    (BAUD, USUAL),
    (AXES, BOTH),
    (STEP, "2°"),
    (DATA_BITS, USUAL),
    (PARITY, USUAL),
    (STOP_BITS, USUAL),
    (POLL, "0.5 s"),
    (MOTOR, AS_IT_IS),
    (PATH, SHORT),
    (FACE, THEME),
    (MARKINGS, THEME),
    (RIM, THEME),
    (GLOSS, "25 %"),
    (TRACKER, NOBODY),
];

/// The choices of an option.
pub fn entries(name: &str) -> Option<Vec<&'static str>> {
    Some(match name {
        TYPE => TYPES.to_vec(),
        BAUD => BAUDS.to_vec(),
        AXES => AXES_ALL.to_vec(),
        STEP => STEPS.to_vec(),
        DATA_BITS => vec![USUAL, "7", "8"],
        PARITY => vec![USUAL, ODD, EVEN],
        STOP_BITS => vec![USUAL, "1", "2"],
        POLL => POLLS.to_vec(),
        MOTOR => vec![AS_IT_IS, "1", "2", "3", "4", "5", "6", "7", "8", "9"],
        PATH => vec![SHORT, LONG],
        FACE | MARKINGS | RIM => COLOR_NAMES.to_vec(),
        GLOSS => vec!["0 %", "25 %", "50 %", "75 %", "100 %"],
        TRACKER if cfg!(windows) => vec![NOBODY, "Nova", "Orbitron"],
        // Other systems have no DDE.
        TRACKER => vec![NOBODY],
        _ => return None,
    })
}

pub(super) fn tracker(name: &str) -> Option<dde::Tracker> {
    match name {
        "Nova" => Some(dde::Tracker::Nova),
        "Orbitron" => Some(dde::Tracker::Orbitron),
        _ => None,
    }
}

/// The texts of the info buttons.
pub const HELP: &[(&str, &str)] = &[
    (
        "Rotator tab",
        "Turns the antenna: by dial, by map, to a callsign, a locator or a country, and after a satellite. Alt and the arrow keys turn it too, with Shift by one degree.",
    ),
    (
        SWITCH,
        "Connects the rotator that is set up here, also after the next start. The antenna does not move until you turn it or let it follow a satellite.",
    ),
    (
        "Rotator settings",
        "Which rotator you have, where it is connected and how far it can turn.",
    ),
    (
        TYPE,
        "What the controller of your rotator understands. Many self-built and other controllers imitate the Yaesu GS-232, also ERC, FoxDelta and ARS-USB of EA4TX. Hamlib and PstRotator are programs that know many more; they have to run.",
    ),
    (
        ADDRESS,
        "The serial port with the cable, such as COM3 or /dev/ttyUSB0, or the address of a controller in the network with its port, such as 192.168.1.30:4001. For Hamlib and PstRotator the computer on which they run; empty is this one.",
    ),
    (
        PORTS,
        "What is plugged into this computer now. A press takes it as the address.",
    ),
    (
        BAUD,
        "How fast controller and computer talk over the cable. Usual fits as long as nobody changed it in the controller.",
    ),
    (AXES, "Whether the rotator can also raise the antenna."),
    (
        LEFT,
        "Where the rotator stops when it turns to the left. 0 for a stop in the north, -180 for one in the south. Also keeps the antenna away from a wall or a cable.",
    ),
    (
        RIGHT,
        "Where it stops when it turns to the right: 360 for one turn from the north, 450 for a Yaesu with overlap, 180 for a stop in the south.",
    ),
    (LOWEST, "The antenna is never turned below this elevation."),
    (
        HIGHEST,
        "The antenna is never raised beyond this. With 180 it may go over the top: then a pass across the stop or straight overhead is followed without a gap.",
    ),
    (
        PARKING,
        "Where the antenna goes with Park, such as 180 for the south, or 0 90 for north and straight up. Empty is the place that is set in the controller, if it has one.",
    ),
    (
        STEP,
        "The antenna moves when the satellite is this far from it. Small steps are exact, large ones spare the motor. A third of the beam width of the antenna is enough.",
    ),
    (
        FOLLOW,
        "Turns the antenna to the satellite you have chosen. It waits at the place of the rise three minutes before. Off after every start of the app, so that nothing moves by surprise.",
    ),
    (
        PARK_AFTER,
        "Turns the antenna to its parking place when the satellite has set.",
    ),
    (
        TURN,
        "A direction such as 245, direction and elevation such as 245 30, a grid locator such as JN58, a callsign or a country. This ends following a satellite.",
    ),
    (
        "Rotator now",
        "Where the antenna points and what it is doing.",
    ),
    ("Move the antenna", "Turns it a little, or stops it."),
    (
        "Stop the rotator",
        "Stops at once, also following a satellite.",
    ),
    (
        "Park the rotator",
        "Turns the antenna to its parking place.",
    ),
    ("Turn left", "Turns the antenna 10° to the left."),
    ("Turn right", "Turns the antenna 10° to the right."),
    ("Raise antenna", "Raises the antenna by 5°."),
    ("Lower antenna", "Lowers the antenna by 5°."),
    (
        "Turn around",
        "Turns the antenna by 180°, because shortwave also arrives the long way around the earth.",
    ),
    (
        "Turn to the contact",
        "Turns the antenna to the station in the line of a new contact, or to the contact chosen in the logbook: to its locator, or to the place that the callbook or its callsign tells.",
    ),
    (
        "Follow with the antenna",
        "What the antenna does by itself.",
    ),
    (
        NAME,
        "What this rotator is called in the app, such as Beam or Dish. Only needed with several rotators.",
    ),
    (
        LIST,
        "All your rotators. Each one has its own settings, and all that are switched on stay connected at the same time. The one you choose is shown and turned.",
    ),
    (
        SECOND,
        "For a rotator with two controllers: where the one for the elevation is connected. Empty if one controller does both.",
    ),
    (
        OFFSET,
        "Added to every direction, for an antenna that does not point where the controller says. A controller whose zero is in the south and cannot be changed needs 180.",
    ),
    (
        OFFSET_UP,
        "The same for the elevation, for an antenna that is mounted at a slant.",
    ),
    (
        POLL,
        "How often the controller is asked where the antenna is. Old controllers may need more time.",
    ),
    (
        MOTOR,
        "How fast the motor turns, for controllers of Yaesu and M2 that can set it. By itself leaves it as it is in the controller.",
    ),
    (
        SPEED,
        "How many degrees the antenna turns in a second. The way through a pass is planned with it. A Yaesu G-5500 makes about 6 degrees across and 3 degrees up.",
    ),
    (SPEED_UP, "How many degrees the antenna rises in a second."),
    (
        DATA_BITS,
        "How a letter is sent over the cable. Usual is right for almost every controller.",
    ),
    (
        PARITY,
        "A check of each letter on the cable. Usual is none.",
    ),
    (
        STOP_BITS,
        "The pause after each letter. Usual is right for almost every controller.",
    ),
    (
        DTR_OFF,
        "Switches the line DTR of the cable off. Most interfaces want it on or do not care, a few restart or turn with it.",
    ),
    (RTS_OFF, "The same for the line RTS."),
    (
        WIDTH,
        "The opening angle of the antenna in degrees, as its data sheet has it. The dial and the map show it. Empty shows only the direction.",
    ),
    (
        BOTH_WAYS,
        "For an antenna that receives the same from the back, such as a dipole or a magnetic loop. The rotator then takes the shorter way to one of the two sides.",
    ),
    (
        BANDS,
        "The bands this antenna is for, such as 20m 15m 10m. With Choose the rotator by band it is chosen when you go to one of them.",
    ),
    (
        BY_BAND,
        "Chooses the rotator that has the band of your receiver or transceiver among its bands. Nothing turns by that.",
    ),
    (
        PATH,
        "Which way around the earth is taken to a station, a locator, a country or a place on the map. On shortwave the long path is often better at dawn and dusk. A direction in degrees stays as it is.",
    ),
    (
        "Countries of the rotator",
        "All countries and islands of the amateur radio list with their direction. A press turns the antenna there.",
    ),
    (
        HEADINGS,
        "Directions and places you need often. A press turns the antenna there.",
    ),
    (
        HEADING,
        "What the direction is called, such as Repeater or Japan.",
    ),
    (
        "Keep this direction",
        "Keeps what is typed under Turn to, or where the antenna points now if nothing is typed.",
    ),
    (
        "Rotator dials",
        "Where the antenna points. A click on a dial turns it there, and the needle can be dragged. The mark shows where it is going.",
    ),
    (
        FACE,
        "The color of the dials behind the numbers. Theme takes the colors of the app.",
    ),
    (MARKINGS, "The color of the scale and the numbers."),
    (RIM, "The color of the ring around the dials."),
    (GLOSS, "How much the glass of the dials shines."),
    (
        "Colors of the dials",
        "Sets the dials back to the colors of the theme.",
    ),
    (
        "Rotator map",
        "The world, or the earth around your station with every direction right. A double click turns the antenna to that place. The wheel makes it larger, the mouse moves it.",
    ),
    (FIELDS_ON_MAP, "Draws the squares of the grid locators."),
    (
        NIGHT_ON_MAP,
        "Darkens the part of the earth where it is night.",
    ),
    (SPOTS_ON_MAP, "Shows the stations of the list of DX spots."),
    (
        PICTURE,
        "A picture of the earth of your own for the map, twice as wide as high, from 180° west to 180° east. Empty draws the map from lines.",
    ),
    (
        FOUND,
        "Shows only the countries with these letters in their name or their prefix.",
    ),
    (
        "Rotator log",
        "Everything that is sent to the controller and comes back, with the time. It helps when a rotator does not do what it should.",
    ),
    (
        FULL_LOG,
        "Also shows the questions for the position, several every second.",
    ),
    (
        COMMAND,
        "Sends a line to the controller as it is typed, for example to calibrate it. The answer stands in the log. For SPID type bytes such as 57 00 1f 20.",
    ),
    (
        "Calibrate a Yaesu",
        "The steps for controllers with the commands of the GS-232.",
    ),
    (
        FOR_HAMLIB,
        "Other programs turn the antenna through this app, as if it was rotctld of Hamlib: Gpredict, WSJT-X helpers, Log4OM and many more.",
    ),
    (
        FOR_PST,
        "Other programs turn the antenna through this app, as if it was PstRotator with its UDP control.",
    ),
    (
        FOR_N1MM,
        "The contest program N1MM Logger+ turns the antenna through this app, as if it was N1MM Rotor.",
    ),
    (
        HAMLIB_AT,
        "The TCP port on which the app answers as Hamlib. Usual is 4533.",
    ),
    (
        PST_AT,
        "The UDP port on which the app answers as PstRotator. Usual is 12000. Answers go to the port behind it.",
    ),
    (N1MM_AT, "The UDP port for N1MM Logger+. Usual is 12040."),
    (
        OTHERS,
        "Lets programs on other computers turn the antenna. None of these ways has a password, so allow it only in a network you trust.",
    ),
    (
        TRACKER,
        "Turns the antenna after the satellite that Nova for Windows or Orbitron follows, over DDE. Only on Windows. Off after every start of the app.",
    ),
];

/// One sentence about a setting.
pub const ABOUT: &[(&str, &str)] = &[
    (TYPE, "What the controller understands."),
    (ADDRESS, "A serial port, or an address in the network."),
    (SECOND, "Only if the elevation has a controller of its own."),
    (PORTS, "Plugged in now."),
    (AXES, "What the motors can do."),
    (LEFT, "In degrees. -180 for a stop in the south."),
    (RIGHT, "In degrees. More than 360 for an overlap."),
    (HIGHEST, "180 if the antenna may go over the top."),
    (OFFSET, "180 if the zero of the controller is in the south."),
    (PARKING, "Direction, and elevation behind it."),
    (WIDTH, "In degrees, for the dial and the map."),
    (BANDS, "Such as 20m 15m 10m."),
    (STEP, "It moves when the satellite is so far away."),
    (FOLLOW, "Off after every start of the app."),
    (TRACKER, "Off after every start of the app."),
    (OTHERS, "None of these ways has a password."),
];

/// What there is to set. `way` is the chosen type.
/// Its connection and its ends are set at the station.
fn far_settings() -> Vec<(&'static str, Item)> {
    let left_out = [
        ADDRESS,
        PORTS,
        SECOND,
        AXES,
        LEFT,
        RIGHT,
        LOWEST,
        HIGHEST,
        OFFSET,
        OFFSET_UP,
        BOTH_WAYS,
        POLL,
        BAUD,
        DATA_BITS,
        PARITY,
        STOP_BITS,
        DTR_OFF,
        RTS_OFF,
        PARKING,
        "Connection",
    ];
    let mut all = settings(HAMLIB);
    all.retain(|(name, _)| !left_out.contains(name));
    all
}

pub fn settings(way: &str) -> Vec<(&'static str, Item)> {
    use Item::*;
    if way == FAR {
        return far_settings();
    }
    let kind = protocol(way);
    let program = kind.is_program();
    let serial = !program && !crate::MOBILE;
    let port = if cfg!(windows) {
        "COM3"
    } else if cfg!(target_os = "macos") {
        "/dev/cu.usbserial"
    } else {
        "/dev/ttyUSB0"
    };
    let mut items = vec![
        (LIST, Own(Station::rotator_list)),
        (NAME, Text("Such as Beam")),
        (SWITCH, Check),
        (TYPE, Options),
        (
            ADDRESS,
            Text(match way {
                HAMLIB => "localhost:4533",
                PST => "localhost:12000",
                _ if crate::MOBILE => "192.168.1.30:4001",
                _ => port,
            }),
        ),
    ];
    if serial {
        items.push((PORTS, Own(Station::rotator_ports)));
    }
    if !program {
        items.push((SECOND, Text("Empty if one does both")));
    }
    items.extend([
        ("How far it turns", Heading),
        (AXES, Options),
        (LEFT, Text("0")),
        (RIGHT, Text("360")),
        (LOWEST, Text("0")),
        (HIGHEST, Text("90")),
        (OFFSET, Text("0")),
        (OFFSET_UP, Text("0")),
        (SPEED, Text("3")),
        (SPEED_UP, Text("2")),
        (PARKING, Text("180 0")),
        ("Antenna", Heading),
        (WIDTH, Text("Such as 60")),
        (BOTH_WAYS, Check),
        (BANDS, Text("20m 15m 10m")),
        (BY_BAND, Check),
        ("Satellites", Heading),
        (STEP, Options),
        (FOLLOW, Check),
        (PARK_AFTER, Check),
        ("Connection", Heading),
        (POLL, Options),
    ]);
    if kind.speeds() > 0 {
        items.push((MOTOR, Options));
    }
    if serial {
        items.extend([
            (BAUD, Options),
            (DATA_BITS, Options),
            (PARITY, Options),
            (STOP_BITS, Options),
            (DTR_OFF, Check),
            (RTS_OFF, Check),
        ]);
    }
    items.extend([
        ("Dials and map", Heading),
        (FACE, Options),
        (MARKINGS, Options),
        (RIM, Options),
        (GLOSS, Options),
        (
            "Colors of the dials",
            State(Station::dial_words, Station::dial_deed),
        ),
    ]);
    if !crate::MOBILE {
        items.push((PICTURE, Text("Such as /home/me/earth.jpg")));
        items.extend([
            ("Other programs", Heading),
            (FOR_HAMLIB, Check),
            (HAMLIB_AT, Text("4533")),
            (FOR_PST, Check),
            (PST_AT, Text("12000")),
            (FOR_N1MM, Check),
            (N1MM_AT, Text("12040")),
            (OTHERS, Check),
        ]);
    }
    if cfg!(windows) {
        items.push((TRACKER, Options));
    }
    items
}

pub fn note(way: &str) -> &'static str {
    match way {
        HAMLIB => {
            "Start its program rotctld with the number of your rotator first, for example: rotctld -m 603 -r /dev/ttyUSB0. \
             rotctl -l lists all numbers."
        }
        FAR => {
            "The rotator at the remote station whose radio you use. Its ends and its place for parking are set there, and turning has \
             to be allowed there."
        }
        PST => {
            "Switch on UDP Control in the setup of PstRotator. Its answers arrive on the port behind its own."
        }
        EASYCOMM_1 => {
            "This version cannot tell where the antenna is and cannot stop it. Take a newer one if the controller has it."
        }
        YAESU_SILENT => {
            "For a controller without a wire back. The app shows where it sent the antenna, not where it is."
        }
        DCU => {
            "For DCU-1, DCU-2 and DCU-3, RC1, YRC-1, Rotor-EZ, RotorCard, and ERC set to DCU-1. Those of Hy-Gain itself do not \
             tell where the antenna is."
        }
        M2_TWO => {
            "This controller has a port for each axis. Enter the one for the elevation as well."
        }
        YAESU_RADIO => {
            "For a rotator that is plugged into an FT-2000, FTDX5000 or FTDX9000. The port must not be in use for the \
             transceiver at the same time."
        }
        _ if crate::MOBILE => {
            "This device has no serial ports. Use a controller in the network, a small box that puts a serial port into the \
             network, or Hamlib on a computer."
        }
        _ => {
            "Try the ends with somebody in sight of the antenna first. The rotator is only turned between them."
        }
    }
}

pub(super) fn protocol(name: &str) -> Protocol {
    let kind = KINDS.iter().find(|k| k.0 == name);
    kind.map_or(Protocol::Yaesu, |k| k.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_has_an_explanation() {
        let named = |name: &str| HELP.iter().any(|h| h.0 == name);
        for way in TYPES {
            for (name, item) in settings(way) {
                assert!(matches!(item, Item::Heading) || named(name), "{name}");
            }
            assert!(!note(way).is_empty());
        }
        for (name, ..) in super::super::DEEDS {
            assert!(named(name), "{name}");
        }
        for name in TYPES.iter().filter(|t| **t != FAR) {
            assert!(KINDS.iter().any(|k| k.0 == *name), "{name}");
        }
        for kind in Protocol::ALL {
            assert!(KINDS.iter().any(|k| k.1 == kind), "{kind:?}");
        }
    }

    #[test]
    fn every_option_can_be_what_it_is_at_first() {
        for (name, value) in OPTIONS {
            assert!(entries(name).unwrap().contains(&value), "{name}");
        }
        for (name, _) in COLORS {
            assert!(COLOR_NAMES.contains(&name), "{name}");
        }
    }
}
