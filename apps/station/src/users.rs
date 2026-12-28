// SPDX-License-Identifier: MPL-2.0

//! Whom the owner lets in, and what each of them may do. A change counts at once, also for those who are connected.

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use perfect_sdr_remote::{Rights, Tag, User};
use serde_json::{Value, json};

use crate::lock;

const MOST: usize = 100;
const GONE: &str = "This person has no access any more";

#[derive(Default)]
pub struct Users {
    path: Option<PathBuf>,
    all: Mutex<Vec<User>>,
    changes: AtomicU64,
}

impl Users {
    pub fn load(path: Option<PathBuf>) -> Self {
        let text = path.as_ref().and_then(|p| std::fs::read(p).ok());
        let read = text.map(|t| serde_json::from_slice::<Value>(&t));
        let all = match (&path, read) {
            (Some(path), Some(Err(e))) => {
                log::warn!("{}: {e}. Nobody but the owner gets in", path.display());
                Vec::new()
            }
            (_, Some(Ok(value))) => {
                let all = value.as_array().into_iter().flatten();
                all.filter_map(User::read).collect()
            }
            _ => Vec::new(),
        };
        Self {
            path,
            all: Mutex::new(all),
            changes: AtomicU64::new(0),
        }
    }

    pub fn find(&self, tag: &Tag) -> Option<User> {
        lock(&self.all).iter().find(|u| u.tag() == *tag).cloned()
    }

    /// Counts up with every change.
    pub fn changes(&self) -> u64 {
        self.changes.load(Ordering::Relaxed)
    }

    /// What this person may do now. An empty name is the owner, `None` nobody any more.
    pub fn rights(&self, name: &str) -> Option<Rights> {
        if name.is_empty() {
            return Some(Rights::default());
        }
        let all = lock(&self.all);
        all.iter().find(|u| u.name == name).map(|u| u.rights)
    }

    /// Only for the owner, because of the codes.
    pub fn json(&self) -> Value {
        let all = lock(&self.all);
        let told = all
            .iter()
            .map(|u| json!({"name": u.name, "code": u.code(), "rights": u.rights.json()}));
        told.collect()
    }

    /// Changes the list, but only if it could be saved.
    fn change<T>(
        &self,
        run: impl FnOnce(&mut Vec<User>) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut all = lock(&self.all);
        let mut new = all.clone();
        let done = run(&mut new)?;
        if let Some(path) = &self.path {
            let text = Value::from_iter(new.iter().map(User::json)).to_string();
            save(path, &text).map_err(|e| format!("The station cannot save it: {e}"))?;
        }
        *all = new;
        self.changes.fetch_add(1, Ordering::Relaxed);
        Ok(done)
    }

    /// Returns the code of the new one.
    pub fn add(&self, name: &str, rights: Rights) -> Result<String, String> {
        let user = User::new(name, rights)?;
        self.change(|all| {
            if all.iter().any(|u| u.tag() == user.tag()) {
                return Err("Somebody with this name has access already".into());
            }
            if all.len() >= MOST {
                return Err("The station has too many people already".into());
            }
            log::info!("{} has access now", user.name);
            let code = user.code();
            all.push(user);
            Ok(code)
        })
    }

    pub fn allow(&self, name: &str, rights: Rights) -> Result<(), String> {
        self.change(|all| {
            let user = all.iter_mut().find(|u| u.name == name).ok_or(GONE)?;
            user.rights = rights;
            Ok(())
        })
    }

    pub fn remove(&self, name: &str) -> Result<(), String> {
        self.change(|all| {
            let place = all.iter().position(|u| u.name == name).ok_or(GONE)?;
            all.remove(place);
            log::info!("{name} has no access any more");
            Ok(())
        })
    }
}

/// Only the user of the station may read the passwords, and the file is never there with only a part of its content.
fn save(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let new = path.with_extension("new");
    let _ = std::fs::remove_file(&new);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&new)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    std::fs::rename(&new, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_who_may_what() {
        let path = std::env::temp_dir().join(format!("psdr-users-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let users = Users::load(Some(path.clone()));
        let listens = Rights::read(&Value::Null);
        let code = users.add("Anna", listens).unwrap();
        assert!(users.add("anna", listens).is_err());
        users.add("Bob", Rights::default()).unwrap();
        users
            .allow(
                "Anna",
                Rights {
                    records: true,
                    ..listens
                },
            )
            .unwrap();
        users.remove("Bob").unwrap();
        assert!(users.remove("Bob").is_err());
        assert_eq!(users.changes(), 4);

        let again = Users::load(Some(path.clone()));
        assert_eq!(again.json()[0]["code"], code);
        assert!(again.rights("Anna").unwrap().records);
        assert_eq!(again.rights("Bob"), None);
        assert_eq!(again.rights(""), Some(Rights::default()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = path.metadata().unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        std::fs::remove_file(&path).unwrap();
    }
}
