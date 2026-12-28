// SPDX-License-Identifier: MPL-2.0

//! The name of the public page on the internet, kept at the address that the home has now, because most homes get a new one
//! now and then.
//!
//! Only the service that the owner has chosen learns the address, and Cloudflare's 1.1.1.1 is asked which one it is.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use serde_json::{Value, json};
use toml::Table;
use ureq::Agent;

use super::certificate::Certificate;
use crate::config::{only, string};
use crate::lock;

/// Between two looks at the own address.
const LOOK: Duration = Duration::from_secs(300);
/// The service hears of the address at least so often, because some forget names that nobody uses.
const AGAIN: Duration = Duration::from_secs(24 * 3600);
/// After a mistake, so that the service is not bothered.
const LATER: Duration = Duration::from_secs(900);
const TRACE: &str = "https://1.1.1.1/cdn-cgi/trace";
const CHALLENGE: &str = "_acme-challenge";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Service {
    /// The name always leads here, or something else looks after it.
    None,
    DuckDns,
    DeSec,
    Cloudflare,
    /// The way most others understand, such as No-IP and Dynu.
    DynDns2,
}

impl Service {
    const ALL: [Self; 5] = [
        Self::None,
        Self::DuckDns,
        Self::DeSec,
        Self::Cloudflare,
        Self::DynDns2,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::DuckDns => "duckdns",
            Self::DeSec => "desec",
            Self::Cloudflare => "cloudflare",
            Self::DynDns2 => "dyndns2",
        }
    }

    /// Whether it can prove for a certificate that the name is the owner's.
    pub fn proves(self) -> bool {
        matches!(self, Self::DuckDns | Self::DeSec | Self::Cloudflare)
    }
}

/// The section `[public.domain]` of the settings.
#[derive(Clone, PartialEq)]
pub struct Domain {
    /// Such as "myradio.duckdns.org".
    pub name: String,
    pub service: Service,
    /// Where the service is, without a slash at the end. Empty is its usual place.
    server: String,
    user: String,
    token: String,
    ipv4: bool,
    ipv6: bool,
    /// At Cloudflare: visitors see an address of Cloudflare instead of the one of the home.
    pub hidden: bool,
    pub certificate: bool,
    /// The port at the router, if it is another one than here.
    pub outside: Option<u16>,
    trace: String,
}

impl std::fmt::Debug for Domain {
    /// Without what is secret.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} at {}", self.name, self.service.word())
    }
}

impl Domain {
    pub fn read(table: &Table) -> Result<Self, String> {
        let known = [
            "name",
            "service",
            "server",
            "user",
            "token",
            "ipv4",
            "ipv6",
            "hidden",
            "certificate",
            "outside",
        ];
        only(table, &known)?;
        let word = |name| string(table, name, "").map(|t| t.trim().to_string());
        let is = |name: &str, usual| match table.get(name) {
            None => Ok(usual),
            Some(v) => v.as_bool().ok_or(format!("{name} has to be true or false")),
        };
        let service = string(table, "service", "none")?;
        let all = Service::ALL;
        let service = all.into_iter().find(|s| s.word() == service).ok_or(
            "service has to be \"duckdns\", \"desec\", \"cloudflare\", \"dyndns2\" or \"none\"",
        )?;
        let name = word("name")?.to_ascii_lowercase();
        let is_part = |part: &str| {
            let is_fine = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
            (1..=63).contains(&part.len()) && part.chars().all(is_fine)
        };
        let is_address = name.parse::<IpAddr>().is_ok();
        if !name.contains('.') || !name.split('.').all(is_part) || is_address {
            return Err("name has to be a name such as \"myradio.duckdns.org\"".into());
        }
        if service == Service::DuckDns && !name.ends_with(".duckdns.org") {
            return Err("a name of DuckDNS ends with .duckdns.org".into());
        }
        let server = word("server")?.trim_end_matches('/').to_string();
        let server = match server.is_empty() || server.contains("://") {
            true => server,
            false => format!("https://{server}"),
        };
        if server.starts_with("http://") {
            return Err("server has to be encrypted, so with https://".into());
        }
        let token = word("token")?;
        if service != Service::None && token.is_empty() {
            return Err(format!("{} needs token", service.word()));
        }
        if service == Service::DynDns2 && server.is_empty() {
            return Err("dyndns2 needs server, such as \"dynupdate.no-ip.com\"".into());
        }
        Ok(Self {
            name,
            service,
            server,
            user: word("user")?,
            token,
            ipv4: is("ipv4", true)?,
            ipv6: is("ipv6", false)?,
            hidden: is("hidden", false)?,
            certificate: is("certificate", false)?,
            outside: match table.get("outside") {
                None => None,
                Some(v) => Some(
                    v.as_integer()
                        .and_then(|p| u16::try_from(p).ok())
                        .filter(|p| *p > 0)
                        .ok_or("outside has to be a port")?,
                ),
            },
            trace: TRACE.into(),
        })
    }

    pub fn wants_ipv6(&self) -> bool {
        self.ipv6
    }

    fn base(&self) -> &str {
        match (self.server.as_str(), self.service) {
            ("", Service::DuckDns) => "https://www.duckdns.org",
            ("", Service::DeSec) => "https://desec.io",
            ("", Service::Cloudflare) => "https://api.cloudflare.com",
            (server, _) => server,
        }
    }

    /// The address of the home now.
    fn look(&self, agent: &Agent) -> Result<(Option<Ipv4Addr>, Option<Ipv6Addr>), String> {
        let v4 = match self.ipv4 {
            true => {
                let told = get(agent, &self.trace, None)?;
                let ip = told.lines().find_map(|l| l.strip_prefix("ip="));
                let ip = ip.and_then(|ip| ip.trim().parse().ok());
                Some(ip.ok_or("The own internet address could not be found out")?)
            }
            false => None,
        };
        let v6 = match self.ipv6 {
            true => Some(own_ipv6().ok_or("This computer has no IPv6 address on the internet")?),
            false => None,
        };
        Ok((v4, v6))
    }

    /// Tells the service where the name leads.
    fn update(
        &self,
        agent: &Agent,
        v4: Option<Ipv4Addr>,
        v6: Option<Ipv6Addr>,
    ) -> Result<(), String> {
        let v4 = v4.map(|a| a.to_string());
        let v6 = v6.map(|a| a.to_string());
        let base = self.base();
        match self.service {
            Service::None => Ok(()),
            Service::DuckDns => {
                let mut with = Vec::new();
                with.extend(v4.map(|a| ("ip", a)));
                with.extend(v6.map(|a| ("ipv6", a)));
                self.duck(agent, &with)
            }
            Service::DeSec => {
                let keep = || "preserve".to_string();
                let update = match self.server.is_empty() {
                    true => "https://update.dedyn.io",
                    false => base,
                };
                let url = format!(
                    "{update}/?hostname={}&myipv4={}&myipv6={}",
                    self.name,
                    v4.unwrap_or_else(keep),
                    v6.unwrap_or_else(keep),
                );
                let said = get(agent, &url, Some(&self.token_line()))?;
                self.expect(said.trim(), &["good", "nochg"])
            }
            Service::DynDns2 => {
                let all: Vec<String> = v4.into_iter().chain(v6).collect();
                let url = format!(
                    "{base}/nic/update?hostname={}&myip={}",
                    self.name,
                    all.join(",")
                );
                let who = BASE64_STANDARD.encode(format!("{}:{}", self.user, self.token));
                let said = get(agent, &url, Some(&format!("Basic {who}")))?;
                let first = said.split_whitespace().next().unwrap_or_default();
                self.expect(first, &["good", "nochg"])
            }
            Service::Cloudflare => {
                let zone = self.zone(agent)?;
                for (kind, address) in [("A", v4), ("AAAA", v6)] {
                    if let Some(address) = address {
                        let record = json!({
                            "type": kind, "name": self.name, "content": address, "ttl": 1, "proxied": self.hidden,
                        });
                        self.put(agent, &zone, &record)?;
                    }
                }
                Ok(())
            }
        }
    }

    /// Shows a word under the name, which proves that it is the owner's.
    pub fn prove(&self, agent: &Agent, word: &str) -> Result<(), String> {
        match self.service {
            Service::DuckDns => self.duck(agent, &[("txt", word.into())]),
            Service::DeSec => {
                let (domain, below) = self.desec_domain(agent)?;
                let below = match below.is_empty() {
                    true => CHALLENGE.into(),
                    false => format!("{CHALLENGE}.{below}"),
                };
                let url = format!("{}/api/v1/domains/{domain}/rrsets/", self.base());
                let records = json!([{
                    "subname": below, "type": "TXT", "ttl": 3600, "records": [format!("\"{word}\"")],
                }]);
                let answer = agent
                    .put(&url)
                    .header("Authorization", &self.token_line())
                    .content_type("application/json")
                    .send(records.to_string());
                answer.map(|_| ()).map_err(|e| self.failed(&e))
            }
            Service::Cloudflare => {
                let zone = self.zone(agent)?;
                let name = format!("{CHALLENGE}.{}", self.name);
                let record = json!({"type": "TXT", "name": name, "content": format!("\"{word}\""), "ttl": 60});
                self.put(agent, &zone, &record)
            }
            Service::None | Service::DynDns2 => Err("This service cannot prove a name".into()),
        }
    }

    fn token_line(&self) -> String {
        match self.service {
            Service::Cloudflare => format!("Bearer {}", self.token),
            _ => format!("Token {}", self.token),
        }
    }

    /// Never says the address that was asked, because the token can be in it.
    fn failed(&self, e: &ureq::Error) -> String {
        let service = self.service.word();
        match e {
            ureq::Error::StatusCode(401 | 403) => format!("{service} does not accept the token"),
            ureq::Error::StatusCode(404) => format!("{service} does not know this name"),
            ureq::Error::StatusCode(429) => format!("{service} wants to be asked later"),
            ureq::Error::StatusCode(code) => format!("{service} answers with error {code}"),
            _ => format!("{service} cannot be reached"),
        }
    }

    fn expect(&self, said: &str, good: &[&str]) -> Result<(), String> {
        let service = self.service.word();
        match said {
            _ if good.contains(&said) => Ok(()),
            "badauth" => Err(format!("{service} does not accept the token")),
            "nohost" | "notfqdn" => Err(format!("{service} does not know this name")),
            "abuse" | "911" | "dnserr" => Err(format!("{service} wants to be asked later")),
            _ => Err(format!("{service} did not take the address")),
        }
    }

    fn duck(&self, agent: &Agent, with: &[(&str, String)]) -> Result<(), String> {
        let own = self.name.trim_end_matches(".duckdns.org");
        // Its names can have more parts in front, but only the last one is registered.
        let own = own.rsplit('.').next().unwrap_or(own);
        let mut url = format!("{}/update?domains={own}&token={}", self.base(), self.token);
        for (name, value) in with {
            url += &format!("&{name}={value}");
        }
        match get(agent, &url, None)?.trim() {
            "OK" => Ok(()),
            _ => Err("duckdns does not accept the name or the token".into()),
        }
    }

    /// The domain at deSEC this name belongs to, and the part in front of it.
    fn desec_domain(&self, agent: &Agent) -> Result<(String, String), String> {
        let url = format!("{}/api/v1/domains/?owns_qname={}", self.base(), self.name);
        let all = self.json(agent, &url)?;
        let domain = all[0]["name"].as_str();
        let domain = domain.ok_or("desec does not know this name")?.to_string();
        let below = self.name.strip_suffix(&domain).unwrap_or_default();
        Ok((domain, below.trim_end_matches('.').to_string()))
    }

    fn json(&self, agent: &Agent, url: &str) -> Result<Value, String> {
        let answer = agent
            .get(url)
            .header("Authorization", &self.token_line())
            .call();
        let mut answer = answer.map_err(|e| self.failed(&e))?;
        let read = answer.body_mut().read_to_string().ok();
        let read = read.and_then(|text| serde_json::from_str(&text).ok());
        read.ok_or_else(|| format!("{} gave an answer without sense", self.service.word()))
    }

    /// The number of the domain at Cloudflare. Nobody knows from the name where the domain begins.
    fn zone(&self, agent: &Agent) -> Result<String, String> {
        let mut name = self.name.as_str();
        while name.contains('.') {
            let url = format!("{}/client/v4/zones?name={name}", self.base());
            let zones = self.json(agent, &url)?;
            if let Some(id) = zones["result"][0]["id"].as_str() {
                return Ok(id.into());
            }
            name = name.split_once('.').map_or("", |n| n.1);
        }
        Err("cloudflare does not know this name".into())
    }

    /// Changes a record at Cloudflare, or makes it.
    fn put(&self, agent: &Agent, zone: &str, record: &Value) -> Result<(), String> {
        let url = format!("{}/client/v4/zones/{zone}/dns_records", self.base());
        let word = |name: &str| record[name].as_str().unwrap_or_default().to_string();
        let find = format!("{url}?type={}&name={}", word("type"), word("name"));
        let there = self.json(agent, &find)?;
        let there = &there["result"][0];
        if there["content"] == record["content"] && there["proxied"] == record["proxied"] {
            return Ok(());
        }
        let sent = match there["id"].as_str() {
            Some(id) => agent.put(format!("{url}/{id}")),
            None => agent.post(&url),
        };
        let sent = sent.header("Authorization", &self.token_line());
        let answer = sent.content_type("application/json");
        let answer = answer.send(record.to_string());
        answer.map(|_| ()).map_err(|e| self.failed(&e))
    }
}

/// From https://www.cloudflare.com/ips/, which rarely changes.
const CLOUDFLARE: [(&str, u8); 22] = [
    ("173.245.48.0", 20),
    ("103.21.244.0", 22),
    ("103.22.200.0", 22),
    ("103.31.4.0", 22),
    ("141.101.64.0", 18),
    ("108.162.192.0", 18),
    ("190.93.240.0", 20),
    ("188.114.96.0", 20),
    ("197.234.240.0", 22),
    ("198.41.128.0", 17),
    ("162.158.0.0", 15),
    ("104.16.0.0", 13),
    ("104.24.0.0", 14),
    ("172.64.0.0", 13),
    ("131.0.72.0", 22),
    ("2400:cb00::", 32),
    ("2606:4700::", 32),
    ("2803:f800::", 32),
    ("2405:b500::", 32),
    ("2405:8100::", 32),
    ("2a06:98c0::", 29),
    ("2c0f:f248::", 32),
];

/// Whether this is Cloudflare, which stands in front of a hidden page.
pub fn is_cloudflare(address: IpAddr) -> bool {
    // As if every address were one of IPv6, only that those of IPv4 are kept apart.
    let bits = |address: IpAddr| match address {
        IpAddr::V4(v4) => (true, u128::from(v4.to_bits()) << 96),
        IpAddr::V6(v6) => (false, v6.to_bits()),
    };
    let (kind, own) = bits(address);
    CLOUDFLARE.iter().any(|(network, length)| {
        let network = network.parse().map(bits);
        network.is_ok_and(|(k, n)| k == kind && (own ^ n) >> (128 - length) == 0)
    })
}

fn get(agent: &Agent, url: &str, who: Option<&str>) -> Result<String, String> {
    let mut asked = agent.get(url);
    if let Some(who) = who {
        asked = asked.header("Authorization", who);
    }
    let host = url.split('/').nth(2).unwrap_or_default();
    let answer = asked.call().map_err(|e| match e {
        ureq::Error::StatusCode(401 | 403) => format!("{host} does not accept the token"),
        ureq::Error::StatusCode(404) => format!("{host} does not know this name"),
        ureq::Error::StatusCode(429) => format!("{host} wants to be asked later"),
        ureq::Error::StatusCode(code) => format!("{host} answers with error {code}"),
        _ => format!("{host} cannot be reached"),
    });
    let read = answer?.into_body().read_to_string();
    read.map_err(|_| format!("{host} gave an answer without sense"))
}

/// The address with which this computer goes to the internet. Nothing is sent for that.
fn own_ipv6() -> Option<Ipv6Addr> {
    let socket = UdpSocket::bind((Ipv6Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect("[2606:4700:4700::1111]:53").ok()?;
    match socket.local_addr().ok()?.ip() {
        // 2000::/3 is the internet.
        IpAddr::V6(own) if own.segments()[0] & 0xe000 == 0x2000 => Some(own),
        _ => None,
    }
}

#[derive(Default)]
struct State {
    v4: Option<Ipv4Addr>,
    v6: Option<Ipv6Addr>,
    /// When the service took it, in seconds since 1970.
    told: Option<f64>,
    problem: Option<String>,
}

/// Looks after the name, and after its certificate, in a thread of its own until it is dropped.
pub struct Keeper {
    domain: Domain,
    state: Arc<Mutex<State>>,
    certificate: Option<Arc<Certificate>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Keeper {
    pub fn start(domain: Domain, certificate: Option<Arc<Certificate>>, agent: Agent) -> Self {
        let (state, stop) = (Arc::<Mutex<State>>::default(), Arc::<AtomicBool>::default());
        let inside = (
            domain.clone(),
            state.clone(),
            certificate.clone(),
            stop.clone(),
        );
        let thread = std::thread::Builder::new()
            .name("station-domain".into())
            .spawn(move || {
                let (domain, state, certificate, stop) = inside;
                let mut told: Option<Instant> = None;
                while !stop.load(Ordering::Relaxed) {
                    let mut rest = LOOK;
                    if domain.service != Service::None {
                        let is_old = told.is_none_or(|t| t.elapsed() > AGAIN);
                        match follow(&domain, &agent, &state, is_old) {
                            Ok(true) => told = Some(Instant::now()),
                            Ok(false) => {}
                            Err(why) => {
                                log::warn!("{}: {why}", domain.name);
                                lock(&state).problem = Some(why);
                                rest = LATER;
                            }
                        }
                    }
                    if let Some(certificate) = &certificate {
                        certificate.look(&domain, &agent, &stop);
                    }
                    // Short naps, so that it ends at once.
                    let since = Instant::now();
                    while since.elapsed() < rest && !stop.load(Ordering::Relaxed) {
                        std::thread::park_timeout(rest);
                    }
                }
            });
        Self {
            domain,
            state,
            certificate,
            stop,
            thread: thread.ok(),
        }
    }

    /// Where the page is for everybody. `port` is the one of the page.
    pub fn link(&self, port: u16) -> String {
        let is_safe = self.certificate.as_ref().is_some_and(|c| c.is_there()) || self.domain.hidden;
        let port = match (self.domain.outside, self.domain.hidden) {
            (Some(port), _) => port,
            // Cloudflare stands in front with its own ports.
            (None, true) => 443,
            (None, false) => port,
        };
        let (kind, usual) = if is_safe {
            ("https", 443)
        } else {
            ("http", 80)
        };
        match port == usual {
            true => format!("{kind}://{}/", self.domain.name),
            false => format!("{kind}://{}:{port}/", self.domain.name),
        }
    }

    pub fn json(&self, port: u16) -> Value {
        let state = lock(&self.state);
        json!({
            "name": self.domain.name,
            "link": self.link(port),
            "ipv4": state.v4.map(|a| a.to_string()),
            "ipv6": state.v6.map(|a| a.to_string()),
            "told": state.told,
            "problem": state.problem,
            "certificate": self.certificate.as_ref().map(|c| c.json()),
        })
    }
}

impl Drop for Keeper {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}

/// Whether the service was told something.
fn follow(
    domain: &Domain,
    agent: &Agent,
    state: &Mutex<State>,
    is_old: bool,
) -> Result<bool, String> {
    let (v4, v6) = domain.look(agent)?;
    let is_same = {
        let state = lock(state);
        (state.v4, state.v6) == (v4, v6) && state.told.is_some()
    };
    if is_same && !is_old {
        lock(state).problem = None;
        return Ok(false);
    }
    domain.update(agent, v4, v6)?;
    if !is_same {
        log::info!("{} leads to the new address of this home", domain.name);
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    *lock(state) = State {
        v4,
        v6,
        told: Some(now.unwrap_or_default().as_secs_f64()),
        problem: None,
    };
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::super::fake::{Said, serve};
    use super::*;

    /// What was asked for, each as "GET /path token body".
    type Heard = Arc<Mutex<Vec<String>>>;

    fn domain(service: &str, name: &str, server: &str) -> Domain {
        let text = format!(
            "name = \"{name}\"\nservice = \"{service}\"\ntoken = \"secret\"\nuser = \"me\"\nserver = \"example.org\""
        );
        let mut domain = Domain::read(&text.parse().unwrap()).unwrap();
        domain.server = server.into();
        domain.trace = format!("{server}/trace");
        domain
    }

    fn server(answer: impl Fn(&str) -> &'static str + Send + 'static) -> (String, Heard) {
        let heard = Heard::default();
        let inside = heard.clone();
        let place = serve(move |_, asked| {
            if asked.path == "/trace" {
                return Said::text("fl=1\nip=192.0.2.7\nts=1\n");
            }
            let line = format!(
                "{} {} {} {}",
                asked.method,
                asked.path,
                asked.header("authorization"),
                asked.body
            );
            let said = answer(&line);
            lock(&inside).push(line.trim().into());
            Said::text(said)
        });
        (place, heard)
    }

    fn agent() -> Agent {
        perfect_sdr_orbit_data::agent("0", None)
    }

    #[test]
    fn duckdns_learns_the_address_once() {
        let (place, heard) = server(|_| "OK");
        let domain = domain("duckdns", "sub.q0abc.duckdns.org", &place);
        let state = Mutex::default();
        assert_eq!(follow(&domain, &agent(), &state, false), Ok(true));
        assert_eq!(follow(&domain, &agent(), &state, false), Ok(false));
        assert_eq!(follow(&domain, &agent(), &state, true), Ok(true));
        domain.prove(&agent(), "word").unwrap();
        let own = "GET /update?domains=q0abc&token=secret";
        let (told, word) = (format!("{own}&ip=192.0.2.7"), format!("{own}&txt=word"));
        assert_eq!(*lock(&heard), [told.clone(), told, word]);
        assert_eq!(lock(&state).v4, Some(Ipv4Addr::new(192, 0, 2, 7)));
    }

    #[test]
    fn desec_and_others_learn_the_address() {
        let (place, heard) = server(|line| match line {
            l if l.contains("/domains/?owns") => r#"[{"name": "q0abc.dedyn.io"}]"#,
            _ => "good",
        });
        let desec = domain("desec", "sdr.q0abc.dedyn.io", &place);
        let v4 = Some(Ipv4Addr::new(192, 0, 2, 7));
        desec.update(&agent(), v4, None).unwrap();
        desec.prove(&agent(), "word").unwrap();
        let other = domain("dyndns2", "q0abc.example.org", &place);
        let v6 = "2001:db8::1".parse().ok();
        other.update(&agent(), v4, v6).unwrap();
        let heard = lock(&heard);
        assert_eq!(
            heard[0],
            "GET /?hostname=sdr.q0abc.dedyn.io&myipv4=192.0.2.7&myipv6=preserve Token secret"
        );
        assert!(heard[2].starts_with("PUT /api/v1/domains/q0abc.dedyn.io/rrsets/ Token secret"));
        assert!(heard[2].contains(r#""subname":"_acme-challenge.sdr""#));
        assert!(heard[2].contains(r#"\"word\""#), "{}", heard[2]);
        // "me:secret"
        let who = "Basic bWU6c2VjcmV0";
        let asked = "/nic/update?hostname=q0abc.example.org&myip=192.0.2.7,2001:db8::1";
        assert_eq!(heard[3], format!("GET {asked} {who}"));
    }

    #[test]
    fn cloudflare_gets_a_record_or_a_new_one() {
        let (place, heard) = server(|line| match line {
            l if l.contains("zones?name=example.org ") => r#"{"result": [{"id": "z1"}]}"#,
            l if l.contains("type=A&") => r#"{"result": [{"id": "r1", "content": "192.0.2.1"}]}"#,
            _ => r#"{"result": []}"#,
        });
        let mut domain = domain("cloudflare", "sdr.example.org", &place);
        domain.hidden = true;
        let v4 = Some(Ipv4Addr::new(192, 0, 2, 7));
        domain.update(&agent(), v4, None).unwrap();
        domain.prove(&agent(), "word").unwrap();
        let heard = lock(&heard);
        let sent: Vec<&String> = heard.iter().filter(|h| !h.starts_with("GET")).collect();
        let records = "/client/v4/zones/z1/dns_records";
        assert!(sent[0].starts_with(&format!("PUT {records}/r1 Bearer secret")));
        assert!(sent[0].contains(r#""proxied":true"#) && sent[0].contains("192.0.2.7"));
        assert!(sent[1].starts_with(&format!("POST {records} ")));
        assert!(sent[1].contains("_acme-challenge.sdr.example.org"));
    }

    #[test]
    fn a_mistake_never_shows_the_secret() {
        let (place, _) = server(|line| match line {
            l if l.contains("nic") => "badauth",
            _ => "KO",
        });
        for (service, name) in [
            ("duckdns", "q0abc.duckdns.org"),
            ("desec", "q0abc.dedyn.io"),
            ("dyndns2", "q0abc.example.org"),
            ("cloudflare", "q0abc.example.org"),
        ] {
            for place in [place.as_str(), "http://127.0.0.1:1"] {
                let domain = domain(service, name, place);
                let v4 = Some(Ipv4Addr::LOCALHOST);
                let why = domain.update(&agent(), v4, None).unwrap_err();
                assert!(!why.contains("secret"), "{why}");
                assert!(!format!("{domain:?}").contains("secret"));
            }
        }
    }

    #[test]
    fn the_link_fits_the_router() {
        let (place, _) = server(|_| "OK");
        let mut domain = domain("duckdns", "q0abc.duckdns.org", &place);
        let link = |domain: &Domain| Keeper::start(domain.clone(), None, agent()).link(7389);
        assert_eq!(link(&domain), "http://q0abc.duckdns.org:7389/");
        domain.outside = Some(80);
        assert_eq!(link(&domain), "http://q0abc.duckdns.org/");
        (domain.outside, domain.hidden) = (None, true);
        assert_eq!(link(&domain), "https://q0abc.duckdns.org/");
    }

    #[test]
    fn knows_cloudflare() {
        for (address, is) in [
            ("104.16.0.1", true),
            ("104.23.255.255", true),
            ("104.32.0.0", false),
            ("192.0.2.1", false),
            ("2606:4700::1111", true),
            ("2606:4701::", false),
            ("6810::", false),
        ] {
            assert_eq!(is_cloudflare(address.parse().unwrap()), is, "{address}");
        }
    }
}
