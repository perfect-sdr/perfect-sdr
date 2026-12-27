// SPDX-License-Identifier: MPL-2.0

//! Where recordings can go: a folder of this computer, or a disk that is plugged in.

use std::io;
use std::path::{Path, PathBuf};

/// Of the folder on each disk.
pub const FOLDER: &str = "Perfect SDR recordings";

#[derive(Clone, Debug, PartialEq)]
pub struct Disk {
    pub name: String,
    /// Where the recordings go on it.
    pub folder: PathBuf,
}

/// The disks that are plugged in now, without the one the system runs from.
pub fn plugged_in() -> Vec<Disk> {
    let places = mounted();
    let disk = |place: PathBuf| Disk {
        name: place.file_name().map_or_else(
            || place.display().to_string(),
            |n| n.to_string_lossy().into(),
        ),
        folder: place.join(FOLDER),
    };
    places.into_iter().map(disk).collect()
}

#[cfg(target_os = "linux")]
fn mounted() -> Vec<PathBuf> {
    let table = std::fs::read_to_string("/proc/mounts").unwrap_or_default();
    read_mounts(&table)
}

/// Finds those of a table like `/proc/mounts` that are there for files of people.
#[cfg(any(target_os = "linux", test))]
fn read_mounts(table: &str) -> Vec<PathBuf> {
    let places = table.lines().filter_map(|line| {
        let mut parts = line.split(' ');
        let (device, place) = (parts.next()?, parts.next()?);
        // Spaces are written as numbers there.
        let place = place
            .replace("\\040", " ")
            .replace("\\011", "\t")
            .replace("\\134", "\\");
        let is_disk =
            device.starts_with("/dev/") || device.starts_with("//") || device.contains(":/");
        let is_own = ["/media/", "/run/media/", "/mnt/"]
            .iter()
            .any(|p| place.starts_with(p));
        (is_disk && is_own).then(|| place.into())
    });
    places.collect()
}

#[cfg(target_vendor = "apple")]
fn mounted() -> Vec<PathBuf> {
    let all = std::fs::read_dir("/Volumes")
        .into_iter()
        .flatten()
        .flatten();
    // The disk of the system is only a link there.
    all.filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .collect()
}

#[cfg(windows)]
fn mounted() -> Vec<PathBuf> {
    ('D'..='Z')
        .map(|letter| PathBuf::from(format!("{letter}:\\")))
        .filter(|place| place.is_dir())
        .collect()
}

#[cfg(not(any(target_os = "linux", target_vendor = "apple", windows)))]
fn mounted() -> Vec<PathBuf> {
    Vec::new()
}

/// Bytes that are free, and all bytes, on the disk with this folder. It need not be there yet.
pub fn space(folder: &Path) -> io::Result<(u64, u64)> {
    let there = folder.ancestors().find(|f| f.is_dir());
    measure(there.unwrap_or(folder))
}

#[cfg(unix)]
fn measure(folder: &Path) -> io::Result<(u64, u64)> {
    let told = rustix::fs::statvfs(folder)?;
    Ok((told.f_bavail * told.f_frsize, told.f_blocks * told.f_frsize))
}

#[cfg(windows)]
fn measure(folder: &Path) -> io::Result<(u64, u64)> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDiskFreeSpaceExW(
            folder: *const u16,
            free: *mut u64,
            all: *mut u64,
            free_for_all: *mut u64,
        ) -> i32;
    }
    let name: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    let (mut free, mut all) = (0, 0);
    // SAFETY: the name ends with a zero, and both numbers live longer than the call. The last one may be left out.
    let done =
        unsafe { GetDiskFreeSpaceExW(name.as_ptr(), &mut free, &mut all, std::ptr::null_mut()) };
    match done {
        0 => Err(io::Error::last_os_error()),
        _ => Ok((free, all)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_disks_and_their_space() {
        let table = "/dev/mmcblk0p2 / ext4 rw 0 0\n/dev/sda1 /media/pi/MY\\040DISK vfat rw 0 0\n\
                     tmpfs /mnt/ram tmpfs rw 0 0\nnas:/films /mnt/nas nfs rw 0 0\n/dev/loop1 /snap/core squashfs ro 0 0";
        let found = read_mounts(table);
        assert_eq!(
            found,
            [PathBuf::from("/media/pi/MY DISK"), "/mnt/nas".into()]
        );
        let (free, all) = space(&std::env::temp_dir().join("not/there/yet")).unwrap();
        assert!(0 < free && free <= all);
    }
}
