// SPDX-License-Identifier: MPL-2.0

//! A certificate for the name of the public page from Let's Encrypt, so that browsers show it as encrypted. It is fetched and
//! renewed by itself, with the protocol ACME (RFC 8555).
//!
//! That the name is the owner's is proven with a word under the name where the service of the name can do that. Otherwise the page itself
//! shows it, and port 80 of the router has to lead to the page for that.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::prelude::{BASE64_STANDARD, BASE64_URL_SAFE_NO_PAD as URL};
use ring::digest::{SHA256, digest};
use ring::rand::SystemRandom;
use ring::signature::{
    ECDSA_P256_SHA256_ASN1_SIGNING, ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair,
};
use rustls::ServerConfig;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use serde_json::{Value, json};
use ureq::Agent;

use super::domain::Domain;
use crate::{lock, save};

const DIRECTORY: &str = "https://acme-v02.api.letsencrypt.org/directory";
/// The certificate office allows only a few mistakes in an hour.
const LATER: Duration = Duration::from_secs(3 * 3600);
/// Between two questions whether something is done.
const TURN: Duration = Duration::from_secs(3);
const LONGEST: Duration = Duration::from_secs(180);
/// So long a new word under a name needs to be seen everywhere.
const SPREADS: Duration = Duration::from_secs(90);

fn now() -> f64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.unwrap_or_default().as_secs_f64()
}

struct Held {
    name: String,
    /// In seconds since 1970.
    from: f64,
    until: f64,
    config: Arc<ServerConfig>,
}

#[derive(Default)]
struct State {
    held: Option<Held>,
    problem: Option<String>,
    failed: Option<Instant>,
}

pub struct Certificate {
    path: Option<PathBuf>,
    directory: String,
    /// How long it waits for a word under the name.
    spreads: Duration,
    state: Mutex<State>,
    /// What the page shows to the certificate office.
    proofs: Mutex<HashMap<String, String>>,
}

impl Certificate {
    /// `path` is the file with the keys and the certificate.
    pub fn new(path: Option<PathBuf>) -> Self {
        let new = Self {
            path,
            directory: DIRECTORY.into(),
            spreads: SPREADS,
            state: Mutex::default(),
            proofs: Mutex::default(),
        };
        let file = new.file();
        if file["chain"].is_string() {
            match held(&file) {
                Ok(held) => lock(&new.state).held = Some(held),
                Err(e) => log::warn!("The certificate of the public page: {e}"),
            }
        }
        new
    }

    fn file(&self) -> Value {
        let text = self.path.as_ref().and_then(|p| std::fs::read(p).ok());
        let value = text.and_then(|t| serde_json::from_slice(&t).ok());
        value.unwrap_or_else(|| json!({}))
    }

    pub fn is_there(&self) -> bool {
        self.config().is_some()
    }

    /// For new connections. `None` while there is no certificate, or an old one.
    pub fn config(&self) -> Option<Arc<ServerConfig>> {
        let state = lock(&self.state);
        let held = state.held.as_ref().filter(|h| h.until > now())?;
        Some(held.config.clone())
    }

    /// What the page answers when the certificate office asks for this.
    pub fn proof(&self, token: &str) -> Option<String> {
        lock(&self.proofs).get(token).cloned()
    }

    pub fn json(&self) -> Value {
        let state = lock(&self.state);
        json!({
            "until": state.held.as_ref().map(|h| h.until),
            "problem": state.problem,
        })
    }

    /// Fetches one if there is none, if it belongs to another name, or when two thirds of its time are over.
    pub fn look(&self, domain: &Domain, agent: &Agent, stop: &AtomicBool) {
        {
            let mut state = lock(&self.state);
            if state.held.as_ref().is_some_and(|h| h.name != domain.name) {
                state.held = None;
            }
            let is_fresh = |h: &Held| now() < h.from + (h.until - h.from) * 2.0 / 3.0;
            if state.held.as_ref().is_some_and(is_fresh)
                || state.failed.is_some_and(|f| f.elapsed() < LATER)
            {
                return;
            }
        }
        let fetched = self.fetch(domain, agent, stop);
        lock(&self.proofs).clear();
        let mut state = lock(&self.state);
        match fetched {
            Ok(held) => {
                log::info!("The public page has a new certificate");
                *state = State {
                    held: Some(held),
                    ..Default::default()
                };
            }
            Err(_) if stop.load(Ordering::Relaxed) => {}
            Err(why) => {
                log::warn!("No certificate for {}: {why}", domain.name);
                state.problem = Some(why);
                state.failed = Some(Instant::now());
            }
        }
    }

    fn fetch(&self, domain: &Domain, agent: &Agent, stop: &AtomicBool) -> Result<Held, String> {
        let mut file = self.file();
        let known = file["account"].as_str().map(|k| BASE64_STANDARD.decode(k));
        let account = match known {
            Some(Ok(key)) => key,
            _ => new_key()?,
        };
        let mut office = Office::open(agent, &self.directory, &account)?;
        file["account"] = json!(BASE64_STANDARD.encode(&account));
        self.keep(&file)?;

        let order = json!({"identifiers": [{"type": "dns", "value": domain.name}]});
        let new = office.place("newOrder")?;
        let (order, at) = office.ask(&new, Some(&order))?;
        let at = at.ok_or("The certificate office gave no order")?;
        let wait = |time: Duration| -> Result<(), String> {
            let since = Instant::now();
            while since.elapsed() < time {
                if stop.load(Ordering::Relaxed) {
                    return Err("The station ends".into());
                }
                std::thread::sleep(Duration::from_millis(100).min(time));
            }
            Ok(())
        };
        let proofs = order["authorizations"].as_array().cloned();
        for proof in proofs.unwrap_or_default() {
            let proof = proof.as_str().unwrap_or_default();
            let (told, _) = office.ask(proof, None)?;
            if told["status"] == "valid" {
                continue;
            }
            let by_name = domain.service.proves();
            let kind = if by_name { "dns-01" } else { "http-01" };
            let ways = told["challenges"].as_array().cloned().unwrap_or_default();
            let way = ways.iter().find(|c| c["type"] == kind);
            let way = way.ok_or("The certificate office does not offer this way")?;
            let token = way["token"].as_str().unwrap_or_default().to_string();
            let word = format!("{token}.{}", office.thumbprint());
            if by_name {
                let sum = digest(&SHA256, word.as_bytes());
                domain.prove(agent, &URL.encode(sum))?;
                wait(self.spreads)?;
            } else {
                lock(&self.proofs).insert(token, word);
            }
            office.ask(way["url"].as_str().unwrap_or_default(), Some(&json!({})))?;
            let since = Instant::now();
            loop {
                let (told, _) = office.ask(proof, None)?;
                match told["status"].as_str() {
                    Some("valid") => break,
                    Some("pending" | "processing") if since.elapsed() < LONGEST => {
                        wait(TURN.min(self.spreads))?;
                    }
                    _ => {
                        let ways = told["challenges"].as_array().cloned().unwrap_or_default();
                        let mut why = ways.iter().filter_map(|c| c["error"]["detail"].as_str());
                        let why = why.next().unwrap_or("it took too long");
                        return Err(format!(
                            "The certificate office could not check the name: {why}"
                        ));
                    }
                }
            }
        }
        // Its own key, so that nobody can use the account with what is on the page.
        let key = new_key()?;
        let request = json!({"csr": URL.encode(request(&domain.name, &key)?)});
        office.ask(
            order["finalize"].as_str().unwrap_or_default(),
            Some(&request),
        )?;
        let since = Instant::now();
        let place = loop {
            let (order, _) = office.ask(&at, None)?;
            if let (Some("valid"), Some(place)) =
                (order["status"].as_str(), order["certificate"].as_str())
            {
                break place.to_string();
            }
            if order["status"] == "invalid" || since.elapsed() > LONGEST {
                return Err("The certificate office did not make a certificate".into());
            }
            wait(TURN.min(self.spreads))?;
        };
        let chain = office.read(&place)?;
        file["name"] = json!(domain.name);
        file["key"] = json!(BASE64_STANDARD.encode(&key));
        file["chain"] = json!(chain);
        let held = held(&file)?;
        self.keep(&file)?;
        Ok(held)
    }

    fn keep(&self, file: &Value) -> Result<(), String> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        save(path, &file.to_string()).map_err(|e| format!("{}: {e}", path.display()))
    }
}

/// Reads what is in the file.
fn held(file: &Value) -> Result<Held, String> {
    let wrong = "The file with the certificate is damaged";
    let chain = file["chain"].as_str().ok_or(wrong)?;
    let parts = chain.split("-----BEGIN CERTIFICATE-----").skip(1);
    let chain: Option<Vec<Vec<u8>>> = parts
        .map(|p| {
            let text: String = p.split("-----END").next()?.split_whitespace().collect();
            BASE64_STANDARD.decode(text).ok()
        })
        .collect();
    let chain = chain.filter(|c| !c.is_empty()).ok_or(wrong)?;
    let (from, until) = der::times(&chain[0]).ok_or(wrong)?;
    let key = file["key"]
        .as_str()
        .and_then(|k| BASE64_STANDARD.decode(k).ok());
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.ok_or(wrong)?));
    // Deprecated because it has no keys that withstand a quantum computer, see `agent` in crates/orbit-data.
    #[expect(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_no_client_auth()
        .with_single_cert(chain.into_iter().map(CertificateDer::from).collect(), key)
        .map_err(|e| format!("{wrong}: {e}"))?;
    Ok(Held {
        name: file["name"].as_str().unwrap_or_default().into(),
        from,
        until,
        config: Arc::new(config),
    })
}

fn new_key() -> Result<Vec<u8>, String> {
    let key = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &SystemRandom::new());
    let key = key.map_err(|_| "A key could not be made")?;
    Ok(key.as_ref().to_vec())
}

fn signer(
    kind: &'static ring::signature::EcdsaSigningAlgorithm,
    key: &[u8],
) -> Result<EcdsaKeyPair, String> {
    let pair = EcdsaKeyPair::from_pkcs8(kind, key, &SystemRandom::new());
    pair.map_err(|_| "The key of the certificate is damaged".into())
}

/// The line to the certificate office. Everything said there is signed.
struct Office<'a> {
    agent: &'a Agent,
    places: Value,
    key: EcdsaKeyPair,
    account: Option<String>,
    nonce: Option<String>,
}

impl<'a> Office<'a> {
    fn open(agent: &'a Agent, directory: &str, key: &[u8]) -> Result<Self, String> {
        let away = |_| "The certificate office cannot be reached".to_string();
        let mut answer = agent.get(directory).call().map_err(away)?;
        let places = answer.body_mut().read_to_string().map_err(away)?;
        let places = serde_json::from_str(&places).unwrap_or_default();
        let mut office = Self {
            agent,
            places,
            key: signer(&ECDSA_P256_SHA256_FIXED_SIGNING, key)?,
            account: None,
            nonce: None,
        };
        // Gives the same account again for a known key.
        let place = office.place("newAccount")?;
        let (_, account) = office.ask(&place, Some(&json!({"termsOfServiceAgreed": true})))?;
        office.account = Some(account.ok_or("The certificate office gave no account")?);
        Ok(office)
    }

    fn place(&self, name: &str) -> Result<String, String> {
        let place = self.places[name].as_str();
        Ok(place
            .ok_or("The certificate office answers without sense")?
            .into())
    }

    /// The public key, with its parts in the order of the alphabet as the thumbprint needs it.
    fn jwk(&self) -> String {
        let point = &self.key.public_key().as_ref()[1..];
        let (x, y) = (URL.encode(&point[..32]), URL.encode(&point[32..]));
        format!(r#"{{"crv":"P-256","kty":"EC","x":"{x}","y":"{y}"}}"#)
    }

    fn thumbprint(&self) -> String {
        URL.encode(digest(&SHA256, self.jwk().as_bytes()))
    }

    /// Sends this, or only asks. Returns the answer and where what was made is.
    fn ask(&mut self, url: &str, with: Option<&Value>) -> Result<(Value, Option<String>), String> {
        let (text, place) = self.send(url, with)?;
        let value = match text.trim().is_empty() {
            true => Value::Null,
            false => serde_json::from_str(&text)
                .map_err(|_| "The certificate office answers without sense")?,
        };
        Ok((value, place))
    }

    fn read(&mut self, url: &str) -> Result<String, String> {
        Ok(self.send(url, None)?.0)
    }

    fn send(
        &mut self,
        url: &str,
        with: Option<&Value>,
    ) -> Result<(String, Option<String>), String> {
        let away = "The certificate office cannot be reached".to_string();
        let mut tries = 0;
        loop {
            tries += 1;
            let nonce = match self.nonce.take() {
                Some(nonce) => nonce,
                None => {
                    let answer = self.agent.head(&self.place("newNonce")?).call();
                    let answer = answer.map_err(|_| away.clone())?;
                    header(&answer, "replay-nonce").ok_or_else(|| away.clone())?
                }
            };
            let mut head = json!({"alg": "ES256", "nonce": nonce, "url": url});
            match &self.account {
                Some(account) => head["kid"] = json!(account),
                None => head["jwk"] = serde_json::from_str(&self.jwk()).unwrap_or_default(),
            }
            let head = URL.encode(head.to_string());
            let body = URL.encode(with.map(Value::to_string).unwrap_or_default());
            let signed = format!("{head}.{body}");
            let sign = self.key.sign(&SystemRandom::new(), signed.as_bytes());
            let sign = URL.encode(sign.map_err(|_| "Signing did not work")?);
            let message = json!({"protected": head, "payload": body, "signature": sign});
            // An error has words that help.
            let sent = self
                .agent
                .post(url)
                .config()
                .http_status_as_error(false)
                .build();
            let sent = sent.header("Content-Type", "application/jose+json");
            let mut answer = sent.send(message.to_string()).map_err(|_| away.clone())?;
            self.nonce = header(&answer, "replay-nonce");
            let place = header(&answer, "location");
            let is_good = answer.status().is_success();
            let text = answer.body_mut().read_to_string();
            let text = text.map_err(|_| away.clone())?;
            if is_good {
                return Ok((text, place));
            }
            let why: Value = serde_json::from_str(&text).unwrap_or_default();
            let kind = why["type"].as_str().unwrap_or_default();
            if kind.ends_with("badNonce") && tries < 4 {
                continue;
            }
            let why = why["detail"].as_str().unwrap_or("no reason given");
            return Err(format!("The certificate office says no: {why}"));
        }
    }
}

fn header<T>(answer: &ureq::http::Response<T>, name: &str) -> Option<String> {
    let value = answer.headers().get(name)?;
    value.to_str().ok().map(Into::into)
}

/// The request for a certificate (PKCS #10).
fn request(name: &str, key: &[u8]) -> Result<Vec<u8>, String> {
    let key = signer(&ECDSA_P256_SHA256_ASN1_SIGNING, key)?;
    let names = der::sequence(&[der::item(0x82, name.as_bytes())]);
    let names = der::sequence(&[der::oid(der::ALT_NAME), der::item(4, &names)]);
    let wishes = der::sequence(&[
        der::oid(der::EXTENSIONS),
        der::item(0x31, &der::sequence(&[names])),
    ]);
    let about = der::sequence(&[
        der::item(2, &[0]),
        der::sequence(&[]),
        der::public(key.public_key().as_ref()),
        der::item(0xa0, &wishes),
    ]);
    der::signed(about, &key)
}

/// The little of ASN.1 that a request needs.
mod der {
    use super::*;

    pub const ALT_NAME: &[u8] = &[0x55, 0x1d, 0x11];
    pub const EXTENSIONS: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x09, 0x0e];
    const EC_KEY: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01];
    const P256: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07];
    const ECDSA_SHA256: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x04, 0x03, 0x02];

    pub fn item(tag: u8, body: &[u8]) -> Vec<u8> {
        let mut out = vec![tag];
        match body.len() {
            short @ 0..128 => out.push(short as u8),
            middle @ 128..256 => out.extend([0x81, middle as u8]),
            long => out.extend([0x82, (long >> 8) as u8, long as u8]),
        }
        out.extend(body);
        out
    }

    pub fn sequence(parts: &[Vec<u8>]) -> Vec<u8> {
        item(0x30, &parts.concat())
    }

    pub fn oid(body: &[u8]) -> Vec<u8> {
        item(6, body)
    }

    fn bits(body: &[u8]) -> Vec<u8> {
        item(3, &[&[0], body].concat())
    }

    pub fn public(point: &[u8]) -> Vec<u8> {
        sequence(&[sequence(&[oid(EC_KEY), oid(P256)]), bits(point)])
    }

    pub fn how() -> Vec<u8> {
        sequence(&[oid(ECDSA_SHA256)])
    }

    /// This with a signature behind it.
    pub fn signed(about: Vec<u8>, key: &EcdsaKeyPair) -> Result<Vec<u8>, String> {
        let sign = key.sign(&SystemRandom::new(), &about);
        let sign = sign.map_err(|_| "Signing did not work")?;
        Ok(sequence(&[about, how(), bits(sign.as_ref())]))
    }

    /// Takes the first item off: its tag and its body.
    fn take<'a>(from: &mut &'a [u8]) -> Option<(u8, &'a [u8])> {
        let (tag, first) = (*from.first()?, *from.get(1)?);
        let (length, begins) = match first {
            0..128 => (usize::from(first), 2),
            _ => {
                let count = usize::from(first & 0x7f);
                let bytes = from.get(2..2 + count).filter(|_| count <= 3)?;
                let length = bytes.iter().fold(0, |sum, b| sum << 8 | usize::from(*b));
                (length, 2 + count)
            }
        };
        let body = from.get(begins..begins + length)?;
        *from = &from[begins + length..];
        Some((tag, body))
    }

    /// From when until when a certificate counts, in seconds since 1970.
    pub fn times(certificate: &[u8]) -> Option<(f64, f64)> {
        let mut rest = certificate;
        let mut rest = take(&mut rest)?.1;
        let mut rest = take(&mut rest)?.1;
        let mut part = take(&mut rest)?;
        if part.0 == 0xa0 {
            part = take(&mut rest)?;
        }
        // That was the number. Then come how it is signed and by whom.
        if part.0 != 2 {
            return None;
        }
        take(&mut rest)?;
        take(&mut rest)?;
        let mut times = take(&mut rest)?.1;
        Some((time(take(&mut times)?)?, time(take(&mut times)?)?))
    }

    /// "261228070000Z", or with four digits for the year.
    fn time((tag, text): (u8, &[u8])) -> Option<f64> {
        let text = std::str::from_utf8(text).ok()?;
        let (year, rest) = match tag {
            0x17 => {
                let year: i64 = text.get(..2)?.parse().ok()?;
                (year + if year < 50 { 2000 } else { 1900 }, text.get(2..)?)
            }
            0x18 => (text.get(..4)?.parse().ok()?, text.get(4..)?),
            _ => return None,
        };
        let part = |at: usize| rest.get(at..at + 2)?.parse::<i64>().ok();
        let (month, day) = (part(0)?, part(2)?);
        // Days since 1970, counted from March so that a leap day is the last one of its year.
        let (y, m) = if month > 2 {
            (year, month - 3)
        } else {
            (year - 1, month + 9)
        };
        let days = 365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + day - 719_469;
        Some((days * 86_400 + part(4)? * 3600 + part(6)? * 60 + part(8)?) as f64)
    }
}

#[cfg(test)]
pub mod tests {
    use ring::signature::{ECDSA_P256_SHA256_FIXED, UnparsedPublicKey};

    use super::super::fake::{Asked, Said, serve};
    use super::*;

    const DAY: f64 = 86_400.0;

    /// As a certificate says a time.
    fn told(time: f64) -> Vec<u8> {
        let (day, second) = ((time / DAY) as i64, (time % DAY) as i64);
        // Counted forward, which is slow and clear.
        let (mut year, mut left) = (1970, day);
        let is_leap = |y: i64| y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
        while left >= 365 + i64::from(is_leap(year)) {
            left -= 365 + i64::from(is_leap(year));
            year += 1;
        }
        let february = 28 + i64::from(is_leap(year));
        let mut month = 1;
        for days in [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31] {
            if left < days {
                break;
            }
            left -= days;
            month += 1;
        }
        let (hour, minute) = (second / 3600, second / 60 % 60);
        let text = format!(
            "{year:04}{month:02}{:02}{hour:02}{minute:02}{:02}Z",
            left + 1,
            second % 60
        );
        der::item(0x18, text.as_bytes())
    }

    /// A certificate that this key has made for itself.
    fn made(name: &str, point: &[u8], signs: &EcdsaKeyPair, from: f64, until: f64) -> String {
        let names = der::sequence(&[der::item(0x82, name.as_bytes())]);
        let names = der::sequence(&[der::oid(der::ALT_NAME), der::item(4, &names)]);
        let about = der::sequence(&[
            der::item(0xa0, &der::item(2, &[2])),
            der::item(2, &[1]),
            der::how(),
            der::sequence(&[]),
            der::sequence(&[told(from), told(until)]),
            der::sequence(&[]),
            der::public(point),
            der::item(0xa3, &der::sequence(&[names])),
        ]);
        let whole = BASE64_STANDARD.encode(der::signed(about, signs).unwrap());
        format!("-----BEGIN CERTIFICATE-----\n{whole}\n-----END CERTIFICATE-----\n")
    }

    /// The text of a file with a certificate, for tests of the page.
    pub fn file(name: &str) -> String {
        let key = new_key().unwrap();
        let pair = signer(&ECDSA_P256_SHA256_ASN1_SIGNING, &key).unwrap();
        let point = pair.public_key().as_ref();
        let chain = made(name, point, &pair, now() - DAY, now() + 60.0 * DAY);
        json!({"name": name, "key": BASE64_STANDARD.encode(&key), "chain": chain}).to_string()
    }

    /// A made-up certificate office. It checks what is signed, and says once that a nonce is too old.
    fn office(page: Arc<Mutex<Option<Arc<Certificate>>>>) -> String {
        let (mut count, mut was_old) = (0, false);
        let (mut point, mut proven, mut chain) = (Vec::new(), false, None);
        serve(move |own, asked: Asked| {
            count += 1;
            let mut said = Said::text("");
            said.headers = format!("Replay-Nonce: n{count}\r\n");
            if asked.path == "/directory" {
                let place = |name: &str| format!("{own}/{name}");
                said.body = json!({
                    "newNonce": place("nonce"), "newAccount": place("account"), "newOrder": place("order"),
                })
                .to_string();
                return said;
            }
            if asked.method == "HEAD" {
                return said;
            }
            let read = |text: &Value| URL.decode(text.as_str().unwrap()).unwrap();
            let message: Value = serde_json::from_str(&asked.body).unwrap();
            let head: Value = serde_json::from_slice(&read(&message["protected"])).unwrap();
            let body = serde_json::from_slice(&read(&message["payload"])).unwrap_or(Value::Null);
            assert_eq!(head["url"], format!("{own}{}", asked.path));
            assert_eq!(head["nonce"], format!("n{}", count - 1));
            if asked.path == "/account" {
                point = [vec![4], read(&head["jwk"]["x"]), read(&head["jwk"]["y"])].concat();
            } else {
                assert_eq!(head["kid"], format!("{own}/me"));
            }
            let part = |name: &str| message[name].as_str().unwrap();
            let signed = format!("{}.{}", part("protected"), part("payload"));
            UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, &point)
                .verify(signed.as_bytes(), &read(&message["signature"]))
                .unwrap();
            let order = |chain: &Option<String>| {
                let status = if chain.is_some() { "valid" } else { "pending" };
                let place = |name: &str| format!("{own}/{name}");
                json!({
                    "status": status, "authorizations": [place("proof")], "finalize": place("make"),
                    "certificate": place("chain"),
                })
            };
            said.body = match asked.path.as_str() {
                "/account" => {
                    said.headers += &format!("Location: {own}/me\r\n");
                    json!({"status": "valid"}).to_string()
                }
                "/order" if !was_old => {
                    was_old = true;
                    said.code = 400;
                    json!({"type": "urn:ietf:params:acme:error:badNonce"}).to_string()
                }
                "/order" => {
                    assert_eq!(body["identifiers"][0]["value"], "q0abc.example.org");
                    said.headers += &format!("Location: {own}/it\r\n");
                    order(&chain).to_string()
                }
                "/proof" => json!({
                    "status": if proven { "valid" } else { "pending" },
                    "challenges": [{"type": "http-01", "url": format!("{own}/look"), "token": "t0"}],
                })
                .to_string(),
                "/look" => {
                    let page = lock(&page).clone().unwrap();
                    let shown = page.proof("t0").unwrap();
                    proven = shown.starts_with("t0.") && shown.len() == 46;
                    "{}".into()
                }
                "/make" => {
                    assert!(proven);
                    let request = read(&body["csr"]);
                    // The name and the key of the visitor's side are in the request.
                    let name = b"q0abc.example.org";
                    assert!(request.windows(name.len()).any(|w| w == name));
                    let begins = [0x03, 0x42, 0x00, 0x04];
                    let at = request.windows(4).position(|w| w == begins).unwrap() + 3;
                    let own = new_key().unwrap();
                    let own = signer(&ECDSA_P256_SHA256_ASN1_SIGNING, &own).unwrap();
                    let (from, until) = (now() - DAY, now() + 89.0 * DAY);
                    let point = &request[at..at + 65];
                    chain = Some(made("q0abc.example.org", point, &own, from, until));
                    "{}".into()
                }
                "/it" => order(&chain).to_string(),
                "/chain" => chain.clone().unwrap(),
                other => panic!("{other}"),
            };
            said
        })
    }

    #[test]
    fn fetches_a_certificate_and_keeps_it() {
        let folder = std::env::temp_dir().join(format!("sdr-certificate-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("certificate.json");
        let page = Arc::new(Mutex::new(None));
        let mut certificate = Certificate::new(Some(path.clone()));
        certificate.directory = format!("{}/directory", office(page.clone()));
        certificate.spreads = Duration::from_millis(1);
        let certificate = Arc::new(certificate);
        *lock(&page) = Some(certificate.clone());

        let domain = "name = \"q0abc.example.org\"\ncertificate = true".parse();
        let domain = Domain::read(&domain.unwrap()).unwrap();
        let agent = perfect_sdr_orbit_data::agent("0", None);
        assert!(!certificate.is_there());
        certificate.look(&domain, &agent, &AtomicBool::default());
        assert_eq!(certificate.json()["problem"], Value::Null);
        let until = certificate.json()["until"].as_f64().unwrap();
        assert!((until - now() - 89.0 * DAY).abs() < 60.0, "{until}");
        assert_eq!(certificate.proof("t0"), None);

        // After a new start it is still there, and nobody is asked again.
        let mut again = Certificate::new(Some(path));
        again.directory = "http://127.0.0.1:1".into();
        assert!(again.is_there());
        again.look(&domain, &agent, &AtomicBool::default());
        assert!(again.is_there());
        // It does not count for another name.
        let other = "name = \"q0xyz.example.org\"".parse().unwrap();
        let other = Domain::read(&other).unwrap();
        again.look(&other, &agent, &AtomicBool::default());
        assert!(!again.is_there());
        let why = again.json()["problem"].as_str().unwrap().to_string();
        assert!(why.contains("cannot be reached"), "{why}");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn reads_the_times_of_a_certificate() {
        for (from, until) in [(0.0, 951_782_400.0), (1_798_441_200.0, 4_107_542_399.0)] {
            let key = new_key().unwrap();
            let key = signer(&ECDSA_P256_SHA256_ASN1_SIGNING, &key).unwrap();
            let text = made("a.b", key.public_key().as_ref(), &key, from, until);
            let text: String = text.lines().filter(|l| !l.starts_with('-')).collect();
            let whole = BASE64_STANDARD.decode(text).unwrap();
            assert_eq!(der::times(&whole), Some((from, until)));
            for length in 0..whole.len() {
                assert_eq!(der::times(&whole[..length]), None);
            }
        }
    }

    /// `cargo test -p perfect-sdr-station -- --ignored prints_a_request --nocapture`, for a look with
    /// `openssl req -inform DER -verify -text`.
    #[test]
    #[ignore = "only for a look at it"]
    fn prints_a_request() {
        let request = request("q0abc.example.org", &new_key().unwrap()).unwrap();
        println!("REQUEST {}", BASE64_STANDARD.encode(request));
    }
}
