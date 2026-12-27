// SPDX-License-Identifier: MPL-2.0

//! Finds USB devices for people (HID) and writes to them, on each system with what it has.

/// A device that is plugged in.
#[derive(Clone, PartialEq, Debug)]
pub struct Device {
    pub vendor: u16,
    pub product: u16,
    pub path: String,
}

pub use system::{devices, write};

#[cfg(target_os = "linux")]
mod system {
    use std::fs::{File, OpenOptions};
    use std::io::{ErrorKind, Write};
    use std::path::Path;

    use super::Device;

    pub fn devices() -> Vec<Device> {
        devices_in(Path::new("/sys/class/hidraw"))
    }

    /// Every device has a folder with the name of its file in /dev.
    fn devices_in(folder: &Path) -> Vec<Device> {
        let Ok(entries) = std::fs::read_dir(folder) else {
            return Vec::new();
        };
        entries
            .flatten()
            .filter_map(|entry| {
                let text = std::fs::read_to_string(entry.path().join("device/uevent")).ok()?;
                let (vendor, product) = numbers(&text)?;
                let name = entry.file_name().into_string().ok()?;
                Some(Device {
                    vendor,
                    product,
                    path: format!("/dev/{name}"),
                })
            })
            .collect()
    }

    /// From a line such as `HID_ID=0003:00002C0D:00000010`.
    fn numbers(text: &str) -> Option<(u16, u16)> {
        let line = text.lines().find_map(|l| l.strip_prefix("HID_ID="))?;
        let mut parts = line.split(':').skip(1);
        let mut number = || u16::from_str_radix(parts.next()?.trim_start_matches('0'), 16).ok();
        Some((number()?, number()?))
    }

    fn open(path: &str) -> std::io::Result<File> {
        OpenOptions::new().write(true).open(path)
    }

    pub fn write(path: &str, report: &[u8]) -> Result<(), String> {
        let mut file = open(path).map_err(|e| match e.kind() {
            ErrorKind::PermissionDenied => {
                "Linux does not let you use the light yet, it needs a rule for udev".into()
            }
            ErrorKind::NotFound => "The light is not plugged in".into(),
            _ => format!("The light cannot be used: {e}"),
        })?;
        file.write_all(report)
            .map_err(|e| format!("The light does not answer: {e}"))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn finds_devices() {
            let folder =
                std::env::temp_dir().join(format!("perfect-sdr-hid-{}", std::process::id()));
            for (name, text) in [
                (
                    "hidraw0",
                    "DRIVER=hid\nHID_ID=0003:00002C0D:00000010\nHID_NAME=x\n",
                ),
                ("hidraw1", "HID_ID=0003:zz\n"),
                ("hidraw2", ""),
            ] {
                let device = folder.join(name).join("device");
                std::fs::create_dir_all(&device).unwrap();
                std::fs::write(device.join("uevent"), text).unwrap();
            }
            std::fs::create_dir_all(folder.join("hidraw3")).unwrap();
            let found = devices_in(&folder);
            std::fs::remove_dir_all(&folder).unwrap();
            let expected = Device {
                vendor: 0x2c0d,
                product: 0x10,
                path: "/dev/hidraw0".into(),
            };
            assert_eq!(found, [expected]);
            assert!(devices_in(&folder).is_empty());
        }

        #[test]
        fn writes_a_report() {
            let path =
                std::env::temp_dir().join(format!("perfect-sdr-report-{}", std::process::id()));
            std::fs::write(&path, "").unwrap();
            write(path.to_str().unwrap(), &[0, 1, 2]).unwrap();
            assert_eq!(std::fs::read(&path).unwrap(), [0, 1, 2]);
            std::fs::remove_file(&path).unwrap();
            let error = write(path.to_str().unwrap(), &[0]).unwrap_err();
            assert!(error.contains("not plugged in"));
        }
    }
}

#[cfg(windows)]
mod system {
    use std::fs::{File, OpenOptions};
    use std::io::Write;
    use std::os::windows::io::AsRawHandle;

    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Device_Interface_List_SizeW,
        CM_Get_Device_Interface_ListW, CR_SUCCESS,
    };
    use windows_sys::Win32::Devices::HumanInterfaceDevice::{
        HIDP_CAPS, HIDP_STATUS_SUCCESS, HidD_FreePreparsedData, HidD_GetHidGuid,
        HidD_GetPreparsedData, HidP_GetCaps,
    };

    use super::Device;

    /// The paths of all of them, one after the other with a 0 behind each.
    fn paths() -> Option<Vec<u16>> {
        const PRESENT: u32 = CM_GET_DEVICE_INTERFACE_LIST_PRESENT;
        let mut length = 0;
        // SAFETY: Windows writes the kind into our memory, then the length, then no more than that length.
        unsafe {
            let mut kind = std::mem::zeroed();
            HidD_GetHidGuid(&mut kind);
            let nobody = std::ptr::null();
            if CM_Get_Device_Interface_List_SizeW(&mut length, &kind, nobody, PRESENT) != CR_SUCCESS
            {
                return None;
            }
            let mut list = vec![0; length as usize];
            let result =
                CM_Get_Device_Interface_ListW(&kind, nobody, list.as_mut_ptr(), length, PRESENT);
            (result == CR_SUCCESS).then_some(list)
        }
    }

    /// From a path such as `\\?\hid#vid_2c0d&pid_0010#7&1a2b3c&0&0000#{...}`.
    fn number(path: &str, name: &str) -> Option<u16> {
        let start = path.find(name)? + name.len();
        u16::from_str_radix(path.get(start..start + 4)?, 16).ok()
    }

    pub fn devices() -> Vec<Device> {
        let list = paths().unwrap_or_default();
        list.split(|c| *c == 0)
            .filter_map(|path| {
                let path = String::from_utf16(path).ok()?;
                let low = path.to_ascii_lowercase();
                Some(Device {
                    vendor: number(&low, "vid_")?,
                    product: number(&low, "pid_")?,
                    path,
                })
            })
            .collect()
    }

    /// How long every report has to be.
    fn length(file: &File) -> Option<usize> {
        // SAFETY: the handle is open, and what Windows made for us is given back before the end.
        unsafe {
            let mut data = 0;
            if !HidD_GetPreparsedData(file.as_raw_handle(), &mut data) {
                return None;
            }
            let mut caps: HIDP_CAPS = std::mem::zeroed();
            let result = HidP_GetCaps(data, &mut caps);
            HidD_FreePreparsedData(data);
            (result == HIDP_STATUS_SUCCESS).then_some(caps.OutputReportByteLength.into())
        }
    }

    pub fn write(path: &str, report: &[u8]) -> Result<(), String> {
        // Both read and write are shared, so other programs may have it open.
        let mut file = OpenOptions::new()
            .write(true)
            .open(path)
            .map_err(|e| format!("The light cannot be used: {e}"))?;
        let mut report = report.to_vec();
        // Windows refuses a report that is too short.
        let length = length(&file).unwrap_or_default().max(report.len());
        report.resize(length, 0);
        file.write_all(&report)
            .map_err(|e| format!("The light does not answer: {e}"))
    }
}

#[cfg(target_os = "macos")]
mod system {
    use std::ffi::c_void;
    use std::ptr::null;

    use core_foundation::base::{CFRelease, CFType, TCFType, kCFAllocatorDefault};
    use core_foundation::number::CFNumber;
    use core_foundation::set::{CFSet, CFSetRef};
    use core_foundation::string::{CFString, CFStringRef};

    use super::Device;

    type Manager = *const c_void;
    type Handle = *const c_void;

    /// kIOHIDReportTypeOutput.
    const OUTPUT: i32 = 1;

    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IOHIDManagerCreate(allocator: *const c_void, options: u32) -> Manager;
        fn IOHIDManagerSetDeviceMatching(manager: Manager, matching: *const c_void);
        fn IOHIDManagerCopyDevices(manager: Manager) -> CFSetRef;
        fn IOHIDDeviceGetProperty(device: Handle, key: CFStringRef) -> *const c_void;
        fn IOHIDDeviceOpen(device: Handle, options: u32) -> i32;
        fn IOHIDDeviceClose(device: Handle, options: u32) -> i32;
        fn IOHIDDeviceSetReport(
            device: Handle,
            kind: i32,
            number: isize,
            report: *const u8,
            length: isize,
        ) -> i32;
    }

    fn number(device: Handle, key: &str) -> Option<i64> {
        let key = CFString::new(key);
        // SAFETY: the device lives in the set of the caller. The value belongs to the device, so it is only borrowed.
        let value = unsafe {
            let value = IOHIDDeviceGetProperty(device, key.as_concrete_TypeRef());
            (!value.is_null()).then(|| CFType::wrap_under_get_rule(value))?
        };
        value.downcast::<CFNumber>()?.to_i64()
    }

    fn describe(device: Handle) -> Option<Device> {
        let vendor = number(device, "VendorID")?.try_into().ok()?;
        let product = number(device, "ProductID")?.try_into().ok()?;
        // The place where it is plugged in.
        let place = number(device, "LocationID").unwrap_or_default();
        Some(Device {
            vendor,
            product,
            path: format!("{vendor:04x}:{product:04x}@{place:08x}"),
        })
    }

    /// Hands over every device as long as they live.
    fn with_all<T>(work: impl FnOnce(&[Handle]) -> T) -> T {
        // SAFETY: the manager is released once, after the set that holds the devices.
        unsafe {
            let manager = IOHIDManagerCreate(kCFAllocatorDefault.cast(), 0);
            if manager.is_null() {
                return work(&[]);
            }
            IOHIDManagerSetDeviceMatching(manager, null());
            let set = IOHIDManagerCopyDevices(manager);
            let result = match set.is_null() {
                true => work(&[]),
                false => {
                    let set: CFSet<*const c_void> = CFSet::wrap_under_create_rule(set);
                    work(&handles(&set))
                }
            };
            CFRelease(manager);
            result
        }
    }

    fn handles(set: &CFSet<*const c_void>) -> Vec<Handle> {
        use core_foundation::set::CFSetGetValues;

        let mut handles = vec![null(); set.len()];
        // SAFETY: there is room for all of them.
        unsafe { CFSetGetValues(set.as_concrete_TypeRef(), handles.as_mut_ptr()) };
        handles
    }

    pub fn devices() -> Vec<Device> {
        with_all(|all| all.iter().filter_map(|d| describe(*d)).collect())
    }

    pub fn write(path: &str, report: &[u8]) -> Result<(), String> {
        // The number of the report goes separately, and is no part of it if it is 0.
        let (number, report) = match report {
            [0, rest @ ..] => (0, rest),
            [number, ..] => (isize::from(*number), report),
            [] => return Ok(()),
        };
        with_all(|all| {
            let device = all
                .iter()
                .find(|d| describe(**d).is_some_and(|d| d.path == path))
                .ok_or("The light is not plugged in")?;
            // SAFETY: the device lives as long as this closure runs, and the report is as long as it says.
            let result = unsafe {
                let result = match IOHIDDeviceOpen(*device, 0) {
                    0 => {
                        let length = report.len() as isize;
                        IOHIDDeviceSetReport(*device, OUTPUT, number, report.as_ptr(), length)
                    }
                    error => error,
                };
                IOHIDDeviceClose(*device, 0);
                result
            };
            match result {
                0 => Ok(()),
                e => Err(format!("The light cannot be used: error {e:#x}")),
            }
        })
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod system {
    use super::Device;

    pub fn devices() -> Vec<Device> {
        Vec::new()
    }

    pub fn write(_: &str, _: &[u8]) -> Result<(), String> {
        Err("There are no lights for this device".into())
    }
}
