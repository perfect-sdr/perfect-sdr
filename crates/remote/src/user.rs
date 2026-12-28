// SPDX-License-Identifier: MPL-2.0

//! People whom the owner of a station lets in, each with a code of their own and with less rights.
//!
//! The code stands where the password of the owner would: a name, a slash and a password, such as
//! `Anna/xxxx-xxxx-xxxx-xxxx`. So there is one thing to pass on and to type. The station has to know whose password it is before
//! the exchange, so the app says a fingerprint of the name first.

use ring::digest;
use serde_json::{Value, json};

use crate::secret::{is_new_password, new_password};

/// How the name is told at the door.
pub type Tag = [u8; 8];

const LONGEST_NAME: usize = 40;

/// What somebody may do at a station. Listening, and tuning inside the band that is received, is always possible.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rights {
    /// Move the band and choose how the radio receives.
    pub tunes: bool,
    /// Plan recordings, and play and delete them.
    pub records: bool,
    /// Transmit, once a person at the station has switched that on for its start.
    pub transmits: bool,
}

/// The owner, and every station from before there were rights.
impl Default for Rights {
    fn default() -> Self {
        Self {
            tunes: true,
            records: true,
            transmits: true,
        }
    }
}

impl Rights {
    pub fn json(self) -> Value {
        json!({"tunes": self.tunes, "records": self.records, "transmits": self.transmits})
    }

    /// What is not said is not allowed.
    pub fn read(v: &Value) -> Self {
        let has = |key: &str| v[key].as_bool().unwrap_or(false);
        Self {
            tunes: has("tunes"),
            records: has("records"),
            transmits: has("transmits"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct User {
    pub name: String,
    pub password: String,
    pub rights: Rights,
}

impl User {
    /// Somebody new, with a password of the station.
    pub fn new(name: &str, rights: Rights) -> Result<Self, String> {
        let name = name.trim();
        let is_odd = |c: char| c == '/' || c.is_control();
        match name.chars().count() {
            0 => Err("Type a name first".into()),
            n if n > LONGEST_NAME || name.contains(is_odd) => {
                Err("Take a shorter name, without a slash".into())
            }
            _ => Ok(Self {
                name: name.into(),
                password: new_password(),
                rights,
            }),
        }
    }

    /// What this person types in the app instead of a password.
    pub fn code(&self) -> String {
        format!("{}/{}", self.name, self.password)
    }

    pub fn tag(&self) -> Tag {
        tag(&self.name)
    }

    pub fn json(&self) -> Value {
        json!({"name": self.name, "password": self.password, "rights": self.rights.json()})
    }

    pub fn read(v: &Value) -> Option<Self> {
        Some(Self {
            // Without a name it would be the owner.
            name: v["name"].as_str().filter(|n| !n.is_empty())?.into(),
            password: v["password"].as_str()?.into(),
            rights: Rights::read(&v["rights"]),
        })
    }
}

/// Big and small letters are the same, because names are typed on phones.
fn tag(name: &str) -> Tag {
    let name = format!("perfect-sdr user {}", name.trim().to_lowercase());
    let sum = digest::digest(&digest::SHA256, name.as_bytes());
    let mut tag = Tag::default();
    tag.copy_from_slice(&sum.as_ref()[..8]);
    tag
}

/// Takes a code apart. Passwords of owners may have a slash too, so only what a station has made counts as a code.
pub fn divide_code(text: &str) -> (Option<Tag>, &str) {
    let parts = text.trim().rsplit_once('/');
    match parts.filter(|(name, password)| !name.trim().is_empty() && is_new_password(password)) {
        Some((name, password)) => (Some(tag(name)), password),
        None => (None, text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_is_a_name_and_a_password() {
        let anna = User::new(" Anna ", Rights::default()).unwrap();
        let code = anna.code();
        assert!(code.starts_with("Anna/"));
        let typed = format!(" {}", code.replace("Anna", "anna"));
        assert_eq!(
            divide_code(&typed),
            (Some(anna.tag()), anna.password.as_str())
        );
        assert_ne!(anna.tag(), User::new("Bob", anna.rights).unwrap().tag());
        assert_eq!(User::read(&anna.json()), Some(anna));
        // Passwords that somebody has made up.
        for own in ["my/pass/word", "abcd-efgh-ijkm-npqr", "a/abcd-efgh"] {
            assert_eq!(divide_code(own), (None, own));
        }
        for name in ["", " ", "a/b", &"a".repeat(41)] {
            assert!(User::new(name, Rights::default()).is_err());
        }
    }

    #[test]
    fn nothing_is_allowed_by_mistake() {
        let none = Rights::read(&json!({"tunes": "yes"}));
        assert!(!none.tunes && !none.records && !none.transmits);
        assert_eq!(Rights::read(&Rights::default().json()), Rights::default());
    }
}
