// SPDX-License-Identifier: MPL-2.0

//! A key that everybody knows, for tests here and in the app.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ring::digest::{SHA512, digest};
use ring::signature::{Ed25519KeyPair, KeyPair};

use crate::signature::{BEGIN, END, KIND, MAGIC, PURPOSE, Signers, put};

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
