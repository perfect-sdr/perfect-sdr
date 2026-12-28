// SPDX-License-Identifier: MPL-2.0

//! The station records by itself, and an app asks it for plans and files.

#[path = "../../../crates/engine/tests/spy/mod.rs"]
mod spy;

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use perfect_sdr_engine::{Access, Engine, Mode, Settings};
use perfect_sdr_remote::{About, Office, Plan, PlanChannel, Repeat, When};
use perfect_sdr_station::Station;
use perfect_sdr_station::config::Config;
use serde_json::{Value, json};

const WHISTLE: f64 = 145.5e6;
const PASSWORD: &str = "abcd-efgh-ijkm";

struct Shack {
    _station: Station,
    address: String,
    folder: PathBuf,
    config: Config,
}

impl Drop for Shack {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn shack(name: &str) -> Shack {
    let server = spy::Server {
        station: WHISTLE,
        rate: 2_400_000,
        range: (24_000_000, 1_800_000_000),
        fixed: None,
    };
    let folder = std::env::temp_dir().join(format!("psdr-clerk-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let config = Config {
        password: PASSWORD.into(),
        listen: Ipv4Addr::LOCALHOST.into(),
        port: 0,
        findable: false,
        radios: vec![server.start().0],
        recordings: Some(folder.join("sound")),
        plans: Some(folder.join("plans.json")),
        public: None,
        ..Default::default()
    };
    let station = Station::start(&config).unwrap();
    Shack {
        address: format!("station://{}", station.address()),
        _station: station,
        folder,
        config,
    }
}

fn office(address: &str) -> Office {
    office_of(address, PASSWORD)
}

fn office_of(address: &str, password: &str) -> Office {
    let about = About {
        name: "Test".into(),
        ..Default::default()
    };
    Office::open(address, password, about, None).unwrap()
}

fn plan(name: &str, frequencies: &[f64], when: When) -> Plan {
    let channel = |frequency: &f64| PlanChannel {
        frequency: *frequency,
        mode: Mode::Nfm,
        squelch_db: None,
    };
    Plan {
        id: 0,
        name: name.into(),
        radio: String::new(),
        channels: frequencies.iter().map(channel).collect(),
        only_signals: false,
        sound: true,
        raw: false,
        when,
        over: 0.0,
    }
}

fn at_once() -> When {
    When::Now {
        since: 0.0,
        minutes: 0,
    }
}

fn now() -> f64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.unwrap().as_secs_f64()
}

fn until(office: &mut Office, what: &str, done: impl Fn(&Value) -> bool) -> Value {
    let start = Instant::now();
    loop {
        let told = office.ask("overview", Value::Null).unwrap();
        if done(&told) {
            return told;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "{what}: {told}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn files(office: &mut Office) -> Vec<Value> {
    let told = office.ask("files", json!({})).unwrap();
    told["files"].as_array().unwrap().clone()
}

/// Seconds of a FLAC file, and whether it has more than silence.
fn seconds(path: &std::path::Path) -> f64 {
    let bytes = std::fs::read(path).unwrap();
    assert_eq!(&bytes[..4], b"fLaC");
    // The number of samples stands in the last 36 bits of these eight.
    let numbers = u64::from_be_bytes(bytes[18..26].try_into().unwrap());
    (numbers & ((1 << 36) - 1)) as f64 / 48_000.0
}

#[test]
fn records_without_anybody_and_gives_the_files() {
    let shack = shack("alone");
    let mut office = office(&shack.address);
    let both = plan("Two", &[WHISTLE, WHISTLE - 100e3], at_once());
    let id = office.ask("add", both.json()).unwrap()["id"].clone();
    until(&mut office, "both files", |told| {
        let growing = told["plans"][0]["running"]["growing"].as_array();
        growing.is_some_and(|g| g.len() == 2)
    });
    assert!(files(&mut office).iter().all(|f| f["grows"] == true));
    let name = files(&mut office)[0]["name"].clone();
    let refused = office.ask("delete", json!({"names": [name]}));
    assert!(refused.unwrap_err().contains("recorded now"));
    std::thread::sleep(Duration::from_millis(1500));
    office.ask("stop", json!({"id": id})).unwrap();
    let told = until(&mut office, "the end", |told| {
        told["plans"].as_array().unwrap().is_empty()
    });
    assert_eq!(told["history"][0]["name"], "Two", "{told}");
    assert_eq!(told["history"][0]["problem"], Value::Null, "{told}");

    let all = files(&mut office);
    assert_eq!(all.len(), 2, "{all:?}");
    // The last sound is written a moment later.
    let start = Instant::now();
    while files(&mut office).iter().any(|f| f["grows"] == true) {
        assert!(start.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(50));
    }
    let name = all[0]["name"].as_str().unwrap();
    assert!(
        name.ends_with("Two.flac") && name.contains("Hz_NFM"),
        "{name}"
    );

    // A part from before is completed and not fetched again.
    let whole = std::fs::read(shack.folder.join("sound").join(name)).unwrap();
    let to = shack.folder.join("here").join("copy.flac");
    std::fs::create_dir_all(to.parent().unwrap()).unwrap();
    std::fs::write(to.with_file_name("copy.flac.part"), &whole[..1000]).unwrap();
    let mut first = None;
    let mut told = |there, _| {
        first.get_or_insert(there);
        true
    };
    office.fetch(name, &to, &mut told).unwrap();
    assert_eq!(first, Some(1000));
    assert_eq!(std::fs::read(&to).unwrap(), whole);
    let length = seconds(&to);
    assert!((1.0..12.0).contains(&length), "{length}");

    // Nothing else of the computer can be reached.
    for other in ["../plans.json", "/etc/hosts", "", "."] {
        let refused = office.ask("file", json!({"name": other}));
        assert!(refused.is_err(), "{other}");
        assert!(office.ask("delete", json!({"names": [other]})).is_err());
    }
    let refused = office.ask("settings", json!({"folder": "/etc"}));
    assert!(refused.unwrap_err().contains("not plugged in"));
    office.ask("delete", json!({"names": [name]})).unwrap();
    assert_eq!(files(&mut office).len(), 1);
}

#[test]
fn a_recording_goes_before_moving_the_band() {
    let shack = shack("band");
    let (engine, _audio) = Engine::start(Settings::default());
    engine.set_access(Access {
        password: PASSWORD.into(),
        name: "Listener".into(),
        ..Default::default()
    });
    engine.set_mode(Mode::Nfm);
    engine.set_frequency(435e6);
    engine.connect(&shack.address);
    let wait = |what: &str, done: &dyn Fn(&perfect_sdr_engine::Status) -> bool| {
        let start = Instant::now();
        while !done(&engine.status()) {
            let status = engine.status();
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "{what}: {status:?}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    let fixed = |s: &perfect_sdr_engine::Status| s.station.clone()?.share?.fixed;
    wait("the first band", &|s| {
        s.receiver.is_some() && s.settings.center > 430e6
    });
    let mut office = office(&shack.address);
    let id = office
        .ask("add", plan("Net", &[WHISTLE], at_once()).json())
        .unwrap()["id"]
        .clone();
    wait("the band of the recording", &|s| {
        fixed(s) == Some("Net".into()) && s.settings.center < 150e6
    });
    // Outside is refused although this device moves the band, inside is free.
    engine.set_frequency(436e6);
    wait("the refusal", &|s| {
        s.station
            .as_ref()
            .and_then(|s| s.share.as_ref())
            .is_some_and(|s| s.refused > 0)
    });
    engine.set_frequency(WHISTLE);
    wait("the whistle", &|s| {
        s.settings.frequency == WHISTLE && s.level_db > -40.0
    });
    office.ask("stop", json!({"id": id})).unwrap();
    wait("the end", &|s| fixed(s).is_none());
    engine.set_frequency(435e6);
    wait("the own band", &|s| s.settings.center > 430e6);
}

#[test]
fn plans_survive_a_restart_and_conflicts_are_told() {
    let mut shack = shack("restart");
    let mut first = office(&shack.address);
    let daily = |name: &str, frequency: f64, start: f64| {
        let when = When::At {
            start,
            minutes: 60,
            repeat: Repeat::Daily,
        };
        plan(name, &[frequency], when).json()
    };
    let far = now() + 7200.0;
    let told = first.ask("add", daily("A", WHISTLE, far)).unwrap();
    assert_eq!(told["conflicts"], json!([]));
    let told = first
        .ask("add", daily("B", 435e6, far + 86_400.0 + 1800.0))
        .unwrap();
    assert_eq!(told["conflicts"], json!(["A"]));
    let told = first.ask("add", daily("C", 1296e6, far + 4800.0)).unwrap();
    assert_eq!(told["conflicts"], json!(["B"]), "A is over by then, B not");
    let wide = plan("D", &[WHISTLE, 435e6], at_once()).json();
    assert!(
        first
            .ask("add", wide)
            .unwrap_err()
            .contains("too far apart")
    );
    let past = When::At {
        start: now() - 7200.0,
        minutes: 60,
        repeat: Repeat::Once,
    };
    let past = plan("E", &[WHISTLE], past).json();
    assert!(first.ask("add", past).unwrap_err().contains("over"));

    // One that runs goes on after the restart, in another file.
    let running = first.ask("add", daily("F", WHISTLE, now() - 60.0)).unwrap()["id"].clone();
    let grows = |told: &Value| {
        let mut plans = told["plans"].as_array().unwrap().iter();
        let it = plans.find(|p| p["id"] == running).unwrap();
        it["running"]["growing"]
            .as_array()
            .is_some_and(|g| !g.is_empty())
    };
    until(&mut first, "the file", grows);
    drop(first);
    let config = shack.config.clone();
    let radio = shack._station.radios();
    assert_eq!(radio.len(), 1);
    // The old one has to be gone first, because both write the same plans.
    let port_free = Config {
        port: 0,
        ..config.clone()
    };
    let old = std::mem::replace(
        &mut shack._station,
        Station::start(&Config {
            plans: None,
            public: None,
            radios: vec!["127.0.0.1:1".into()],
            ..port_free.clone()
        })
        .unwrap(),
    );
    drop(old);
    let again = Station::start(&port_free).unwrap();
    let mut second = office(&format!("station://{}", again.address()));
    let told = until(&mut second, "the file after the restart", grows);
    assert_eq!(told["plans"].as_array().unwrap().len(), 4);
    assert_eq!(files(&mut second).len(), 2);
}

#[test]
fn space_is_looked_after() {
    let shack = shack("space");
    let sound = shack.folder.join("sound");
    std::fs::create_dir_all(&sound).unwrap();
    for (i, name) in ["old.flac", "marked.flac", "new.flac", "notes.txt"]
        .iter()
        .enumerate()
    {
        let file = std::fs::File::create(sound.join(name)).unwrap();
        file.set_len(1 << 20).unwrap();
        let time = SystemTime::now() - Duration::from_secs(1000 - 100 * i as u64);
        file.set_modified(time).unwrap();
    }
    let mut office = office(&shack.address);
    office
        .ask("mark", json!({"names": ["marked.flac"]}))
        .unwrap();
    office.ask("settings", json!({"limit": 5 << 19})).unwrap();
    let told = until(&mut office, "full", |t| t["full"].is_string());
    assert!(told["full"].as_str().unwrap().contains("limit"));
    office
        .ask("add", plan("G", &[WHISTLE], at_once()).json())
        .unwrap();
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(
        files(&mut office).len(),
        3,
        "nothing is recorded, nothing is deleted"
    );
    office
        .ask("settings", json!({"delete_oldest": true}))
        .unwrap();
    until(&mut office, "space", |t| {
        t["full"].is_null() && t["plans"][0]["running"].is_object()
    });
    let names: Vec<String> = (files(&mut office).iter())
        .map(|f| f["name"].as_str().unwrap().into())
        .collect();
    assert!(!names.contains(&"old.flac".to_string()), "{names:?}");
    assert!(names.contains(&"marked.flac".to_string()));
    assert!(names.contains(&"new.flac".to_string()));
    assert!(sound.join("notes.txt").exists());
}

/// Elements of an orbit like that of the ISS, made for this moment.
fn elements(now: f64) -> String {
    let days = (now / 86_400.0).floor();
    // The date from the days, see http://howardhinnant.github.io/date_algorithms.html.
    let z = days as i64 + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (day, month) = (
        doy - (153 * mp + 2) / 5 + 1,
        if mp < 10 { mp + 3 } else { mp - 9 },
    );
    let year = yoe + era * 400 + i64::from(month <= 2);
    let seconds = now - days * 86_400.0;
    let (hour, rest) = ((seconds / 3600.0) as u32, seconds % 3600.0);
    let epoch = format!(
        "{year:04}-{month:02}-{day:02}T{hour:02}:{:02}:{:09.6}",
        (rest / 60.0) as u32,
        rest % 60.0
    );
    format!(
        "OBJECT_NAME,OBJECT_ID,EPOCH,MEAN_MOTION,ECCENTRICITY,INCLINATION,RA_OF_ASC_NODE,ARG_OF_PERICENTER,\
         MEAN_ANOMALY,EPHEMERIS_TYPE,CLASSIFICATION_TYPE,NORAD_CAT_ID,ELEMENT_SET_NO,REV_AT_EPOCH,BSTAR,\
         MEAN_MOTION_DOT,MEAN_MOTION_DDOT\r\nMADE UP,1998-067A,{epoch},15.49963127,.0006709,51.6325,84.3206,158.3556,\
         201.7718,0,U,99001,999,60106,.92815E-4,.4839E-4,0\r\n"
    )
}

#[test]
fn records_when_a_satellite_passes() {
    let shack = shack("passes");
    let mut office = office(&shack.address);
    let text = elements(now());
    let orbit = perfect_sdr_orbit::Orbit::from_csv(&text).remove(0);
    // It is right above this place now.
    let below = orbit.at(now()).unwrap();
    let passes = |place, lowest| When::Passes {
        satellite: 99_001,
        place,
        lowest,
        coming: Vec::new(),
    };
    let here = passes([below.latitude, below.longitude, 0.0], 30.0);
    let mut with = plan("Made up", &[WHISTLE], here).json();
    with["orbit"] = json!(text);
    let added = office.ask("add", with).unwrap();
    let told = until(&mut office, "the pass is not recorded", |t| {
        t["plans"][0]["running"]["growing"][0].is_string()
    });
    let name = told["plans"][0]["running"]["growing"][0].as_str().unwrap();
    assert!(
        name.contains("145500000Hz") && name.contains("Made up"),
        "{name}"
    );
    let coming = told["plans"][0]["when"]["coming"].as_array().unwrap();
    assert!(coming.len() > 1, "{told}");
    // Stopped, it waits for the next one.
    office.ask("stop", json!({"id": added["id"]})).unwrap();
    let told = until(&mut office, "it goes on", |t| {
        t["plans"][0]["running"].is_null()
    });
    assert!(told["plans"][0]["next"].as_f64().unwrap() > now());

    // The other side of the earth waits too, also after a restart.
    let there = passes(
        [
            -below.latitude,
            below.longitude - 180.0 * below.longitude.signum(),
            0.0,
        ],
        0.0,
    );
    office
        .ask("add", plan("Far", &[WHISTLE], there).json())
        .unwrap();
    let told = office.ask("overview", Value::Null).unwrap();
    assert!(told["plans"][1]["next"].as_f64().unwrap() > now());
    assert!(told["plans"][1]["problem"].is_null());
    drop(office);
    let kept = std::fs::read_to_string(shack.config.plans.as_ref().unwrap()).unwrap();
    assert!(kept.contains("passes") && kept.contains("99001"));
}

#[test]
fn others_come_in_with_less_rights() {
    let mut shack = shack("others");
    let mut owner = office(&shack.address);
    owner
        .ask("welcome", json!({"text": " Turn the antenna back "}))
        .unwrap();
    let listens = json!({"tunes": false, "records": false, "transmits": false});
    let new = json!({"name": "Anna", "rights": listens});
    let code = owner.ask("add_user", new.clone()).unwrap()["code"].clone();
    let code = code.as_str().unwrap().to_string();
    assert!(owner.ask("add_user", new).is_err());

    // She hears the radio, and is told what she reads and may do.
    let (engine, _sound) = Engine::start(Settings::default());
    engine.set_access(Access {
        password: code.clone(),
        name: "Phone".into(),
        ..Default::default()
    });
    engine.connect(&shack.address);
    let wait = |what: &str, done: &dyn Fn(&perfect_sdr_engine::Status) -> bool| {
        let start = Instant::now();
        while !done(&engine.status()) {
            assert!(start.elapsed() < Duration::from_secs(20), "{what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    wait("a station", &|s| {
        s.station.as_ref().is_some_and(|s| {
            s.user == "Anna" && s.welcome == "Turn the antenna back" && !s.rights.tunes
        })
    });
    let holds = |s: &perfect_sdr_engine::Status| {
        let share = s.station.as_ref().and_then(|s| s.share.as_ref());
        share.map(|s| s.holds)
    };
    wait("her place", &|s| holds(s) == Some(false));
    engine.take_band();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(holds(&engine.status()), Some(false));

    // Recordings and everything of the owner are closed to her.
    let mut hers = office_of(&shack.address, &code);
    for what in [
        "overview", "files", "read", "restart", "add_user", "settings",
    ] {
        assert!(hers.ask(what, json!({"name": "Eve"})).is_err(), "{what}");
    }
    let more = json!({"tunes": true, "records": true, "transmits": false});
    owner
        .ask("change_user", json!({"name": "Anna", "rights": more}))
        .unwrap();
    let seen = hers.ask("overview", Value::Null).unwrap();
    assert!(seen["plans"].is_array() && seen["station"].is_null());
    assert!(hers.ask("restart", Value::Null).is_err());
    wait("the band", &|s| holds(s) == Some(true));

    // The owner sees everything, and ends it.
    let seen = owner.ask("overview", Value::Null).unwrap();
    assert_eq!(seen["station"]["users"][0]["code"], json!(code));
    assert!(owner.ask("restart", Value::Null).is_err());
    owner.ask("remove_user", json!({"name": "Anna"})).unwrap();
    wait("the end", &|s| {
        format!("{:?}", s.connection).contains("access")
    });
    assert!(hers.ask("overview", Value::Null).is_err());

    // Where somebody starts it again, the owner can ask for that from the app.
    shack.config.restarts = true;
    let again = Station::start(&shack.config).unwrap();
    let mut owner = office(&format!("station://{}", again.address()));
    assert!(!again.wants_restart());
    owner.ask("restart", Value::Null).unwrap();
    assert!(again.wants_restart());
}

#[test]
fn the_owner_changes_the_settings_from_the_app() {
    let folder = std::env::temp_dir().join(format!("psdr-setup-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let file = folder.join("station.toml");
    let mut config = Config {
        listen: Ipv4Addr::LOCALHOST.into(),
        port: 0,
        findable: false,
        restarts: true,
        ..Config::load(&file).unwrap()
    };
    // Nothing that is plugged into the computer of the test.
    config.radios = vec!["127.0.0.1:9".into()];
    let station = Station::start(&config).unwrap();
    let address = format!("station://{}", station.address());
    let mut office = office_of(&address, &config.password);
    let told = office.ask("overview", Value::Null).unwrap();
    assert_eq!(
        told["station"]["setup"]["radios"],
        json!(["127.0.0.1:9"]),
        "{told}"
    );
    assert_eq!(told["power_is_weak"], false);

    let wrong = json!({"radios": ["no address"]});
    assert!(office.ask("setup", wrong).is_err());
    assert!(!station.wants_restart());
    let with = json!({"name": "Hill", "radios": ["127.0.0.1:9", "all"]});
    office.ask("setup", with).unwrap();
    assert!(station.wants_restart());
    let new = Config::load(&file).unwrap();
    assert_eq!(new.name, "Hill");
    assert_eq!(new.radios, ["127.0.0.1:9", "all"]);
    assert_eq!(new.password, config.password);
    drop(station);
    std::fs::remove_dir_all(&folder).unwrap();
}
