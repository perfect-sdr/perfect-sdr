// SPDX-License-Identifier: MPL-2.0

//! Newer versions of the station, when the owner asks for them in the app.
//!
//! GitHub is only asked while the owner looks. The program from an archive replaces itself. One from a .deb belongs to the
//! system, so the station only leaves a note, and a service of the administrator that `--install` has set up does the rest: it takes nothing
//! but the newest version of the project, see `crates/release`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use perfect_sdr_release::{Installed, RELEASES, Signers, install, is_newer, latest};
use serde_json::{Value, json};
use ureq::Agent;

use crate::{VERSION, lock};

/// Beside the plans. While it is there, the administrator's service has something to do.
pub const NOTE: &str = "station-update";
/// Where that service says how it went. Only the administrator can write there.
const OUTCOME: &str = "/run/perfect-sdr-update.txt";
const AGAIN: Duration = Duration::from_secs(6 * 3600);
/// The service gives up earlier than this.
const LONGEST: Duration = Duration::from_secs(40 * 60);

/// The file of this program. Asked once, because an update changes what the system says about it.
pub fn program() -> &'static Path {
    static PLACE: OnceLock<PathBuf> = OnceLock::new();
    PLACE.get_or_init(|| std::env::current_exe().unwrap_or_default())
}

fn agent() -> Agent {
    perfect_sdr_orbit_data::agent(VERSION, ureq::Proxy::try_from_env())
}

/// Cargo puts what it builds into a folder of this name.
fn is_own_build(program: &Path) -> bool {
    program.components().any(|c| c.as_os_str() == "target")
}

/// What has to be replaced, or why the owner has to do that by hand.
fn locate(program: &Path, own_build: bool, has_service: bool) -> Result<Installed, &'static str> {
    if own_build {
        return Err("The station was built from the source code. Build it again to update it");
    }
    // Windows keeps its packages in one folder, which only the system may change.
    if cfg!(windows)
        && program
            .components()
            .any(|c| c.as_os_str().eq_ignore_ascii_case("WindowsApps"))
    {
        return Err(
            "The station came from the Microsoft Store, which also brings its new versions",
        );
    }
    if program.starts_with("/usr") && !program.starts_with("/usr/local") {
        return match has_service {
            true => Ok(Installed::Package(program.into())),
            false => Err("Load the new package at the station and install it there"),
        };
    }
    match program.is_absolute() {
        true => Ok(Installed::Program(program.into())),
        false => Err("The station does not know where it is installed"),
    }
}

#[derive(Default)]
struct State {
    looked: Option<Instant>,
    looks: bool,
    newer: Option<String>,
    problem: Option<String>,
    /// Since when a new version is being installed.
    installs: Option<(Instant, SystemTime)>,
    arrived: Arc<AtomicU64>,
}

pub struct Updates {
    /// `None` if nobody would start the station again.
    what: Option<Result<Installed, &'static str>>,
    note: Option<PathBuf>,
    state: Mutex<State>,
}

impl Updates {
    pub fn new(beside: Option<&Path>, restarts: bool) -> Self {
        let has_service = Path::new(crate::install::UPDATER).exists();
        Self {
            what: restarts.then(|| locate(program(), is_own_build(program()), has_service)),
            note: beside.map(|p| p.with_file_name(NOTE)),
            state: Mutex::default(),
        }
    }

    /// Asks GitHub, at most now and then unless the owner wants it now.
    pub fn look(self: &Arc<Self>, now: bool) {
        let Some(Ok(what)) = &self.what else { return };
        let mut state = lock(&self.state);
        let is_new = !now && state.looked.is_some_and(|l| l.elapsed() < AGAIN);
        if state.looks || state.installs.is_some() || is_new {
            return;
        }
        (state.looks, state.looked) = (true, Some(Instant::now()));
        let (all, ending) = (self.clone(), what.ending());
        std::thread::spawn(move || {
            let found = latest(&agent(), RELEASES, Some(ending));
            let mut state = lock(&all.state);
            state.looks = false;
            match found {
                Ok(release) => {
                    let newer = release.map(|r| r.version);
                    state.newer = newer.filter(|v| is_newer(v, VERSION));
                    state.problem = None;
                }
                Err(e) => state.problem = Some(e),
            }
        });
    }

    /// `done` is called when the new program is in its place and only has to be started.
    pub fn install(self: &Arc<Self>, done: impl FnOnce() + Send + 'static) -> Result<(), String> {
        let what = self
            .what
            .clone()
            .ok_or("This station belongs to an app. Update the app")??;
        let mut state = lock(&self.state);
        if state.installs.is_some() {
            return Err("The new version is on its way already".into());
        }
        if state.newer.is_none() {
            return Err("There is no newer version".into());
        }
        if let Installed::Package(_) = &what {
            let note = self.note.as_ref().ok_or("There is no folder")?;
            std::fs::write(note, "Please\n").map_err(|e| format!("{}: {e}", note.display()))?;
        }
        state.problem = None;
        state.arrived.store(0, Ordering::Relaxed);
        state.installs = Some((Instant::now(), SystemTime::now()));
        log::info!("Installs a newer version, as the owner wants");
        if let Installed::Package(_) = &what {
            return Ok(());
        }
        let (all, arrived) = (self.clone(), state.arrived.clone());
        std::thread::spawn(move || match replace(&what, &arrived) {
            Ok(_) => done(),
            Err(e) => {
                log::warn!("Not updated: {e}");
                let mut state = lock(&all.state);
                (state.problem, state.installs) = (Some(format!("Not updated: {e}")), None);
            }
        });
        Ok(())
    }

    /// What became of the note.
    fn follow(&self, state: &mut State) {
        let Some((since, clock)) = state.installs else {
            return;
        };
        if !matches!(self.what, Some(Ok(Installed::Package(_)))) {
            return;
        }
        let path = Path::new(OUTCOME);
        let is_new = |t: SystemTime| t >= clock;
        let told = path.metadata().and_then(|m| m.modified()).is_ok_and(is_new);
        let words = std::fs::read_to_string(path).ok().filter(|_| told);
        let words = words
            .map(|w| w.trim().to_string())
            .filter(|w| !w.is_empty());
        let late = || since.elapsed() > LONGEST;
        if let Some(why) = words.or(late().then(|| "it broke off".into())) {
            log::warn!("Not updated: {why}");
            (state.problem, state.installs) = (Some(format!("Not updated: {why}")), None);
        }
    }

    pub fn json(&self) -> Value {
        let mut state = lock(&self.state);
        self.follow(&mut state);
        let megabytes = state.arrived.load(Ordering::Relaxed) / 1_000_000;
        json!({
            "newer": state.newer,
            "looks": state.looks,
            "looked": state.looked.is_some(),
            "installs": state.installs.is_some(),
            "megabytes": megabytes,
            "problem": state.problem,
            "by_hand": self.what.as_ref().and_then(|w| w.as_ref().err()),
        })
    }
}

/// Puts the newest version in place. Returns which one that is.
fn replace(what: &Installed, arrived: &AtomicU64) -> Result<String, String> {
    let agent = agent();
    let release = latest(&agent, RELEASES, Some(what.ending()))?;
    let release = release.filter(|r| is_newer(&r.version, VERSION));
    let release = release.ok_or("there is no newer version")?;
    if release.asset(what.ending()).is_some_and(|a| !a.is_ours()) {
        return Err("the download is not on the page of the project".into());
    }
    install(&agent, &release, what, &Signers::known(), arrived)?;
    Ok(release.version)
}

/// What the administrator's service does. The station starts again after that.
pub fn as_administrator() -> Result<String, String> {
    let outcome = Path::new(OUTCOME);
    let _ = std::fs::remove_file(outcome);
    let what = Installed::Package(program().into());
    let result = replace(&what, &AtomicU64::new(0));
    if let Err(why) = &result {
        // The station reads it and tells the owner.
        let _ = std::fs::write(outcome, why);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_what_it_can_replace() {
        let own = "/home/me/.local/bin/perfect-sdr-station";
        let at = |place: &str, service| locate(Path::new(place), false, service);
        #[cfg(unix)]
        assert_eq!(at(own, false), Ok(Installed::Program(own.into())));
        let usual = "/usr/bin/perfect-sdr-station";
        assert_eq!(at(usual, true), Ok(Installed::Package(usual.into())));
        assert!(at(usual, false).unwrap_err().contains("package"));
        assert!(locate(Path::new(own), true, true).is_err());
        assert!(is_own_build(program()) && !is_own_build(Path::new(own)));
    }

    #[test]
    fn installs_nothing_that_was_not_found() {
        let updates = Arc::new(Updates::new(None, false));
        updates.look(true);
        assert!(updates.install(|| panic!()).is_err());
        assert_eq!(updates.json()["looked"], false);
        let updates = Arc::new(Updates {
            what: Some(Ok(Installed::Program(
                "/nowhere/perfect-sdr-station".into(),
            ))),
            note: None,
            state: Mutex::default(),
        });
        assert!(
            updates
                .install(|| panic!())
                .unwrap_err()
                .contains("no newer")
        );
    }
}
