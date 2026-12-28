// SPDX-License-Identifier: MPL-2.0

//! Whether a download was signed with the key of the project.
//!
//! Each kind of computer has a list with the checksums of its downloads, signed by `ssh-keygen -Y sign` when they are
//! published, see `docs/updates.md`. So whoever gets into the account on GitHub, or between it and the app, still cannot
//! make the app install something else.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ring::digest::{SHA256, SHA512, digest};
use ring::signature::{ED25519, UnparsedPublicKey};

/// End of the name of the list with the checksums.
pub const ENDING: &str = "-signed.txt";
/// What the signatures are for, so that one made with the same key for something else is of no use.
const PURPOSE: &[u8] = b"perfect-sdr-update";
const KIND: &[u8] = b"ssh-ed25519";
const BEGIN: &str = "-----BEGIN SSH SIGNATURE-----";
const END: &str = "-----END SSH SIGNATURE-----";
const MAGIC: &[u8] = b"SSHSIG";

/// The keys the app trusts. More than one while an old key is replaced.
pub struct Signers(Vec<Vec<u8>>);

impl Signers {
    /// Those that came with this version of the app.
    pub fn known() -> Self {
        Self::parse(include_str!("../../../apps/desktop/assets/update-signers"))
    }

    #[cfg(test)]
    pub fn none() -> Self {
        Self(Vec::new())
    }

    fn parse(text: &str) -> Self {
        let lines = text.lines().filter(|line| !line.starts_with('#'));
        let key = |line: &str| {
            let mut words = line.split_whitespace();
            words.find(|w| w.as_bytes() == KIND)?;
            let blob = STANDARD.decode(words.next()?).ok()?;
            public(&blob).map(<[u8]>::to_vec)
        };
        Self(lines.filter_map(key).collect())
    }

    /// Without a key there is nothing to compare with, and only the checksum of GitHub counts.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The checksum of a download of this version, from a list that one of them has signed.
    pub fn sum(&self, list: &str, version: &str, download: &str) -> Result<String, &'static str> {
        const WRONG: &str = "the download is not signed by the project";
        let at = list.find(BEGIN).ok_or(WRONG)?;
        let (text, signature) = list.split_at(at);
        if !self
            .have_signed(text.as_bytes(), signature)
            .unwrap_or(false)
        {
            return Err(WRONG);
        }
        let mut lines = text.lines();
        // An old list, which is signed too, must not pass for that of a new version.
        if lines.next() != Some(&format!("perfect-sdr v{version}")) {
            return Err("the signature is for another version");
        }
        lines
            .filter_map(|line| line.split_once("  "))
            .find(|(_, name)| *name == download)
            .map(|(sum, _)| sum.to_string())
            .ok_or("the signature is for other downloads")
    }

    /// The form is described in PROTOCOL.sshsig of OpenSSH. Nothing if it has another one.
    fn have_signed(&self, text: &[u8], signature: &str) -> Option<bool> {
        let inside = signature.strip_prefix(BEGIN)?.split_once(END)?.0;
        let inside: String = inside.split_whitespace().collect();
        let blob = STANDARD.decode(inside).ok()?;
        let mut rest = blob
            .strip_prefix(MAGIC)?
            .strip_prefix(&1u32.to_be_bytes())?;
        let key = public(part(&mut rest)?)?;
        let purpose = part(&mut rest)?;
        let reserved = part(&mut rest)?;
        let sum = part(&mut rest)?;
        let mut signed = part(&mut rest)?;
        if purpose != PURPOSE || !self.0.iter().any(|k| k == key) || part(&mut signed)? != KIND {
            return Some(false);
        }
        let hash = digest(
            match sum {
                b"sha512" => &SHA512,
                b"sha256" => &SHA256,
                _ => return None,
            },
            text,
        );
        let mut message = MAGIC.to_vec();
        for part in [purpose, reserved, sum, hash.as_ref()] {
            put(&mut message, part);
        }
        let key = UnparsedPublicKey::new(&ED25519, key);
        Some(key.verify(&message, part(&mut signed)?).is_ok())
    }
}

/// Takes the next text, which has its length in front.
fn part<'a>(rest: &mut &'a [u8]) -> Option<&'a [u8]> {
    let (length, after) = rest.split_first_chunk::<4>()?;
    let (part, after) = after.split_at_checked(u32::from_be_bytes(*length) as usize)?;
    *rest = after;
    Some(part)
}

fn put(to: &mut Vec<u8>, part: &[u8]) {
    to.extend((part.len() as u32).to_be_bytes());
    to.extend(part);
}

/// The key itself, out of the form in which SSH writes it.
fn public(mut blob: &[u8]) -> Option<&[u8]> {
    (part(&mut blob)? == KIND).then_some(())?;
    part(&mut blob).filter(|key| key.len() == 32)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    /// Made with ssh-keygen and a key that was thrown away.
    const SIGNER: &str = r#"perfect-sdr namespaces="perfect-sdr-update" ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIKtPctLMY+ii0E5gTPZIB7rkmuu+zCTa3vkxjaJdiHU5"#;
    const LIST: &str = "perfect-sdr v1.2.3\n\
9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08  a.zip\n\
-----BEGIN SSH SIGNATURE-----\n\
U1NIU0lHAAAAAQAAADMAAAALc3NoLWVkMjU1MTkAAAAgq09y0sxj6KLQTmBM9kgHuuSa67\n\
7MJNre+TGNol2IdTkAAAAScGVyZmVjdC1zZHItdXBkYXRlAAAAAAAAAAZzaGE1MTIAAABT\n\
AAAAC3NzaC1lZDI1NTE5AAAAQCepVX6vfDgWrkj3LBE9pSfO0SW4oWMMf2plCXecOLhj4M\n\
tlca58rJhvtrztrDMjCKADx6tDkBJAN3LJwzPUTwA=\n\
-----END SSH SIGNATURE-----\n\
";
    const SUM: &str = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";

    /// A key for tests, and lists it has signed for this purpose.
    pub struct Signer(Ed25519KeyPair);

    impl Signer {
        pub fn new() -> Self {
            Self(Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap())
        }

        fn key(&self) -> Vec<u8> {
            let mut key = Vec::new();
            put(&mut key, KIND);
            put(&mut key, self.0.public_key().as_ref());
            key
        }

        pub fn signers(&self) -> Signers {
            Signers::parse(&format!("me ssh-ed25519 {}", STANDARD.encode(self.key())))
        }

        pub fn sign(&self, text: &str, purpose: &[u8]) -> String {
            let hash = digest(&SHA512, text.as_bytes());
            let mut message = MAGIC.to_vec();
            for part in [purpose, b"", b"sha512", hash.as_ref()] {
                put(&mut message, part);
            }
            let mut signature = Vec::new();
            put(&mut signature, KIND);
            put(&mut signature, self.0.sign(&message).as_ref());
            let mut blob = MAGIC.to_vec();
            blob.extend(1u32.to_be_bytes());
            for part in [&self.key()[..], purpose, b"", b"sha512", &signature] {
                put(&mut blob, part);
            }
            format!("{text}{BEGIN}\n{}\n{END}\n", STANDARD.encode(blob))
        }

        pub fn list(&self, version: &str, name: &str, sum: &str) -> String {
            let text = format!("perfect-sdr v{version}\n{sum}  {name}\n");
            self.sign(&text, PURPOSE)
        }
    }

    #[test]
    fn reads_what_ssh_keygen_writes() {
        let signers = Signers::parse(&format!("# A comment\n{SIGNER}\n"));
        assert!(!signers.is_empty());
        let sum = signers.sum(LIST, "1.2.3", "a.zip");
        assert_eq!(sum.as_deref(), Ok(SUM));
        assert!(signers.sum(LIST, "1.2.4", "a.zip").is_err());
        assert!(signers.sum(LIST, "1.2.3", "b.zip").is_err());
        // Another key.
        assert!(Signer::new().signers().sum(LIST, "1.2.3", "a.zip").is_err());
    }

    #[test]
    fn a_changed_list_is_not_signed() {
        let signer = Signer::new();
        let signers = signer.signers();
        let good = signer.list("1.2.3", "a.zip", SUM);
        let sum = |list: &str| signers.sum(list, "1.2.3", "a.zip");
        assert_eq!(sum(&good).as_deref(), Ok(SUM));
        for bad in [
            good.replace("9f86", "9f87"),
            good.replace("perfect-sdr v", "perfect-sdr  v"),
            format!("{SUM}  a.zip\n{good}"),
            good.split(BEGIN).next().unwrap().to_string(),
            good.replace(END, ""),
            signer.sign(&format!("perfect-sdr v1.2.3\n{SUM}  a.zip\n"), b"file"),
            String::new(),
        ] {
            assert!(sum(&bad).is_err(), "{bad}");
        }
        assert!(Signers::parse("").sum(&good, "1.2.3", "a.zip").is_err());
    }

    /// A damaged line in the file would switch the check off.
    #[test]
    fn every_line_of_the_file_is_a_key() {
        let text = include_str!("../../../apps/desktop/assets/update-signers");
        let lines = text
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty());
        assert_eq!(lines.count(), Signers::known().0.len());
    }
}
