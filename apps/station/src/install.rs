// SPDX-License-Identifier: MPL-2.0

//! Has the station start with the computer, with one command.
//!
//! On Linux it is a service of systemd, and a second one shows the app when a screen is plugged in, on a computer without a
//! desktop. A small program called cage gives the app the whole screen there, and ends when the screen is unplugged. The
//! app is only a guest of the station then, so recordings go on all the time. On a computer with a desktop the app opens
//! after somebody has signed in.

use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(target_os = "linux")]
use linux as system;
#[cfg(target_os = "macos")]
use mac as system;
#[cfg(windows)]
use windows as system;

/// Looks for the note of the station that a new version is wanted.
pub const UPDATER: &str = "/etc/systemd/system/perfect-sdr-update.path";

/// What was chosen.
pub struct Wishes {
    /// The app opens by itself where there is a screen.
    pub screen: bool,
    /// Asks to sign in to Tailscale.
    pub tailscale: bool,
    /// Another file with the settings.
    pub config: Option<PathBuf>,
}

/// Runs a program and says what went wrong.
fn run(program: &str, arguments: &[&str]) -> Result<String, String> {
    let done = Command::new(program).args(arguments).output();
    let done = done.map_err(|e| format!("{program}: {e}"))?;
    match done.status.success() {
        true => Ok(String::from_utf8_lossy(&done.stdout).trim().into()),
        false => Err(format!(
            "{program} {}: {}",
            arguments.join(" "),
            String::from_utf8_lossy(&done.stderr).trim()
        )),
    }
}

// Windows keeps its tasks without a file.
#[cfg(unix)]
fn write(path: &Path, text: &str) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("{}: {e}", path.display());
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(failed)?;
    }
    std::fs::write(path, text).map_err(failed)
}

/// A path as text that every file here can hold.
fn plain(path: &Path) -> Result<String, String> {
    let text = path.to_str().ok_or("The path has strange signs")?;
    match text.contains(['"', '%', '\n', '$', '`']) || (text.contains('\\') && !cfg!(windows)) {
        true => Err(format!("Use a simpler path than {text}")),
        false => Ok(text.into()),
    }
}

fn own_path() -> Result<String, String> {
    plain(&std::env::current_exe().map_err(|e| e.to_string())?)
}

impl Wishes {
    /// The whole path, because a service starts in another folder.
    fn settings(&self) -> Result<Option<String>, String> {
        let whole = |path: &PathBuf| std::path::absolute(path).map_err(|e| e.to_string());
        let path = self.config.as_ref().map(whole).transpose()?;
        path.as_deref().map(plain).transpose()
    }
}

/// Returns what to tell the person.
pub fn install(wishes: &Wishes) -> Result<String, String> {
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    return system::install(wishes, &own_path()?);
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    Err("This system has no way to start it by itself that the station knows".into())
}

pub fn uninstall() -> Result<String, String> {
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    return system::uninstall();
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    Err("Nothing was installed".into())
}

/// Whether the app should come up on a screen of this computer now: one is plugged in, and there is no desktop.
pub fn has_free_screen() -> bool {
    #[cfg(target_os = "linux")]
    return linux::is_plugged_in(Path::new("/sys/class/drm")) && !linux::has_desktop();
    #[cfg(not(target_os = "linux"))]
    false
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;

    const STATION: &str = "/etc/systemd/system/perfect-sdr-station.service";
    const SCREEN: &str = "/etc/systemd/system/perfect-sdr-screen.service";
    const RULE: &str = "/etc/udev/rules.d/70-perfect-sdr-screen.rules";
    const UPDATE: &str = "/etc/systemd/system/perfect-sdr-update.service";
    const LOGIN: &str = "/etc/xdg/autostart/perfect-sdr-station.desktop";
    /// Groups that may use sticks, sound cards and transceivers, and the screen. Not every system has all of them.
    const GROUPS: [&str; 4] = ["plugdev", "audio", "dialout", "uucp"];
    const SCREEN_GROUPS: [&str; 3] = ["video", "render", "input"];

    pub fn is_plugged_in(folder: &Path) -> bool {
        let all = std::fs::read_dir(folder).into_iter().flatten().flatten();
        let mut states = all.filter_map(|e| std::fs::read_to_string(e.path().join("status")).ok());
        states.any(|state| state.trim() == "connected")
    }

    /// Whether somebody signs in on a screen here already.
    pub fn has_desktop() -> bool {
        run("systemctl", &["is-active", "display-manager.service"]).is_ok()
            || run("systemctl", &["is-enabled", "display-manager.service"]).is_ok()
    }

    fn known_groups(all: &[&str]) -> String {
        let known = std::fs::read_to_string("/etc/group").unwrap_or_default();
        let is_known = |name: &&&str| known.lines().any(|l| l.split(':').next() == Some(**name));
        let known: Vec<&str> = all.iter().filter(is_known).copied().collect();
        known.join(" ")
    }

    pub fn station_unit(user: &str, program: &str, config: Option<&str>, groups: &str) -> String {
        let config = config.map_or(String::new(), |c| format!(" --config \"{c}\""));
        format!(
            "[Unit]\n\
             Description=Remote station of Perfect SDR\n\
             After=network.target\n\n\
             [Service]\n\
             User={user}\n\
             SupplementaryGroups={groups}\n\
             ExecStart=\"{program}\"{config}\n\
             Restart=always\n\
             RestartSec=5\n\
             TimeoutStopSec=15\n\n\
             [Install]\n\
             WantedBy=multi-user.target\n"
        )
    }

    /// A session of its own on the seventh console. Plugging the screen in again, or a restart, brings it back after
    /// somebody has closed the app.
    pub fn screen_unit(user: &str, station: &str, app: &str, cage: &str, groups: &str) -> String {
        format!(
            "[Unit]\n\
             Description=Perfect SDR on a screen of this computer\n\
             After=systemd-user-sessions.service systemd-logind.service perfect-sdr-station.service\n\
             Wants=dbus.socket systemd-logind.service\n\
             Conflicts=getty@tty7.service\n\
             ConditionPathExists=/dev/tty0\n\
             StartLimitIntervalSec=0\n\n\
             [Service]\n\
             User={user}\n\
             SupplementaryGroups={groups}\n\
             PAMName=login\n\
             TTYPath=/dev/tty7\n\
             TTYReset=yes\n\
             TTYVHangup=yes\n\
             TTYVTDisallocate=yes\n\
             StandardInput=tty-fail\n\
             StandardOutput=journal\n\
             UtmpIdentifier=tty7\n\
             UtmpMode=user\n\
             ExecCondition=\"{station}\" --has-screen\n\
             ExecStartPre=+-chvt 7\n\
             ExecStart=\"{cage}\" -s -- {app} --screen\n\
             ExecStopPost=+-chvt 1\n\n\
             [Install]\n\
             WantedBy=multi-user.target\n"
        )
    }

    /// The station itself may not change what a package has installed. This takes only the newest version of the project.
    pub fn update_unit(program: &str, note: &str) -> String {
        format!(
            "[Unit]\n\
             Description=Newer version of the remote station of Perfect SDR\n\n\
             [Service]\n\
             Type=oneshot\n\
             ExecStartPre=rm -f \"{note}\"\n\
             ExecStart=\"{program}\" --update-now\n\
             ExecStartPost=systemctl try-restart perfect-sdr-station.service\n\
             TimeoutStartSec=30min\n"
        )
    }

    pub fn update_path(note: &str) -> String {
        // Unlike words of a command, a path here has no quotes.
        format!(
            "[Unit]\n\
             Description=Waits until a newer version of the remote station is wanted\n\n\
             [Path]\n\
             PathExists={note}\n\n\
             [Install]\n\
             WantedBy=multi-user.target\n"
        )
    }

    /// The kernel tells when a screen is plugged in. A service that runs already is left alone.
    const RULES: &str = "ACTION==\"change\", SUBSYSTEM==\"drm\", ENV{HOTPLUG}==\"1\", \
                         RUN+=\"/usr/bin/systemctl --no-block start perfect-sdr-screen.service\"\n";

    /// How the app is started, with the file of the station if it is not at the usual place.
    fn app_command(app: &Path, config: Option<&str>) -> String {
        let at = config.map_or(String::new(), |c| format!("={c}"));
        format!("\"{}\" \"--at-station{at}\"", app.display())
    }

    fn login_entry(app: &str) -> String {
        format!(
            "[Desktop Entry]\n\
             Type=Application\n\
             Name=Perfect SDR\n\
             Icon=perfect-sdr\n\
             Exec={app}\n"
        )
    }

    fn as_root() -> Result<(), String> {
        match rustix::process::geteuid().is_root() {
            true => Ok(()),
            false => {
                Err("This changes what starts with the computer. Run it again with sudo".into())
            }
        }
    }

    /// Who the station belongs to: the one who has typed the command.
    fn user() -> Result<String, String> {
        let user = std::env::var("SUDO_USER").unwrap_or_default();
        let is_plain = |c: char| c.is_ascii_alphanumeric() || "-_.".contains(c);
        match user.is_empty() || user == "root" || !user.chars().all(is_plain) {
            true => {
                Err("Sign in as the user who shall own the station, and run it with sudo".into())
            }
            false => Ok(user),
        }
    }

    pub fn install(wishes: &Wishes, program: &str) -> Result<String, String> {
        as_root()?;
        let user = user()?;
        let config = wishes.settings()?;
        // Makes the settings and their password, as this user.
        let mut arguments = vec!["-u", &user, "--", program, "--password"];
        if wishes.tailscale {
            arguments.push("--tailscale");
        }
        if let Some(config) = &config {
            arguments.extend(["--config", config]);
        }
        let password = run("runuser", &arguments)?;
        let groups = known_groups(&GROUPS);
        write(
            Path::new(STATION),
            &station_unit(&user, program, config.as_deref(), &groups),
        )?;
        let mut told = format!("The station runs now, and starts with the computer.\n{password}\n");
        let app = Path::new(program).with_file_name("perfect-sdr");
        let mut shows = false;
        if wishes.screen && app.exists() {
            let app = app_command(&app, config.as_deref());
            write(Path::new(LOGIN), &login_entry(&app))?;
            if has_desktop() {
                told += "Perfect SDR opens by itself after you sign in on the screen.\n";
            } else {
                match cage() {
                    Ok(cage) => {
                        let mut groups = groups.clone();
                        groups = format!("{groups} {}", known_groups(&SCREEN_GROUPS));
                        write(
                            Path::new(SCREEN),
                            &screen_unit(&user, program, &app, &cage, groups.trim()),
                        )?;
                        write(Path::new(RULE), RULES)?;
                        let _ = run("udevadm", &["control", "--reload"]);
                        shows = true;
                        told += "Plug in a screen, and Perfect SDR opens on it without asking for a password.\n";
                    }
                    Err(e) => {
                        told +=
                            &format!("The app cannot open on a screen here, cage is missing: {e}\n")
                    }
                }
            }
        }
        let place = password.lines().find_map(|l| l.strip_prefix("Settings: "));
        // Only what a package has installed needs the administrator.
        let packaged = program.starts_with("/usr/bin") && Path::new("/usr/bin/apt-get").exists();
        let note = place.map(|p| Path::new(p).with_file_name(crate::update::NOTE));
        let updates = match note.filter(|_| packaged) {
            Some(note) => {
                let note = plain(&note)?;
                write(Path::new(UPDATE), &update_unit(program, &note))?;
                write(Path::new(UPDATER), &update_path(&note))?;
                true
            }
            None => false,
        };
        run("systemctl", &["daemon-reload"])?;
        if updates {
            run("systemctl", &["enable", "--now", "perfect-sdr-update.path"])?;
        }
        run("systemctl", &["enable", "perfect-sdr-station.service"])?;
        // Also when an older one runs.
        run("systemctl", &["restart", "perfect-sdr-station.service"])?;
        if shows {
            run("systemctl", &["enable", "perfect-sdr-screen.service"])?;
            run(
                "systemctl",
                &["--no-block", "start", "perfect-sdr-screen.service"],
            )?;
        }
        if wishes.tailscale {
            told +=
                "The page to sign in to Tailscale stands in: journalctl -u perfect-sdr-station\n";
        }
        told += "What it says: journalctl -u perfect-sdr-station\n\
                 Undo this: sudo perfect-sdr-station --uninstall";
        Ok(told)
    }

    /// The path of cage, which is installed if this system has it.
    fn cage() -> Result<String, String> {
        let find = || run("sh", &["-c", "command -v cage"]);
        if let Ok(path) = find() {
            return Ok(path);
        }
        println!("Installing cage, which shows the app on a screen without a desktop");
        let _ = run("apt-get", &["update"]);
        run(
            "apt-get",
            &[
                "install",
                "-y",
                "cage",
                "mesa-vulkan-drivers",
                "libgl1-mesa-dri",
                "polkitd",
            ],
        )?;
        find()
    }

    pub fn uninstall() -> Result<String, String> {
        as_root()?;
        for unit in [
            "perfect-sdr-update.path",
            "perfect-sdr-screen.service",
            "perfect-sdr-station.service",
        ] {
            let _ = run("systemctl", &["disable", "--now", unit]);
        }
        for path in [STATION, SCREEN, RULE, LOGIN, UPDATE, UPDATER] {
            match std::fs::remove_file(path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    return Err(format!("{path}: {e}"));
                }
                _ => {}
            }
        }
        run("systemctl", &["daemon-reload"])?;
        let _ = run("udevadm", &["control", "--reload"]);
        Ok(
            "The station does not start by itself any more. Its settings and recordings stay."
                .into(),
        )
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn sees_a_screen() {
            let folder = std::env::temp_dir().join(format!("psdr-drm-{}", std::process::id()));
            let port = |name: &str, state: &str| {
                let port = folder.join(name);
                std::fs::create_dir_all(&port).unwrap();
                std::fs::write(port.join("status"), state).unwrap();
            };
            assert!(!is_plugged_in(&folder));
            port("card1-HDMI-A-1", "disconnected\n");
            std::fs::create_dir_all(folder.join("card1")).unwrap();
            assert!(!is_plugged_in(&folder));
            port("card1-HDMI-A-2", "connected\n");
            assert!(is_plugged_in(&folder));
            std::fs::remove_dir_all(&folder).unwrap();
        }

        /// Asks systemd itself, where it is there.
        #[test]
        fn systemd_understands_the_services() {
            let folder = std::env::temp_dir().join(format!("psdr-units-{}", std::process::id()));
            // Programs that are everywhere, because their paths are looked at too.
            let station = station_unit("root", "/bin/sh", Some("/a b/c.toml"), "audio");
            let app = app_command(Path::new("/a/app"), Some("/a b/c.toml"));
            assert_eq!(app, "\"/a/app\" \"--at-station=/a b/c.toml\"");
            let screen = screen_unit("root", "/bin/sh", &app, "/bin/sh", "audio video");
            assert!(station.contains("ExecStart=\"/bin/sh\" --config \"/a b/c.toml\"\n"));
            for (name, text) in [
                ("perfect-sdr-station.service", station),
                ("perfect-sdr-screen.service", screen),
                (
                    "perfect-sdr-update.service",
                    update_unit("/bin/sh", "/a b/note"),
                ),
                ("perfect-sdr-update.path", update_path("/a b/note")),
            ] {
                let path = folder.join(name);
                write(&path, &text).unwrap();
                let Ok(done) = Command::new("systemd-analyze")
                    .arg("verify")
                    .arg("--man=no")
                    .arg(&path)
                    .output()
                else {
                    break;
                };
                let said = String::from_utf8_lossy(&done.stderr);
                let ours: Vec<&str> = said.lines().filter(|l| l.contains("psdr-units")).collect();
                assert!(ours.is_empty(), "{ours:#?}");
            }
            std::fs::remove_dir_all(&folder).unwrap();
        }
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use super::*;

    const LABEL: &str = "io.github.perfect-sdr.station";

    fn file() -> Result<PathBuf, String> {
        let home = std::env::home_dir().ok_or("There is no home folder")?;
        Ok(home.join(format!("Library/LaunchAgents/{LABEL}.plist")))
    }

    fn domain() -> String {
        format!("gui/{}", rustix::process::getuid().as_raw())
    }

    fn agent(program: &str, config: Option<&str>) -> String {
        let escaped = |text: &str| text.replace('&', "&amp;").replace('<', "&lt;");
        let mut words = vec![escaped(program)];
        if let Some(config) = config {
            words.extend(["--config".into(), escaped(config)]);
        }
        let words: String = words
            .iter()
            .map(|w| format!("<string>{w}</string>"))
            .collect();
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
             <plist version=\"1.0\"><dict>\n\
             <key>Label</key><string>{LABEL}</string>\n\
             <key>ProgramArguments</key><array>{words}</array>\n\
             <key>RunAtLoad</key><true/>\n\
             <key>KeepAlive</key><true/>\n\
             </dict></plist>\n"
        )
    }

    pub fn install(wishes: &Wishes, program: &str) -> Result<String, String> {
        let config = wishes.settings()?;
        let mut arguments = vec!["--password"];
        if wishes.tailscale {
            arguments.push("--tailscale");
        }
        if let Some(config) = &config {
            arguments.extend(["--config", config]);
        }
        let password = run(program, &arguments)?;
        let file = file()?;
        write(&file, &agent(program, config.as_deref()))?;
        let _ = run("launchctl", &["bootout", &format!("{}/{LABEL}", domain())]);
        run(
            "launchctl",
            &["bootstrap", &domain(), &file.to_string_lossy()],
        )?;
        Ok(format!(
            "The station runs now, and starts when you sign in.\n{password}\nUndo this: perfect-sdr-station --uninstall"
        ))
    }

    pub fn uninstall() -> Result<String, String> {
        let _ = run("launchctl", &["bootout", &format!("{}/{LABEL}", domain())]);
        let _ = std::fs::remove_file(file()?);
        Ok(
            "The station does not start by itself any more. Its settings and recordings stay."
                .into(),
        )
    }
}

#[cfg(windows)]
mod windows {
    use super::*;

    const TASK: &str = "Perfect SDR station";

    pub fn install(wishes: &Wishes, program: &str) -> Result<String, String> {
        let config = wishes.settings()?;
        let mut arguments = vec!["--password"];
        if wishes.tailscale {
            arguments.push("--tailscale");
        }
        if let Some(config) = &config {
            arguments.extend(["--config", config]);
        }
        let password = run(program, &arguments)?;
        let config = config.map_or(String::new(), |c| format!(" --config \"{c}\""));
        // Without a window of its own.
        let command = format!("conhost.exe --headless \"{program}\"{config}");
        run(
            "schtasks",
            &[
                "/Create", "/F", "/SC", "ONLOGON", "/RL", "LIMITED", "/TN", TASK, "/TR", &command,
            ],
        )?;
        run("schtasks", &["/Run", "/TN", TASK])?;
        Ok(format!(
            "The station runs now, and starts when you sign in.\n{password}\nUndo this: perfect-sdr-station --uninstall"
        ))
    }

    pub fn uninstall() -> Result<String, String> {
        let _ = run("schtasks", &["/End", "/TN", TASK]);
        run("schtasks", &["/Delete", "/F", "/TN", TASK])?;
        Ok(
            "The station does not start by itself any more. Its settings and recordings stay."
                .into(),
        )
    }
}
