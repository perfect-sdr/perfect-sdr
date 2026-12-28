// SPDX-License-Identifier: MPL-2.0

//! Loads what is known about shortwave conditions and keeps it for the time without internet.
//!
//! Sun and magnetic field come from NOAA's Space Weather Prediction Center (public domain). Who heard whom comes from
//! <https://wspr.live>, which is free for projects that are free themselves. Both are asked rarely and for no more than
//! is shown. The questions are the same for everybody, so they do not tell where the user is.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::UNIX_EPOCH;

use perfect_sdr_propagation::reports::{self, History, Reports};
use perfect_sdr_propagation::{cycle, flares, grid, space};

use crate::{config, orbit_data};

const NOAA: &str = "https://services.swpc.noaa.gov";
const WSPR: &str = "https://db1.wspr.live";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum File {
    Kp,
    Scales,
    Sun,
    Reports,
    History,
    /// A and Kp of 30 days.
    Days,
    /// Sunspots since 1749, and those to come.
    Cycle,
    Expected,
    /// X-rays of three days, and of the last hours.
    Xrays,
    XraysNow,
    Flare,
    Wind,
    WindField,
    Aurora,
    Absorption,
}

impl File {
    pub const ALL: [File; 15] = [
        File::Kp,
        File::Scales,
        File::Sun,
        File::Reports,
        File::History,
        File::Days,
        File::Cycle,
        File::Expected,
        File::Xrays,
        File::XraysNow,
        File::Flare,
        File::Wind,
        File::WindField,
        File::Aurora,
        File::Absorption,
    ];
    /// Of these, the numbers of now, a few KB together.
    pub const NOW: [File; 4] = [File::Kp, File::Scales, File::Sun, File::Days];
    /// What the state of the bands needs too.
    pub const BANDS: [File; 6] = [
        File::Kp,
        File::Scales,
        File::Sun,
        File::Days,
        File::Reports,
        File::History,
    ];

    fn name(self) -> &'static str {
        match self {
            File::Kp => "kp.json",
            File::Scales => "scales.json",
            File::Sun => "sun.txt",
            File::Reports => "reports.tsv",
            File::History => "history.tsv",
            File::Days => "days.txt",
            File::Cycle => "cycle.json",
            File::Expected => "expected.json",
            File::Xrays => "xrays.json",
            File::XraysNow => "xrays-now.json",
            File::Flare => "flare.json",
            File::Wind => "wind.json",
            File::WindField => "wind-field.json",
            File::Aurora => "aurora.json",
            File::Absorption => "absorption.txt",
        }
    }

    /// Age in seconds at which it is worth loading again.
    pub fn lasts(self) -> f64 {
        match self {
            // A radio blackout begins within minutes. This is less than 1 KB.
            File::Scales => 600.0,
            File::Kp | File::Reports => 1800.0,
            File::Sun | File::Xrays => 6.0 * 3600.0,
            File::History | File::Days => 3.0 * 3600.0,
            // Once a month there is something new.
            File::Cycle | File::Expected => 3.0 * 86_400.0,
            File::XraysNow | File::Flare | File::Wind | File::WindField => 300.0,
            // Almost a megabyte.
            File::Aurora => 1800.0,
            File::Absorption => 900.0,
        }
    }

    fn address(self, noaa: &str, wspr: &str) -> String {
        let path = match self {
            File::Reports => return format!("{wspr}/?query={}", escape(&reports::question())),
            File::History => {
                return format!("{wspr}/?query={}", escape(&reports::history_question()));
            }
            File::Kp => "products/noaa-planetary-k-index-forecast.json",
            File::Scales => "products/noaa-scales.json",
            File::Sun => "text/daily-solar-indices.txt",
            File::Days => "text/daily-geomagnetic-indices.txt",
            File::Cycle => "json/solar-cycle/observed-solar-cycle-indices.json",
            File::Expected => "json/solar-cycle/predicted-solar-cycle.json",
            File::Xrays => "json/goes/primary/xrays-3-day.json",
            File::XraysNow => "json/goes/primary/xrays-6-hour.json",
            File::Flare => "json/goes/primary/xray-flares-latest.json",
            File::Wind => "products/summary/solar-wind-speed.json",
            File::WindField => "products/summary/solar-wind-mag-field.json",
            File::Aurora => "json/ovation_aurora_latest.json",
            File::Absorption => "text/drap_global_frequencies.txt",
        };
        format!("{noaa}/{path}")
    }

    /// Whether this is what was asked for, and not a page that says sorry.
    fn makes_sense(self, text: &str) -> bool {
        match self {
            File::Kp => !space::read_kp(text).is_empty(),
            File::Scales => space::read_scales(text).is_some(),
            File::Sun => !space::read_sun(text).is_empty(),
            File::Reports => !Reports::read(text).is_empty(),
            File::History => !History::read(text).is_empty(),
            File::Days => !space::read_field(text).is_empty(),
            File::Cycle => !cycle::read_observed(text).is_empty(),
            File::Expected => !cycle::read_expected(text).is_empty(),
            File::Xrays | File::XraysNow => !flares::read(text).is_empty(),
            File::Flare => flares::read_flare(text).is_some(),
            File::Wind => space::read_wind(text, "").speed.is_some(),
            File::WindField => space::read_wind("", text).strength.is_some(),
            File::Aurora => grid::read_aurora(text).is_some(),
            File::Absorption => grid::read_absorption(text).is_some(),
        }
    }
}

/// A text as part of an address.
fn escape(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                char::from(b).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn folder() -> Option<PathBuf> {
    Some(config::folder()?.join("propagation"))
}

/// What was loaded last, and when that was in seconds since 1970.
pub fn kept(file: File) -> Option<(String, f64)> {
    read(&folder()?, file)
}

fn read(folder: &Path, file: File) -> Option<(String, f64)> {
    let path = folder.join(file.name());
    let text = std::fs::read_to_string(&path).ok()?;
    let changed = path.metadata().ok()?.modified().ok()?;
    Some((text, changed.duration_since(UNIX_EPOCH).ok()?.as_secs_f64()))
}

/// Files being loaded in a thread of their own.
pub struct Download(Receiver<Result<(), String>>);

impl Download {
    pub fn start(files: Vec<File>) -> Self {
        let (sender, result) = channel();
        std::thread::spawn(move || {
            let done = folder()
                .ok_or_else(|| "there is no home folder".to_string())
                .and_then(|folder| load(NOAA, WSPR, &folder, &files));
            // Nobody waits for it any more if the app was closed.
            let _ = sender.send(done);
        });
        Self(result)
    }

    /// The result, once.
    pub fn finished(&self) -> Option<Result<(), String>> {
        match self.0.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("the download broke off".into())),
        }
    }
}

/// Loads one file after the other. If one of the two sources fails, it is left alone and the other still asked. A single
/// file that is gone or was changed does not count as that.
fn load(noaa: &str, wspr: &str, folder: &Path, files: &[File]) -> Result<(), String> {
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let agent = orbit_data::agent();
    let mut problems: Vec<String> = Vec::new();
    let mut broken = [false; 2];
    for file in files {
        let from_wspr = matches!(file, File::Reports | File::History);
        if broken[usize::from(from_wspr)] {
            continue;
        }
        let answer = agent
            .get(file.address(noaa, wspr))
            .call()
            .and_then(|mut answer| answer.body_mut().read_to_string());
        let result = match answer {
            Ok(text) if file.makes_sense(&text) => orbit_data::keep(folder, file.name(), &text),
            Ok(text) => {
                broken[usize::from(from_wspr)] = text.trim_start().starts_with('<');
                Err("the answer makes no sense".into())
            }
            Err(e) => {
                broken[usize::from(from_wspr)] = !matches!(e, ureq::Error::StatusCode(404));
                Err(e.to_string())
            }
        };
        if let Err(e) = result {
            let source = if from_wspr { "wspr.live" } else { "NOAA" };
            problems.push(format!("{source}: {e}"));
        }
    }
    if problems.is_empty() {
        return Ok(());
    }
    Err(problems.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// Gives these answers, one per connection, and returns what was asked for.
    fn server(
        answers: Vec<(&'static str, &'static str)>,
    ) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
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
                let request = String::from_utf8(request).unwrap();
                request.lines().next().unwrap().to_string()
            };
            answers.into_iter().map(answer).collect()
        });
        (address, thread)
    }

    #[test]
    fn keeps_what_makes_sense_and_leaves_a_broken_source_alone() {
        let folder =
            std::env::temp_dir().join(format!("perfect-sdr-propagation-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let (noaa, noaa_asked) = server(vec![("200 OK", "<html>Down for maintenance</html>")]);
        let (wspr, wspr_asked) = server(vec![
            ("200 OK", "14\tJO\tFN\t40\t6600\t51.0\t9.0\t41.0\t-74.0\n"),
            ("500 Internal Server Error", ""),
        ]);
        let error = load(&noaa, &wspr, &folder, &File::ALL).unwrap_err();
        assert!(
            error.contains("NOAA: the answer makes no sense") && error.contains("wspr.live: "),
            "{error}"
        );
        // The other two files of NOAA were not asked for.
        let asked = noaa_asked.join().unwrap();
        assert_eq!(
            asked,
            ["GET /products/noaa-planetary-k-index-forecast.json HTTP/1.1"]
        );
        let asked = wspr_asked.join().unwrap();
        assert!(asked[0].starts_with("GET /?query=SELECT%20band%2C%20substring%28tx_loc"));
        assert!(read(&folder, File::Reports).is_some());
        assert!(read(&folder, File::Kp).is_none() && read(&folder, File::History).is_none());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn asks_for_the_sun_and_keeps_only_what_can_be_read() {
        let folder = std::env::temp_dir().join(format!("perfect-sdr-sun-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let (noaa, asked) = server(vec![
            (
                "200 OK",
                r#"[{"time-tag": "2026-11", "ssn": 67.0, "smoothed_ssn": -1.0}]"#,
            ),
            (
                "200 OK",
                r#"[{"time_tag": "2026-12-24T00:01:00Z", "flux": 5.9e-07, "energy": "0.1-0.8nm"}]"#,
            ),
            (
                "200 OK",
                r#"[{"proton_speed": 406, "time_tag": "2026-12-27T18:28:00Z"}]"#,
            ),
            (
                "200 OK",
                r#"{"Forecast Time": "2026-12-24T01:00:00Z", "coordinates": []}"#,
            ),
            ("404 Not Found", ""),
        ]);
        let files = [
            File::Cycle,
            File::XraysNow,
            File::Wind,
            File::Aurora,
            File::Absorption,
        ];
        let error = load(&noaa, "", &folder, &files).unwrap_err();
        assert!(
            error.starts_with("NOAA: the answer makes no sense, NOAA: ") && error.contains("404"),
            "{error}"
        );
        assert_eq!(asked.join().unwrap().len(), 5);
        for (file, kept) in files.into_iter().zip([true, true, true, false, false]) {
            assert_eq!(read(&folder, file).is_some(), kept, "{file:?}");
        }
        std::fs::remove_dir_all(&folder).unwrap();
        // Two files under one name would replace each other.
        let mut names = File::ALL.map(File::name).to_vec();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), File::ALL.len());
    }
}
