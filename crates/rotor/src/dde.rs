// SPDX-License-Identifier: MPL-2.0

//! Hears from programs on Windows that follow satellites where the antenna has to look, over DDE.
//!
//! The formats are those of "Dynamic Data Exchange (DDE) Specifications for Nova for Windows" on nlsa.com, and of
//! "Specification of DDE drivers for Orbitron" on stoff.pl. The page about Nova leaves out how its names are used: the
//! program is NFW32, the topic NFW_DATA and the item NFW_SERVER.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What is older than this says nothing about now.
const OLD: Duration = Duration::from_secs(10);

/// A program that follows satellites.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tracker {
    Nova,
    Orbitron,
}

/// Where a satellite is, as another program says.
#[derive(Clone, PartialEq, Debug)]
pub struct Sighting {
    pub satellite: String,
    /// From 0 to 360.
    pub azimuth: f64,
    /// Below 0 it is under the horizon.
    pub elevation: f64,
    /// In hertz, with the Doppler shift. Nova does not tell it.
    pub downlink: Option<f64>,
    pub uplink: Option<f64>,
}

impl Tracker {
    pub const ALL: [Self; 2] = [Self::Nova, Self::Orbitron];

    /// Name of the program, topic and item.
    pub fn conversation(self) -> [&'static str; 3] {
        match self {
            Self::Nova => ["NFW32", "NFW_DATA", "NFW_SERVER"],
            Self::Orbitron => ["Orbitron", "Tracking", "TrackingData"],
        }
    }

    /// Understands what the program says, such as `Mir AZ:116.4 EL:-21.0 RR:-1.4396996895 AH:N` from Nova and
    /// `SNISS_ZARYA AZ182.1 EL36.3 DN145800000 UP145800000 UMFM-N` from Orbitron. `None` if it follows nothing.
    pub fn read(self, text: &str) -> Option<Sighting> {
        let text = text.split('\0').next()?.trim();
        let value = |word: &str, name: &str| {
            let rest = word.strip_prefix(name)?;
            let rest = match self {
                Self::Nova => rest.strip_prefix(':')?,
                Self::Orbitron => rest,
            };
            rest.parse::<f64>().ok().filter(|v| v.is_finite())
        };
        // The name can have spaces, so it ends where the direction begins.
        let begins = text.match_indices(" AZ").map(|(at, _)| at).find(|at| {
            let word = text[*at..].split_whitespace().next();
            word.is_some_and(|w| value(w, "AZ").is_some())
        })?;
        let (name, rest) = text.split_at(begins);
        let satellite = match self {
            Self::Nova => name.trim().to_string(),
            Self::Orbitron => {
                let name = name.trim().strip_prefix("SN")?;
                name.trim_matches('"').replace('_', " ").trim().to_string()
            }
        };
        let find = |name| rest.split_whitespace().find_map(|w| value(w, name));
        let frequency = |name| find(name).filter(|f| *f > 0.0);
        let sighting = Sighting {
            satellite,
            azimuth: find("AZ")?,
            elevation: find("EL")?,
            downlink: frequency("DN"),
            uplink: frequency("UP"),
        };
        let sane = !sighting.satellite.is_empty()
            && (0.0..=360.0).contains(&sighting.azimuth)
            && (-90.0..=90.0).contains(&sighting.elevation);
        sane.then_some(sighting)
    }
}

type Latest = Arc<Mutex<Option<(Instant, Sighting)>>>;

/// Hears from another program until it is dropped. The program may be started before or after.
pub struct Listener {
    latest: Latest,
    stop: Arc<AtomicBool>,
}

impl Listener {
    /// Fails on every system but Windows, because no other one has DDE.
    pub fn start(tracker: Tracker) -> Result<Self, String> {
        let listener = Self {
            latest: Latest::default(),
            stop: Arc::default(),
        };
        #[cfg(windows)]
        {
            let (latest, stop) = (listener.latest.clone(), listener.stop.clone());
            let (tell, told) = std::sync::mpsc::channel();
            std::thread::spawn(move || windows::run(tracker, &latest, &stop, &tell));
            match told.recv() {
                Ok(true) => Ok(listener),
                _ => Err("Windows does not allow to hear from other programs with DDE".into()),
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (tracker, listener);
            Err("Only Windows can hear from other programs with DDE".into())
        }
    }

    /// Where the satellite is now. `None` if the program is not there, follows nothing or has fallen silent.
    pub fn sight(&self) -> Option<Sighting> {
        let latest = self.latest.lock().unwrap_or_else(|e| e.into_inner());
        let (time, sighting) = latest.as_ref()?;
        (time.elapsed() < OLD).then(|| sighting.clone())
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        // The thread is not waited for: a program that hangs can hold it for a while.
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[cfg(windows)]
mod windows {
    use std::cell::{Cell, RefCell};
    use std::ptr::{null, null_mut};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::Sender;
    use std::time::{Duration, Instant};

    use windows_sys::Win32::System::DataExchange::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, TranslateMessage,
    };

    use super::{Latest, Tracker};

    /// The kind of text that every program has.
    const TEXT: u32 = 1;
    /// Time between two looks whether the program is there.
    const AGAIN: Duration = Duration::from_secs(2);
    /// After this long without news it is asked.
    const SILENT: Duration = Duration::from_secs(1);
    /// After so many questions without an answer it is connected again.
    const TRIES: u32 = 5;
    /// How long an answer may take, in milliseconds.
    const PATIENCE: u32 = 1000;

    thread_local! {
        /// What has come by itself. Windows calls back in the thread that asked for it.
        static NEWS: RefCell<Option<String>> = const { RefCell::new(None) };
        static ENDED: Cell<bool> = const { Cell::new(false) };
    }

    fn text(data: HDDEDATA) -> String {
        let mut bytes = [0u8; 1024];
        // SAFETY: The handle is valid where this is called, and no more bytes are written than there are.
        let count = unsafe { DdeGetData(data, bytes.as_mut_ptr(), bytes.len() as u32, 0) };
        let bytes = &bytes[..bytes.len().min(count as usize)];
        let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
        String::from_utf8_lossy(&bytes[..end]).into_owned()
    }

    unsafe extern "system" fn called(
        kind: u32,
        _format: u32,
        _conversation: HCONV,
        _topic: HSZ,
        _item: HSZ,
        data: HDDEDATA,
        _: usize,
        _: usize,
    ) -> HDDEDATA {
        match kind {
            XTYP_ADVDATA => {
                if !data.is_null() {
                    NEWS.set(Some(text(data)));
                }
                DDE_FACK as usize as HDDEDATA
            }
            XTYP_DISCONNECT => {
                ENDED.set(true);
                null_mut()
            }
            _ => null_mut(),
        }
    }

    /// The use of DDE by this thread, and the names of a conversation.
    struct Dde {
        id: u32,
        names: [HSZ; 3],
    }

    impl Dde {
        fn new(tracker: Tracker) -> Option<Self> {
            let mut id = 0;
            // SAFETY: The callback has the right form and lives as long as the program.
            let failed = unsafe {
                DdeInitializeW(
                    &mut id,
                    Some(called),
                    APPCMD_CLIENTONLY | CBF_SKIP_REGISTRATIONS | CBF_SKIP_UNREGISTRATIONS,
                    0,
                )
            };
            if failed != DMLERR_NO_ERROR {
                return None;
            }
            let names = tracker.conversation().map(|name| {
                let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
                // SAFETY: The name ends with a zero.
                unsafe { DdeCreateStringHandleW(id, wide.as_ptr(), CP_WINUNICODE) }
            });
            Some(Self { id, names })
        }

        fn connect(&self) -> HCONV {
            let [program, topic, _] = self.names;
            // SAFETY: The names belong to this use of DDE. Without a context the usual one is taken.
            unsafe { DdeConnect(self.id, program, topic, null()) }
        }

        /// Asks for something about the item. The answer to a request has to be freed.
        fn ask(&self, conversation: HCONV, kind: u32, send: &[u8]) -> HDDEDATA {
            let data = match send.is_empty() {
                true => null(),
                false => send.as_ptr(),
            };
            // SAFETY: The data lives longer than the call, which copies it, and the conversation belongs to this thread.
            unsafe {
                DdeClientTransaction(
                    data,
                    send.len() as u32,
                    conversation,
                    self.names[2],
                    TEXT,
                    kind,
                    PATIENCE,
                    null_mut(),
                )
            }
        }

        /// Whether the last thing failed because the other side is not there any more.
        fn is_alone(&self) -> bool {
            // SAFETY: Only looks at this use of DDE.
            unsafe { DdeGetLastError(self.id) == DMLERR_NO_CONV_ESTABLISHED }
        }

        fn request(&self, conversation: HCONV) -> Option<String> {
            let data = self.ask(conversation, XTYP_REQUEST, &[]);
            if data.is_null() {
                return None;
            }
            let said = text(data);
            // SAFETY: It came from a request, so it belongs to this side.
            unsafe { DdeFreeDataHandle(data) };
            Some(said)
        }
    }

    impl Drop for Dde {
        fn drop(&mut self) {
            // SAFETY: Both belong to this thread. This also ends its conversations.
            unsafe {
                for name in self.names {
                    DdeFreeStringHandle(self.id, name);
                }
                DdeUninitialize(self.id);
            }
        }
    }

    /// DDE comes as messages to windows, which somebody has to hand on.
    fn hand_on() {
        // SAFETY: The message is filled in before it is used.
        unsafe {
            let mut message: MSG = std::mem::zeroed();
            while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }

    pub fn run(tracker: Tracker, latest: &Latest, stop: &AtomicBool, tell: &Sender<bool>) {
        while !stop.load(Ordering::Relaxed) {
            let dde = Dde::new(tracker);
            let _ = tell.send(dde.is_some());
            let Some(dde) = dde else { return };
            // Everything begins anew after a conversation, or a dead one could be in the way of the next.
            converse(&dde, tracker, latest, stop);
        }
    }

    /// Waits for the program and hears what it says, until one of them ends.
    fn converse(dde: &Dde, tracker: Tracker, latest: &Latest, stop: &AtomicBool) {
        let keep = |sighting| {
            *latest.lock().unwrap_or_else(|e| e.into_inner()) = sighting;
        };
        let mut conversation: HCONV = null_mut();
        let mut next = Instant::now();
        let mut failed = 0;
        ENDED.set(false);
        NEWS.set(None);
        while !stop.load(Ordering::Relaxed) {
            hand_on();
            if ENDED.get() {
                return keep(None);
            }
            let mut news = NEWS.take();
            if news.is_none() && Instant::now() >= next {
                if conversation.is_null() {
                    next = Instant::now() + AGAIN;
                    conversation = dde.connect();
                    if !conversation.is_null() {
                        if tracker == Tracker::Nova {
                            dde.ask(conversation, XTYP_POKE, b"TUNE ON\0");
                        }
                        // From now on it tells by itself whenever something changes.
                        dde.ask(conversation, XTYP_ADVSTART, &[]);
                    }
                }
                if !conversation.is_null() {
                    next = Instant::now() + SILENT;
                    news = dde.request(conversation);
                    if news.is_some() {
                        failed = 0;
                    } else if dde.is_alone() {
                        // Not every program says goodbye.
                        return keep(None);
                    } else {
                        failed += 1;
                        if failed >= TRIES {
                            return;
                        }
                    }
                }
            }
            if let Some(news) = news {
                (next, failed) = (Instant::now() + SILENT, 0);
                keep(tracker.read(&news).map(|s| (Instant::now(), s)));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn understands_nova() {
        let said = Tracker::Nova.read("Mir AZ:116.4 EL:-21.0 RR:-1.4396996895 AH:N\0rest");
        let mir = Sighting {
            satellite: "Mir".into(),
            azimuth: 116.4,
            elevation: -21.0,
            downlink: None,
            uplink: None,
        };
        assert_eq!(said, Some(mir.clone()));
        // An older version does not tell about the horizon, and a name can have spaces.
        let said = Tracker::Nova.read("AO 7 AZ:0.0 EL:90.0 RR:0.1").unwrap();
        assert_eq!((said.satellite.as_str(), said.elevation), ("AO 7", 90.0));
    }

    #[test]
    fn understands_orbitron() {
        let said = Tracker::Orbitron
            .read("SNISS_ZARYA AZ182.1 EL36.3 DN145800000 UP145990000 UMFM-N\r\n")
            .unwrap();
        assert_eq!(said.satellite, "ISS ZARYA");
        assert_eq!((said.azimuth, said.elevation), (182.1, 36.3));
        assert_eq!(said.downlink, Some(145_800_000.0));
        assert_eq!(said.uplink, Some(145_990_000.0));
        let said = Tracker::Orbitron
            .read("SN\"ISS ZARYA\" AZ180.3 EL-10.1 DN0 UP0 AOS\"HST\"")
            .unwrap();
        assert_eq!(
            (said.satellite.as_str(), said.elevation),
            ("ISS ZARYA", -10.1)
        );
        assert_eq!((said.downlink, said.uplink), (None, None));
    }

    #[test]
    fn takes_nothing_else_for_a_satellite() {
        let wrong = [
            "",
            "\0",
            "AOS\"HST\"",
            "SNISS",
            "SNISS AZ10.0",
            "SNISS AZ10.0 EL",
            "SNISS AZnan EL1.0",
            "SNISS AZ400.0 EL1.0",
            "SNISS AZ10.0 EL91",
            "SN AZ10.0 EL1.0",
            "ISS AZ:inf EL:1.0",
            "ISS AZ:10.0 EL:-91.0",
            "ü AZ: EL:",
            " AZ:1 EL:1",
        ];
        for text in wrong {
            for tracker in Tracker::ALL {
                assert_eq!(tracker.read(text), None, "{text}");
            }
        }
    }

    #[test]
    #[cfg(not(windows))]
    fn says_that_only_windows_can_do_it() {
        for tracker in Tracker::ALL {
            let error = Listener::start(tracker).err().unwrap();
            assert!(error.contains("Windows"));
        }
    }
}
