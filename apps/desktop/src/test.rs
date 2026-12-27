// SPDX-License-Identifier: MPL-2.0

//! Opens the whole app without a screen and uses it like a person or an assistant would.
//!
//! Every test has a home folder of its own, reaches nothing but this computer and sees no USB sticks, so it can run on
//! a computer where the real app is in use. The radios are those that make up their signals.

mod awards;
mod broadcast;
mod cards;
mod digital;
mod everywhere;
mod ft8;
mod logbook;
mod on_air;
mod online_logs;
mod outgoing;
mod own;
mod radio;
mod radios;
mod reader;
mod remote;
mod rotator;
mod shared;
mod spots;
mod sync;
mod tools;
mod transceiver;
mod welcome;

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use gpui::{Entity, Modifiers, Pixels, Size, TestAppContext, VisualTestContext, point, px, size};
use perfect_sdr_engine::use_no_devices;
use serde_json::{Value, json};

use crate::commands::{self, Outcome};
use crate::config;
use crate::mcp;
use crate::station::{Start, Station, date_at, now};

/// A server on this computer that gives these answers, one per connection. It returns what it was asked.
pub fn web(
    answers: Vec<(&'static str, &'static str)>,
) -> (String, std::thread::JoinHandle<Vec<String>>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let thread = std::thread::spawn(move || {
        let answer = |(status, body): (&str, &str)| {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                stream.read_exact(&mut byte).unwrap();
                request.push(byte[0]);
            }
            let length = body.len();
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n"
            );
            stream
                .write_all(format!("{head}{body}").as_bytes())
                .unwrap();
            String::from_utf8(request).unwrap()
        };
        answers.into_iter().map(answer).collect()
    });
    (address, thread)
}

/// Two contacts.
const ADIF: &str = "<EOH><CALL:6>TA0ABC<QSO_DATE:8>20261220<TIME_ON:4>1200<BAND:2>2m<MODE:2>FM<EOR>\
    <CALL:6>DL0XYZ<QSO_DATE:8>20261221<TIME_ON:4>1300<BAND:3>20m<MODE:3>SSB<EOR>";

thread_local! {
    static HOME: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    static IPAD: Cell<bool> = const { Cell::new(false) };
}

/// The home folder of the test in this thread. Threads that the app starts share another one.
pub fn home() -> PathBuf {
    let own = HOME.with_borrow(Clone::clone);
    own.unwrap_or_else(|| folder("threads"))
}

pub fn is_ipad() -> bool {
    IPAD.get()
}

fn folder(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("perfect-sdr-test-{}-{name}", std::process::id()))
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Device {
    Computer,
    Ipad,
    IpadUpright,
    Iphone,
    IphoneOnItsSide,
}

impl Device {
    const ALL: [Self; 5] = [
        Self::Computer,
        Self::Ipad,
        Self::IpadUpright,
        Self::Iphone,
        Self::IphoneOnItsSide,
    ];

    fn size(self) -> Size<Pixels> {
        let (width, height) = match self {
            Self::Computer => (1440.0, 900.0),
            Self::Ipad => (1366.0, 1024.0),
            Self::IpadUpright => (1024.0, 1366.0),
            Self::Iphone => (428.0, 926.0),
            Self::IphoneOnItsSide => (926.0, 428.0),
        };
        size(px(width), px(height))
    }
}

/// Puts files into the home folder as if they had just been loaded from the internet.
fn load() {
    let folder = config::folder().unwrap();
    let write = |name: &str, text: &str| {
        let path = folder.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write("orbits/25544.csv", &iss());
    write(
        "orbits/43700.csv",
        "QO-100\n1 43700U 18090A   26357.28890353  .00000160  00000-0  00000+0 0  9999\n\
         2 43700   0.0156 324.9935 0002578 351.2843 265.3598  1.00270353 29573",
    );
    let today = date_at(now());
    let kp = |hour: u32, observed| {
        let time = format!("{today}T{hour:02}:00:00");
        json!({"time_tag": time, "kp": hour as f32 / 4.0, "observed": observed, "noaa_scale": null})
    };
    let kp: Vec<Value> = (0..8)
        .map(|i| kp(i * 3, if i < 4 { "observed" } else { "predicted" }))
        .collect();
    write("propagation/kp.json", &json!(kp).to_string());
    let scale = |scale: &str| json!({"Scale": scale});
    let scales = json!({"0": {"R": scale("1"), "S": scale("0"), "G": scale("2")}});
    write("propagation/scales.json", &scales.to_string());
    let day = today.replace('-', " ");
    write(
        "propagation/sun.txt",
        &format!("{day}   88   36   170   1\n"),
    );
    write(
        "propagation/reports.tsv",
        "14\tKN\tFN\t400\t7800\t41.0\t29.0\t41.0\t-74.0\n\
         14\tJO\tKN\t90\t1900\t51.0\t9.0\t41.0\t29.0\n\
         7\tJN\tKN\t60\t1500\t47.0\t9.0\t41.0\t29.0\n",
    );
    // Stations that are always there, and one that never is.
    let season = perfect_sdr_propagation::schedule::Season::at(now());
    write(
        &format!("propagation/{}", season.file()),
        "6070;0000-2400;;D;Test Radio One;D,E;Eu;r;1;;\n\
         9500;0000-2400;;B;Test Radio Two;P;SAm;;1;;\n\
         9502;0000-2400;irr;D;Test Radio Three;TU;ME;/PHL-t;1;;\n\
         9600;0000-2400;alt;D;Test Radio Four;E;Eu;xx;1;;\n",
    );
    let hour = |i: u64| {
        let time = now() as u64 - i * 3600;
        format!("{time}\t14\tKN\t{}\n", 10 + i)
    };
    write(
        "propagation/history.tsv",
        &(1..24).map(hour).collect::<String>(),
    );
}

/// The orbit of the ISS, as if it had been measured this morning. An old one would lead nowhere some day.
fn iss() -> String {
    let today = (now() / 86_400.0).floor() * 86_400.0;
    let year = date_at(today)[..4].to_string();
    let first = (1..=366)
        .find(|n| date_at(today - *n as f64 * 86_400.0)[..4] != year)
        .unwrap();
    let mut line = format!(
        "1 25544U 98067A   {}{first:03}.25000000  .00004839  00000-0  92815-4 0  999",
        &year[2..]
    );
    let sum: u32 = line
        .chars()
        .map(|c| c.to_digit(10).unwrap_or((c == '-').into()))
        .sum();
    line += &(sum % 10).to_string();
    format!("ISS\n{line}\n2 25544  51.6325  84.3206 0006709 158.3556 201.7718 15.49963127601068")
}

/// Something a screen reader finds.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub role: String,
    /// The name, or the texts in it if they are its name.
    pub name: String,
    pub value: String,
    pub on: Option<bool>,
    pub focused: bool,
    pub id: String,
}

fn collect(nodes: &Value, key: &str, focus: &str, all: &mut Vec<Node>) {
    let node = &nodes[key];
    let text = |key: &str| node["aria"][key].as_str().unwrap_or("").to_string();
    let children = node["children"].as_array().cloned().unwrap_or_default();
    let children = children.iter().filter_map(Value::as_str);
    let mut name = text("label");
    if name.is_empty() {
        let texts = children.clone().map(|c| &nodes[c]["aria"]);
        let texts = texts.filter(|c| c["role"] == "Label");
        let texts: Vec<_> = texts.filter_map(|c| c["value"].as_str()).collect();
        name = texts.join(" ");
    }
    let on = node["aria"]["toggled"].as_str().map(|t| t == "True");
    all.push(Node {
        role: text("role"),
        name,
        value: text("value"),
        on,
        focused: key == focus,
        id: node["element_id"].as_str().unwrap_or("").to_string(),
    });
    for child in children {
        collect(nodes, child, focus, all);
    }
}

/// The keys that open the search.
const SEARCH: &str = match cfg!(target_os = "macos") {
    true => "cmd-k",
    false => "ctrl-k",
};

/// The running app.
pub struct Running {
    station: Entity<Station>,
    cx: VisualTestContext,
    home: PathBuf,
    device: Device,
}

impl Running {
    /// With two radios that make up their signals.
    pub fn start(cx: &mut TestAppContext, device: Device) -> Self {
        static NUMBER: AtomicU32 = AtomicU32::new(0);
        let home = folder(&NUMBER.fetch_add(1, Ordering::Relaxed).to_string());
        let _ = std::fs::remove_dir_all(&home);
        HOME.set(Some(home.clone()));
        load();
        use_no_devices();
        Self::open(cx, device, home)
    }

    /// The very first start, without radios.
    pub fn start_new(cx: &mut TestAppContext, device: Device) -> Self {
        let app = Self::start(cx, device);
        let _ = std::fs::remove_file(config::folder().unwrap().join("desktop.conf"));
        app.start_again(cx)
    }

    /// Closes the app and opens it again with what is on the disk, without the radios for tests.
    pub fn start_again(mut self, cx: &mut TestAppContext) -> Self {
        // The files have to stay.
        let (home, device) = (std::mem::take(&mut self.home), self.device);
        self.cx.update(|window, _| window.remove_window());
        drop(self);
        cx.run_until_parked();
        Self::open_with(cx, device, home, false)
    }

    fn open(cx: &mut TestAppContext, device: Device, home: PathBuf) -> Self {
        Self::open_with(cx, device, home, true)
    }

    fn open_with(cx: &mut TestAppContext, device: Device, home: PathBuf, samples: bool) -> Self {
        HOME.set(Some(home.clone()));
        IPAD.set(device != Device::Computer);
        let window = cx.open_window(device.size(), |window, cx| {
            let start = Start {
                config: config::load(),
                connect: Vec::new(),
                asked: false,
                mute: true,
                samples,
                mcp: None,
            };
            Station::new(start, window, cx)
        });
        let station = window.root(cx).unwrap();
        let cx = VisualTestContext::from_window(window.into(), cx);
        let mut app = Self {
            station,
            cx,
            home,
            device,
        };
        app.wait(0.1);
        app
    }

    /// Has to come before anything is done with an app if there are several in a test.
    fn enter(&self) {
        HOME.set(Some(self.home.clone()));
        IPAD.set(self.device != Device::Computer);
    }

    /// Lets the app go on for this long. It takes less, because the clock is moved.
    pub fn wait(&mut self, seconds: f32) {
        self.enter();
        for _ in 0..(seconds / 0.025).ceil() as u32 {
            self.cx.executor().advance_clock(Duration::from_millis(25));
            self.cx.run_until_parked();
        }
    }

    /// Fills the lists, so that there is more to press.
    pub fn fill(&mut self) {
        self.call("set", json!({"values": {"Grid locator": "KN41"}}));
        // At some hours no satellite comes for a while, and then nobody would look at the list of the passes.
        self.wait(1.5);
        let coming = self.look(|s| {
            s.sky.hurry(now());
            s.passes_shown().len()
        });
        assert_ne!(coming, 0);
        self.call("logbook", json!({"action": "import", "adif": ADIF}));
        let plan = json!({"action": "add", "date": "2090-01-02", "time": "10:00"});
        self.call("schedule", plan);
        let recordings = self.look(|s| s.recordings_folder());
        std::fs::create_dir_all(&recordings).unwrap();
        let sound = mcp::wav(&vec![[0.1, 0.1]; 48_000], 48_000);
        let name = "20261224_040506Z_145800000Hz_NFM.wav";
        std::fs::write(recordings.join(name), sound).unwrap();
    }

    /// Presses the whole window in a grid, and turns the wheel. Whatever that opens is pressed too; `back` leads to the
    /// place that is meant at the start of each row.
    pub fn press(&mut self, step: usize, back: impl Fn(&mut Station)) {
        self.listen();
        let mut unnamed = BTreeSet::new();
        let size = self.device.size();
        let (width, height) = (f32::from(size.width), f32::from(size.height));
        for y in (5..height as usize).step_by(step) {
            unnamed.extend(self.unnamed());
            self.look(&back);
            self.wait(0.05);
            unnamed.extend(self.unnamed());
            for x in (5..width as usize).step_by(step) {
                let place = point(px(x as f32), px(y as f32));
                self.cx.simulate_click(place, Modifiers::default());
            }
            let wheel = json!({"action": "scroll", "x": width / 3.0, "y": y, "steps": -2});
            self.call("input", wheel);
            let right = json!({"action": "right_click", "x": width / 2.0, "y": y});
            self.call("input", right);
        }
        // Buttons with only a picture need `named`, see reader.rs.
        assert!(unnamed.is_empty(), "{:?}: {unnamed:#?}", self.device);
    }

    /// Starts a screen reader.
    pub fn listen(&mut self) {
        self.cx.simulate_accessibility_activation();
        self.wait(0.05);
    }

    /// Everything a screen reader finds in the window.
    pub fn heard(&mut self) -> Vec<Node> {
        let tree = self.cx.update(|window, _| window.debug_a11y_tree_json());
        let tree: Value = serde_json::from_str(&tree.expect("listen comes first")).unwrap();
        let nodes = &tree["nodes"];
        let focus = [&tree["active_descendant_focus"], &tree["gpui_focus"]];
        let focus = focus.into_iter().find_map(Value::as_str).unwrap_or("");
        let mut all = Vec::new();
        collect(nodes, tree["root"].as_str().unwrap(), focus, &mut all);
        all
    }

    /// What a screen reader could only call a button.
    fn unnamed(&mut self) -> Vec<String> {
        let place = self.look(|s| format!("{:?} {:?} {:?}", s.screen, s.page, s.dialog.is_some()));
        let nodes = self.heard();
        let nodes = nodes
            .iter()
            .filter(|n| n.name.is_empty() && !["Label", "Window"].contains(&n.role.as_str()));
        nodes
            .map(|n| format!("{} {} on {place}", n.role, n.id))
            .collect()
    }

    pub fn look<T>(&mut self, look: impl FnOnce(&mut Station) -> T) -> T {
        self.station.update(&mut self.cx, |s, _| look(s))
    }

    /// Runs a tool like the MCP server does.
    fn run(&mut self, tool: &str, arguments: Value) -> Result<Outcome, String> {
        self.enter();
        let station = self.station.downgrade();
        let arguments = arguments.as_object().expect("arguments are an object");
        self.cx
            .update(|window, cx| commands::run(&station, tool, arguments, window, cx))
    }

    fn try_call(&mut self, tool: &str, arguments: Value) -> Result<Value, String> {
        let result = match self.run(tool, arguments)? {
            Outcome::Done(value) | Outcome::Image(_, value) => value,
            _ => Value::Null,
        };
        self.wait(0.05);
        Ok(result)
    }

    #[track_caller]
    fn call(&mut self, tool: &str, arguments: Value) -> Value {
        let text = arguments.to_string();
        self.try_call(tool, arguments)
            .unwrap_or_else(|e| panic!("{tool} {text}: {e}"))
    }

    /// Waits for something that threads of the app do, and returns the state then.
    #[track_caller]
    fn until(&mut self, what: &str, done: impl Fn(&Value) -> bool) -> Value {
        let limit = Instant::now() + Duration::from_secs(240);
        loop {
            std::thread::sleep(Duration::from_millis(25));
            self.wait(0.1);
            let state = self.state();
            if done(&state) {
                return state;
            }
            assert!(Instant::now() < limit, "{what}: {state:#}");
        }
    }

    fn state(&mut self) -> Value {
        self.call("state", json!({"all": true}))
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.home);
    }
}
