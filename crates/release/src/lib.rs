// SPDX-License-Identifier: MPL-2.0

//! Finds newer versions of the app and of the station on GitHub and puts them in the place of the one that runs.
//!
//! The new version takes exactly the place of the old one, so there are never two. Whatever goes wrong before, the old
//! one stays. Only what is signed with the key of the project is installed, see [`signature`].

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde_json::Value;
use ureq::Agent;

mod signature;
#[cfg(any(test, feature = "trial"))]
pub mod trial;

pub use signature::Signers;

/// The newest ones. Each system gets its downloads when they are ready, so the first may have none for this computer yet.
pub const RELEASES: &str =
    "https://api.github.com/repos/perfect-sdr/perfect-sdr/releases?per_page=20";
/// Where downloads may come from: the organization, and the place of the project before 0.20.
const DOWNLOADS: [&str; 2] = [
    "https://github.com/perfect-sdr/perfect-sdr/releases/download/",
    "https://github.com/datcal/perfect-sdr/releases/download/",
];
pub const PAGE: &str = "https://github.com/perfect-sdr/perfect-sdr/releases/tag/v";

/// No download is nearly as large, in bytes.
const LARGEST: u64 = 500 << 20;
/// Neither is a list with checksums.
const LONGEST: u64 = 64 << 10;
/// Folder beside the app for the time of the update. Renaming only works on the same disk.
const WORK: &str = ".perfect-sdr-update";
/// Name of the old version in there.
pub const OLD: &str = "old";

/// What has to be replaced.
#[derive(Clone, Debug, PartialEq)]
pub enum Installed {
    /// The .app of macOS.
    Bundle(PathBuf),
    AppImage(PathBuf),
    /// The program file of a .deb, which only the administrator can replace.
    Package(PathBuf),
    /// Only the program file, from the archive for Linux or Windows.
    Program(PathBuf),
}

impl Installed {
    pub fn path(&self) -> &Path {
        match self {
            Self::Bundle(path)
            | Self::AppImage(path)
            | Self::Package(path)
            | Self::Program(path) => path,
        }
    }

    /// End of the name of the download that fits.
    pub fn ending(&self) -> &'static str {
        match self {
            Self::AppImage(_) => "AppImage",
            Self::Package(_) => "deb",
            Self::Program(_) if cfg!(target_os = "linux") => "tar.gz",
            _ => "zip",
        }
    }

    pub fn work(&self) -> Option<PathBuf> {
        if let Self::Package(_) = self {
            // Nobody but the administrator changes anything in there.
            return Some(Path::new("/var/cache").join(WORK));
        }
        Some(self.path().parent()?.join(WORK))
    }
}

/// The three numbers of a version such as `v0.7.1`; nothing for any other text.
pub fn numbers(version: &str) -> Option<[u32; 3]> {
    let version = version.strip_prefix('v').unwrap_or(version);
    let version = version.split('+').next()?;
    let parts: Option<Vec<u32>> = version.split('.').map(|p| p.parse().ok()).collect();
    parts?.try_into().ok()
}

pub fn is_newer(version: &str, than: &str) -> bool {
    match (numbers(version), numbers(than)) {
        (Some(new), Some(old)) => new > old,
        _ => false,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Asset {
    pub name: String,
    pub address: String,
    pub size: u64,
    /// SHA-256 in hexadecimal digits.
    pub sum: String,
}

impl Asset {
    pub fn is_ours(&self) -> bool {
        DOWNLOADS.iter().any(|d| self.address.starts_with(d))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    /// Without the v.
    pub version: String,
    pub assets: Vec<Asset>,
}

impl Release {
    pub fn parse(all: &Value) -> Option<Self> {
        if all["draft"] == true || all["prerelease"] == true {
            return None;
        }
        let tag = all["tag_name"].as_str()?;
        numbers(tag)?;
        let assets = all["assets"].as_array()?.iter().filter_map(|asset| {
            Some(Asset {
                name: asset["name"].as_str()?.into(),
                address: asset["browser_download_url"].as_str()?.into(),
                size: asset["size"].as_u64()?,
                sum: asset["digest"].as_str()?.strip_prefix("sha256:")?.into(),
            })
        });
        Some(Self {
            version: tag.trim_start_matches('v').into(),
            assets: assets.collect(),
        })
    }

    /// The name of a download without its ending; also that of the folder in it.
    pub fn name(&self) -> String {
        let (system, processor) = (std::env::consts::OS, std::env::consts::ARCH);
        format!("perfect-sdr-v{}-{system}-{processor}", self.version)
    }

    pub fn asset(&self, ending: &str) -> Option<&Asset> {
        let name = format!("{}.{ending}", self.name());
        self.assets.iter().find(|a| a.name == name)
    }

    /// The signed list with the checksums of the downloads for this kind of computer.
    pub fn signed(&self) -> Option<&Asset> {
        let name = format!("{}{}", self.name(), signature::ENDING);
        self.assets.iter().find(|a| a.name == name)
    }

    /// Whether this computer can use it. Without an ending any kind of download will do.
    pub fn is_here(&self, ending: Option<&str>) -> bool {
        match ending {
            Some(ending) => self.asset(ending).is_some(),
            None => {
                let start = format!("{}.", self.name());
                self.assets.iter().any(|a| a.name.starts_with(&start))
            }
        }
    }
}

/// The newest version in an answer of GitHub that has a download for this computer. Fails if it is no list of versions.
pub fn newest(text: &str, ending: Option<&str>) -> Result<Option<Release>, String> {
    let all: Vec<Value> = serde_json::from_str(text)
        .map_err(|_| "GitHub gave an answer that makes no sense".to_string())?;
    Ok(all
        .iter()
        .filter_map(Release::parse)
        .filter(|release| release.is_here(ending))
        .max_by_key(|release| numbers(&release.version)))
}

pub fn latest(
    agent: &Agent,
    source: &str,
    ending: Option<&str>,
) -> Result<Option<Release>, String> {
    let text = agent
        .get(source)
        .header("Accept", "application/vnd.github+json")
        .call()
        .and_then(|mut answer| answer.body_mut().read_to_string())
        .map_err(|e| format!("GitHub cannot be asked: {e}"))?;
    newest(&text, ending)
}

/// Loads a file and compares it with its checksum. Counts the bytes that have arrived.
pub fn load(agent: &Agent, asset: &Asset, to: &Path, arrived: &AtomicU64) -> Result<(), String> {
    if asset.size > LARGEST {
        return Err("the download is too large".into());
    }
    let mut answer = agent
        .get(&asset.address)
        .config()
        .timeout_global(Some(Duration::from_secs(30 * 60)))
        .build()
        .call()
        .map_err(|e| e.to_string())?;
    // One more, to notice a file that is too long.
    let mut body = answer.body_mut().as_reader().take(asset.size + 1);
    let mut file = std::fs::File::create(to).map_err(|e| e.to_string())?;
    let mut sum = ring::digest::Context::new(&ring::digest::SHA256);
    let mut part = vec![0; 64 << 10];
    loop {
        let count = body.read(&mut part).map_err(|e| e.to_string())?;
        if count == 0 {
            break;
        }
        sum.update(&part[..count]);
        file.write_all(&part[..count]).map_err(|e| e.to_string())?;
        arrived.fetch_add(count as u64, Ordering::Relaxed);
    }
    file.sync_all().map_err(|e| e.to_string())?;
    let sum = sum.finish();
    let sum: String = sum.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    if sum != asset.sum {
        return Err("the download is damaged".into());
    }
    Ok(())
}

/// What a signed list says about the checksum of a download.
pub fn signed_sum(
    agent: &Agent,
    release: &Release,
    asset: &Asset,
    signers: &Signers,
) -> Result<String, String> {
    let list = release
        .signed()
        .ok_or("the download is not signed by the project")?;
    let mut answer = agent.get(&list.address).call().map_err(|e| e.to_string())?;
    let text = answer.body_mut().with_config().limit(LONGEST);
    let text = text.read_to_string().map_err(|e| e.to_string())?;
    Ok(signers.sum(&text, &release.version, &asset.name)?)
}

/// Runs a program to its end and returns what it wrote.
pub fn run(command: &mut Command) -> Result<String, String> {
    let name = command.get_program().to_string_lossy().into_owned();
    let output = command.output().map_err(|e| format!("{name}: {e}"))?;
    if !output.status.success() {
        let words = String::from_utf8_lossy(&output.stderr);
        return Err(format!("{name}: {} {}", output.status, words.trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The program of the same name in an unpacked download. On Linux it lies in a folder.
fn find_program(what: &Installed, folder: &Path) -> Result<PathBuf, String> {
    let name = what.path().file_name().ok_or("the program has no name")?;
    let place = match cfg!(target_os = "linux") {
        true => folder.join("bin").join(name),
        false => folder.join(name),
    };
    match place.is_file() {
        true => Ok(place),
        false => Err("the download does not have this program".into()),
    }
}

/// Unpacks a download with what the system has, and returns what takes the place of the old version.
fn unpack(what: &Installed, file: &Path, into: &Path, name: &str) -> Result<PathBuf, String> {
    let program = |folder: &Path| find_program(what, folder);
    match what {
        Installed::Package(_) => Ok(file.into()),
        Installed::AppImage(_) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o755))
                    .map_err(|e| e.to_string())?;
            }
            Ok(file.into())
        }
        Installed::Bundle(_) => {
            // Like the Finder; keeps what the signature needs.
            let mut ditto = Command::new("/usr/bin/ditto");
            run(ditto.args(["-x", "-k"]).arg(file).arg(into))?;
            Ok(into.join(name).join("Perfect SDR.app"))
        }
        Installed::Program(_) => {
            // Keeps what the signature of macOS needs.
            if cfg!(target_os = "macos") {
                let mut ditto = Command::new("/usr/bin/ditto");
                run(ditto.args(["-x", "-k"]).arg(file).arg(into))?;
                return program(&into.join(name));
            }
            // The tar of Windows also reads zip files. Another one may be found first in the path.
            let root = std::env::var_os("SystemRoot").filter(|_| cfg!(windows));
            let tar = root.map_or("tar".into(), |r| {
                PathBuf::from(r).join("System32").join("tar.exe")
            });
            run(Command::new(tar).arg("-xf").arg(file).arg("-C").arg(into))?;
            program(&into.join(name))
        }
    }
}

/// Starts the new version once, so that one that does not run here never replaces one that does.
fn try_out(what: &Installed, new: &Path, version: &str) -> Result<(), String> {
    let program = match what {
        Installed::Bundle(_) => new.join("Contents/MacOS/perfect-sdr"),
        _ => new.into(),
    };
    let words = run(Command::new(program).arg("--version"))
        .map_err(|e| format!("the new version does not run here: {e}"))?;
    let expected = match what {
        Installed::Program(path) => path.file_stem().unwrap_or_default().to_string_lossy(),
        _ => "perfect-sdr".into(),
    };
    if words.trim() != format!("{expected} {version}") {
        return Err("the download is not the version it should be".into());
    }
    Ok(())
}

/// Puts the new version where the old one is. The old one goes into the folder `work`, and back if that fails.
fn swap(place: &Path, new: &Path, work: &Path) -> std::io::Result<()> {
    let old = work.join(OLD);
    std::fs::rename(place, &old)?;
    std::fs::rename(new, place).inspect_err(|_| _ = std::fs::rename(&old, place))
}

pub fn install(
    agent: &Agent,
    release: &Release,
    what: &Installed,
    signers: &Signers,
    arrived: &AtomicU64,
) -> Result<(), String> {
    let mut asset = release
        .asset(what.ending())
        .ok_or("this version has no download for this computer")?
        .clone();
    if !signers.is_empty() {
        asset.sum = signed_sum(agent, release, &asset, signers)?;
    }
    let work = what.work().ok_or("there is no folder")?;
    let refused = |e: std::io::Error| {
        let help = match e.kind() {
            std::io::ErrorKind::PermissionDenied if cfg!(target_os = "macos") => {
                ". Allow Perfect SDR in System Settings, Privacy & Security, App Management"
            }
            std::io::ErrorKind::PermissionDenied => ". You may not change the folder of the app",
            _ => "",
        };
        format!("{}: {e}{help}", what.path().display())
    };
    // From an update that broke off.
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir(&work).map_err(refused)?;
    let steps = || {
        let file = work.join(&asset.name);
        load(agent, &asset, &file, arrived)?;
        if let Installed::Package(_) = what {
            // Works out what else the new version needs.
            let mut apt = Command::new("apt-get");
            apt.env("DEBIAN_FRONTEND", "noninteractive");
            return run(apt.args(["install", "-y"]).arg(&file)).map(|_| ());
        }
        let new = unpack(what, &file, &work, &release.name())?;
        try_out(what, &new, &release.version)?;
        swap(what.path(), &new, &work).map_err(refused)
    };
    let result = steps();
    // Windows keeps the old program until it ends; then `tidy` removes it.
    let _ = std::fs::remove_dir_all(&work);
    result
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn compares_versions() {
        assert!(is_newer("v0.10.0", "0.9.9"));
        assert!(is_newer("0.7.2", "0.7.1+4d1e661"));
        assert!(!is_newer("0.7.1", "0.7.1+4d1e661"));
        assert!(!is_newer("0.7.0", "0.7.1"));
        assert!(!is_newer("nightly", "0.7.1"));
        assert!(!is_newer("0.8.0-beta", "0.7.1"));
    }

    #[test]
    fn reads_an_answer_of_github() {
        let text = r#"{"tag_name": "v0.7.0", "assets": [
            {"name": "SHA256SUMS.txt", "size": 1, "browser_download_url": "https://x", "digest": null},
            {"name": "a.zip", "size": 7, "browser_download_url": "https://y", "digest": "sha256:ab"}]}"#;
        let release = Release::parse(&serde_json::from_str(text).unwrap()).unwrap();
        assert_eq!(release.version, "0.7.0");
        assert_eq!(release.assets.len(), 1);
        assert_eq!(release.assets[0].sum, "ab");
        assert!(newest(r#"{"message": "rate limit"}"#, None).is_err());
    }

    #[test]
    fn waits_for_the_download_for_this_computer() {
        let release = |version: &str, files: &[&str]| {
            let release = Release {
                version: version.into(),
                assets: Vec::new(),
            };
            let assets: Vec<Value> = files
                .iter()
                .map(|file| match *file {
                    "other" => format!("perfect-sdr-v{version}-other.zip"),
                    ending => format!("{}.{ending}", release.name()),
                })
                .map(|name| {
                    json!({"name": name, "size": 1, "browser_download_url": "x", "digest": "sha256:ab"})
                })
                .collect();
            json!({"tag_name": format!("v{version}"), "assets": assets})
        };
        let mut draft = release("0.12.0", &["zip"]);
        draft["draft"] = true.into();
        let all = json!([
            draft,
            release("0.11.0", &["other"]),
            release("0.9.0", &["zip", "deb"]),
            release("0.10.0", &["zip"]),
        ])
        .to_string();
        let version = |ending| newest(&all, ending).unwrap().map(|r| r.version);
        assert_eq!(version(Some("zip")).as_deref(), Some("0.10.0"));
        assert_eq!(version(Some("deb")).as_deref(), Some("0.9.0"));
        assert_eq!(version(None).as_deref(), Some("0.10.0"));
        assert_eq!(version(Some("AppImage")), None);
        assert_eq!(newest("[]", None), Ok(None));
    }

    #[test]
    fn takes_downloads_only_from_the_project() {
        let ours = |address: &str| {
            let (name, sum) = (String::new(), String::new());
            let address = address.into();
            Asset {
                name,
                address,
                size: 1,
                sum,
            }
            .is_ours()
        };
        assert!(ours(
            "https://github.com/datcal/perfect-sdr/releases/download/v1.0.0/a.zip"
        ));
        assert!(ours(
            "https://github.com/perfect-sdr/perfect-sdr/releases/download/v1.0.0/a.zip"
        ));
        assert!(!ours(
            "https://github.com/perfect-sdr/other/releases/download/v1.0.0/a.zip"
        ));
        assert!(!ours(
            "https://github.com.example.org/perfect-sdr/perfect-sdr/releases/download/a.zip"
        ));
    }

    /// Gives this file to everyone who asks.
    #[cfg(target_os = "linux")]
    fn server(file: Vec<u8>) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/file", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    let mut byte = [0];
                    stream.read_exact(&mut byte).unwrap();
                    request.push(byte[0]);
                }
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    file.len()
                );
                stream.write_all(head.as_bytes()).unwrap();
                stream.write_all(&file).unwrap();
            }
        });
        address
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn replaces_the_old_version_and_leaves_nothing_behind() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("perfect-sdr-update-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let write = |path: &Path, text: &str| {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        let place = root.join("home/bin/perfect-sdr");
        let what = Installed::Program(place.clone());
        write(&place, "old");

        let mut release = Release {
            version: "9.0.0".into(),
            assets: Vec::new(),
        };
        let name = release.name();
        let new = "#!/bin/sh\necho perfect-sdr 9.0.0\n";
        write(&root.join(&name).join("bin/perfect-sdr"), new);
        let archive = root.join("archive");
        run(Command::new("tar")
            .arg("-czf")
            .arg(&archive)
            .arg("-C")
            .arg(&root)
            .arg(&name))
        .unwrap();
        let file = std::fs::read(&archive).unwrap();
        let sum = ring::digest::digest(&ring::digest::SHA256, &file);
        let good = Asset {
            name: format!("{name}.tar.gz"),
            size: file.len() as u64,
            address: server(file),
            sum: sum.as_ref().iter().map(|b| format!("{b:02x}")).collect(),
        };
        let none = Signers::none();
        let try_with = |release: &Release, signers: &Signers| {
            let result = install(
                &Agent::new_with_defaults(),
                release,
                &what,
                signers,
                &AtomicU64::new(0),
            );
            let files = std::fs::read_dir(place.parent().unwrap()).unwrap().count();
            assert_eq!(files, 1, "something was left behind");
            (result, std::fs::read_to_string(&place).unwrap())
        };
        let try_it = |release: &Release| try_with(release, &none);

        // Another file than GitHub said.
        release.assets = vec![Asset {
            sum: "00".repeat(32),
            ..good.clone()
        }];
        let (result, there) = try_it(&release);
        assert_eq!(result, Err("the download is damaged".into()));
        assert_eq!(there, "old");

        // A program that is not the version it should be.
        let wrong = Release {
            version: "9.0.1".into(),
            assets: Vec::new(),
        };
        let unpacked = root.join(&name).join("bin/perfect-sdr");
        assert!(try_out(&what, &unpacked, &wrong.version).is_err());
        assert!(try_it(&wrong).0.is_err());

        // A version that knows a key wants a signature, whatever GitHub says about the file.
        let signer = trial::Signer::new();
        let signers = signer.signers();
        let list = |version: &str, sum: &str| {
            let text = signer.list(version, &good.name, sum);
            Asset {
                name: format!("{name}{}", signature::ENDING),
                size: text.len() as u64,
                address: server(text.into_bytes()),
                sum: String::new(),
            }
        };
        let other = "00".repeat(32);
        for (list, reason) in [
            (None, "the download is not signed by the project"),
            (
                Some(list("8.0.0", &good.sum)),
                "the signature is for another version",
            ),
            (Some(list("9.0.0", &other)), "the download is damaged"),
        ] {
            release.assets = std::iter::once(good.clone()).chain(list).collect();
            let (result, there) = try_with(&release, &signers);
            assert_eq!(result, Err(reason.into()));
            assert_eq!(there, "old");
        }

        release.assets = vec![good.clone()];
        assert_eq!(try_it(&release), (Ok(()), new.into()));
        write(&place, "old");
        release.assets.push(list("9.0.0", &good.sum));
        assert_eq!(try_with(&release, &signers), (Ok(()), new.into()));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_old_version_comes_back_if_the_new_one_cannot_take_its_place() {
        let root = std::env::temp_dir().join(format!("perfect-sdr-swap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let work = root.join(WORK);
        std::fs::create_dir_all(&work).unwrap();
        let place = root.join("app");
        std::fs::write(&place, "old").unwrap();
        assert!(swap(&place, &work.join("missing"), &work).is_err());
        assert_eq!(std::fs::read_to_string(&place).unwrap(), "old");
        std::fs::remove_dir_all(&root).unwrap();
    }
}
