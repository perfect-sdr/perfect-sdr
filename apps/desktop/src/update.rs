// SPDX-License-Identifier: MPL-2.0

//! Finds newer versions of the app on GitHub and puts them in the place of this one.
//!
//! The new version takes exactly the place of the old one, so there are never two. Whatever goes wrong before, the old
//! one stays. What a package manager installed is left to it. Only what is signed with the key of the project is
//! installed, see `crates/release`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use gpui::Context;
use perfect_sdr_release::{
    Installed, OLD, PAGE, RELEASES, Release, Signers, install, is_newer, latest,
};
use serde_json::{Value, json};

use crate::VERSION;
use crate::orbit_data::agent;
use crate::station::Station;

/// Whether GitHub is asked for new versions. An app from a store gets them from there.
pub fn asks() -> bool {
    static ASKS: OnceLock<bool> = OnceLock::new();
    *ASKS.get_or_init(|| {
        !crate::MOBILE && !std::env::current_exe().is_ok_and(|program| is_windows_package(&program))
    })
}

/// Whether Windows has installed the app as a package, as the Microsoft Store does. Those are all in one folder of the
/// system, which only Windows itself may change.
fn is_windows_package(program: &Path) -> bool {
    cfg!(windows)
        && program
            .components()
            .any(|c| c.as_os_str().eq_ignore_ascii_case("WindowsApps"))
}
/// The switch for looking without being asked.
pub const BY_ITSELF: &str = "Look for new versions";
/// First look after the start, and time between two.
const SOON: Duration = Duration::from_secs(5);
const LATER: Duration = Duration::from_secs(6 * 3600);

/// Where this app is, or why it cannot replace itself. Looked up once, because the path changes with an update.
fn installed() -> &'static Result<Installed, &'static str> {
    static PLACE: OnceLock<Result<Installed, &str>> = OnceLock::new();
    PLACE.get_or_init(|| {
        let variable = |name| std::env::var_os(name).map(PathBuf::from);
        match std::env::current_exe() {
            Ok(program) => locate(
                &program,
                variable("APPDIR"),
                variable("APPIMAGE"),
                VERSION.contains('+'),
            ),
            Err(_) => Err("The app does not know where it is installed."),
        }
    })
}

fn locate(
    program: &Path,
    appdir: Option<PathBuf>,
    appimage: Option<PathBuf>,
    own_build: bool,
) -> Result<Installed, &'static str> {
    if cfg!(target_os = "android") {
        return Err("New versions are on the page of the releases on GitHub.");
    }
    if cfg!(target_os = "ios") {
        return Err(
            "New versions come from the App Store, or from the computer that has built this one.",
        );
    }
    if is_windows_package(program) {
        return Err("Installed from the Microsoft Store. New versions come from there.");
    }
    if own_build {
        return Err("This app was built from the source code. Build it again to update it.");
    }
    let folder = program.parent().unwrap_or(Path::new(""));
    if cfg!(target_os = "macos") {
        if program
            .components()
            .any(|c| c.as_os_str() == "AppTranslocation")
        {
            return Err(
                "macOS runs the app from a protected copy. Move Perfect SDR into the Applications folder, and open it there.",
            );
        }
        return match program.ancestors().nth(3) {
            Some(bundle) if bundle.extension().is_some_and(|e| e == "app") => {
                Ok(Installed::Bundle(bundle.into()))
            }
            _ => Err("The app is not in its usual form, Perfect SDR.app."),
        };
    }
    if cfg!(windows) {
        return Ok(Installed::Program(program.into()));
    }
    // Other AppImages give these variables to the programs they start.
    if let (Some(appdir), Some(file)) = (appdir, appimage)
        && program.starts_with(appdir)
    {
        return Ok(Installed::AppImage(file));
    }
    if program.starts_with("/app") {
        return Err("Installed with Flatpak. Load the new .flatpak file and install it.");
    }
    if program.starts_with("/usr") && !program.starts_with("/usr/local") {
        return Err("Installed as a package. Load the new .deb or .rpm file and install it.");
    }
    if folder.ends_with("bin") {
        return Ok(Installed::Program(program.into()));
    }
    Err("The app is not in the folder it came with.")
}

/// Removes the version before this one, if that was not possible while it ran.
fn tidy() {
    if let Ok(what) = installed()
        && let Some(work) = what.work()
        && work.join(OLD).exists()
    {
        let _ = std::fs::remove_dir_all(work);
    }
}

enum Job {
    /// Also whether somebody asked for it.
    Look(Receiver<Result<Option<Release>, String>>, bool),
    Install(Receiver<Result<(), String>>, Arc<AtomicU64>),
}

pub struct Updates {
    /// A version that is newer than this one.
    found: Option<Release>,
    job: Option<Job>,
    next: Instant,
    /// GitHub was asked and has nothing newer for this computer.
    newest: bool,
    problem: Option<String>,
    /// The new version is in its place and starts with the next start.
    ready: bool,
    restart: bool,
}

impl Updates {
    pub fn new() -> Self {
        tidy();
        Self {
            found: None,
            job: None,
            next: Instant::now() + SOON,
            newest: false,
            problem: None,
            ready: false,
            restart: false,
        }
    }

    fn look(&mut self, asked: bool) {
        let (sender, result) = channel();
        let ending = installed().as_ref().ok().map(Installed::ending);
        std::thread::spawn(move || _ = sender.send(latest(&agent(), RELEASES, ending)));
        self.job = Some(Job::Look(result, asked));
        self.next = Instant::now() + LATER;
        self.problem = None;
    }

    fn percent(&self) -> Option<u64> {
        let Some(Job::Install(_, arrived)) = &self.job else {
            return None;
        };
        let what = installed().as_ref().ok()?;
        let size = self.found.as_ref()?.asset(what.ending())?.size.max(1);
        Some((arrived.load(Ordering::Relaxed) * 100 / size).min(100))
    }

    /// Why a new version has to be installed by hand.
    pub fn by_hand(&self) -> &'static str {
        installed().as_ref().err().copied().unwrap_or("")
    }

    /// For the settings.
    pub fn words(&self) -> String {
        let version = self.found.as_ref().map_or("", |r| &r.version);
        match (&self.job, &self.problem) {
            (Some(Job::Look(..)), _) => "Looking".into(),
            (Some(Job::Install(..)), _) => match self.percent() {
                Some(100) => format!("Installing {version}"),
                percent => format!("Loading {version}, {} %", percent.unwrap_or(0)),
            },
            (None, Some(problem)) => problem.clone(),
            (None, None) if self.ready => format!("{version} is installed"),
            (None, None) if self.found.is_some() => format!("{version} is available"),
            (None, None) if self.newest => "This is the newest version".into(),
            _ => String::new(),
        }
    }

    /// Label of the button for the next step, if there is one now.
    pub fn step(&self) -> Option<&'static str> {
        match (&self.job, &self.found) {
            _ if !asks() => None,
            (Some(_), _) => None,
            (None, None) => Some("Look now"),
            (None, Some(_)) if self.ready => Some("Restart"),
            (None, Some(_)) if installed().is_ok() => Some("Update"),
            (None, Some(_)) => Some("Download"),
        }
    }

    /// For the bar at the top; only there if there is a new version.
    pub fn button(&self) -> Option<String> {
        let version = &self.found.as_ref()?.version;
        Some(match &self.job {
            Some(Job::Install(..)) => self.words(),
            _ if self.ready => "Restart to update".into(),
            _ => format!("Update to {version}"),
        })
    }
}

impl Station {
    /// Does what the button says.
    pub fn update_step(&mut self) {
        let done = match self.updates.step() {
            Some("Look now") => {
                self.updates.look(true);
                Ok(())
            }
            Some("Restart") => self.restart_updated(),
            Some("Update") => self.install_update(),
            Some(_) => {
                let version = self.updates.found.as_ref().map(|r| &r.version);
                self.shared.open = version.map(|version| format!("{PAGE}{version}"));
                Ok(())
            }
            None => Ok(()),
        };
        if let Err(e) = done {
            self.say(e);
        }
    }

    pub fn look_for_update(&mut self) -> Result<(), String> {
        if !asks() {
            return Err(self.updates.by_hand().into());
        }
        if self.updates.job.is_some() || self.updates.ready {
            return Err(format!("Not now: {}", self.updates.words()));
        }
        self.updates.look(true);
        Ok(())
    }

    pub fn install_update(&mut self) -> Result<(), String> {
        let updates = &mut self.updates;
        if updates.job.is_some() || updates.ready {
            return Err(format!("Not now: {}", updates.words()));
        }
        let release = updates
            .found
            .clone()
            .ok_or("No newer version is known. Look for one first")?;
        let what = installed().clone()?;
        // The checksum comes from the same answer, so the file has to be from this project too.
        if release.asset(what.ending()).is_some_and(|a| !a.is_ours()) {
            return Err("The download is not on the page of the project".into());
        }
        let arrived = Arc::new(AtomicU64::new(0));
        let (sender, result) = channel();
        let count = arrived.clone();
        std::thread::spawn(move || {
            _ = sender.send(install(
                &agent(),
                &release,
                &what,
                &Signers::known(),
                &count,
            ))
        });
        updates.problem = None;
        updates.job = Some(Job::Install(result, arrived));
        Ok(())
    }

    pub fn restart_updated(&mut self) -> Result<(), String> {
        if !self.updates.ready {
            return Err("No new version is installed yet".into());
        }
        self.updates.restart = true;
        Ok(())
    }

    /// Looks at GitHub now and then, and notices what has finished; runs twice a second.
    pub fn follow_updates(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.updates.restart)
            && let Ok(what) = installed()
        {
            cx.set_restart_path(what.path().into());
            cx.set_restart_arguments(std::env::args_os().skip(1).collect());
            cx.restart();
            return;
        }
        let by_itself = asks() && self.is_on(BY_ITSELF) && !VERSION.contains('+');
        let updates = &mut self.updates;
        let mut news = None;
        match &updates.job {
            None if by_itself && !updates.ready && Instant::now() >= updates.next => {
                updates.look(false);
            }
            None => {}
            Some(Job::Look(result, asked)) => {
                let result = match result.try_recv() {
                    Err(TryRecvError::Empty) => return,
                    result => result.unwrap_or_else(|_| Err("GitHub cannot be asked".into())),
                };
                match result {
                    Ok(release) => {
                        updates.found = release.filter(|r| is_newer(&r.version, VERSION));
                        updates.newest = updates.found.is_none();
                    }
                    // Without internet nobody wants to hear about it at every start.
                    Err(e) if *asked => updates.problem = Some(e),
                    Err(_) => {}
                }
                updates.job = None;
            }
            Some(Job::Install(result, _)) => {
                let result = match result.try_recv() {
                    Err(TryRecvError::Empty) => return,
                    result => result.unwrap_or_else(|_| Err("it broke off".into())),
                };
                updates.job = None;
                match result {
                    Ok(()) => updates.ready = true,
                    Err(e) => {
                        log::error!(target: "update", "Not updated: {e}");
                        updates.problem = Some(format!("Not updated: {e}"));
                    }
                }
                news = Some(updates.words());
            }
        }
        if let Some(news) = news {
            self.say(news);
        }
    }

    pub fn update_state(&self) -> Value {
        let updates = &self.updates;
        json!({
            "version": VERSION,
            "newer": updates.found.as_ref().map(|r| &r.version),
            "state": updates.words(),
            "installed": updates.ready,
            "by_hand": Some(updates.by_hand()).filter(|w| !w.is_empty()),
            "busy": updates.job.is_some(),
            "checks_signature": !Signers::known().is_empty(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn knows_how_it_was_installed() {
        let at = |program: &str| locate(Path::new(program), None, None, false);
        let program = "/home/me/.local/bin/perfect-sdr";
        assert_eq!(at(program), Ok(Installed::Program(program.into())));
        assert!(at("/usr/bin/perfect-sdr").unwrap_err().contains(".deb"));
        assert!(at("/app/bin/perfect-sdr").unwrap_err().contains("Flatpak"));
        assert!(at("/home/me/perfect-sdr/target/release/perfect-sdr").is_err());
        let image = |program: &str| {
            let (folder, file) = ("/tmp/.mount_x".into(), "/home/me/p.AppImage".into());
            locate(Path::new(program), Some(folder), Some(file), false)
        };
        let expected = Installed::AppImage("/home/me/p.AppImage".into());
        assert_eq!(image("/tmp/.mount_x/usr/bin/perfect-sdr"), Ok(expected));
        // Started from the terminal of another AppImage.
        assert_eq!(image(program), at(program));
        assert!(locate(Path::new(program), None, None, true).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn leaves_a_package_to_the_store() {
        let at = |program: &str| locate(Path::new(program), None, None, false);
        let program = r"C:\Users\me\perfect-sdr\perfect-sdr.exe";
        assert_eq!(at(program), Ok(Installed::Program(program.into())));
        let package = r"C:\Program Files\WindowsApps\PerfectSDR_1.2.3.0_x64__abc\perfect-sdr.exe";
        assert!(at(package).unwrap_err().contains("Microsoft Store"));
        assert!(is_windows_package(Path::new(package)));
        assert!(!is_windows_package(Path::new(program)));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn finds_the_bundle() {
        let at = |program: &str| locate(Path::new(program), None, None, false);
        let expected = Installed::Bundle("/Applications/Perfect SDR.app".into());
        let program = "Perfect SDR.app/Contents/MacOS/perfect-sdr";
        assert_eq!(at(&format!("/Applications/{program}")), Ok(expected));
        assert!(
            at(&format!(
                "/private/var/folders/x/AppTranslocation/y/d/{program}"
            ))
            .is_err()
        );
        assert!(at("/Users/me/target/release/perfect-sdr").is_err());
    }
}
