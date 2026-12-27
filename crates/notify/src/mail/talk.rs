// SPDX-License-Identifier: MPL-2.0

//! The conversation with the mail server.

use std::io::{self, ErrorKind, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, StreamOwned};

use super::letter::{self, Address};
use super::{Letter, Security, Server};

/// Nobody waits longer for one answer.
pub const PATIENCE: Duration = Duration::from_secs(30);
/// No answer has more letters than this.
const LONGEST: usize = 64 * 1024;

type Config = fn() -> Result<ClientConfig, rustls::Error>;

enum Stream {
    Plain(TcpStream),
    Tls(Box<StreamOwned<ClientConnection, TcpStream>>),
}

impl Stream {
    fn socket(&self) -> &TcpStream {
        match self {
            Stream::Plain(socket) => socket,
            Stream::Tls(stream) => &stream.sock,
        }
    }

    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        match self {
            Stream::Plain(socket) => socket.read(buffer),
            Stream::Tls(stream) => stream.read(buffer),
        }
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        match self {
            Stream::Plain(socket) => socket.write_all(bytes),
            Stream::Tls(stream) => stream.write_all(bytes).and_then(|()| stream.flush()),
        }
    }
}

/// Takes notes, but never of a secret, not even if the server repeats it.
struct Notes<'a> {
    log: &'a mut Vec<String>,
    secrets: Vec<String>,
}

impl Notes<'_> {
    fn clean(&self, text: &str) -> String {
        let clean = self
            .secrets
            .iter()
            .fold(text.to_string(), |text, secret| text.replace(secret, "***"));
        clean.chars().filter(|c| !c.is_control()).collect()
    }

    fn add(&mut self, text: &str) {
        let line = self.clean(text);
        self.log.push(line);
    }
}

fn secrets(server: &Server) -> Vec<String> {
    if server.password.is_empty() {
        return Vec::new();
    }
    let mut secrets = vec![
        STANDARD.encode(oauth(server)),
        STANDARD.encode(plain(server)),
        STANDARD.encode(&server.password),
        server.password.clone(),
    ];
    // The longest first, or what is left of it would be readable.
    secrets.sort_by_key(|s| std::cmp::Reverse(s.len()));
    secrets
}

fn plain(server: &Server) -> String {
    format!("\0{}\0{}", server.user, server.password)
}

/// The way of Google, Microsoft and Yahoo to sign in with a token.
fn oauth(server: &Server) -> String {
    format!(
        "user={}\x01auth=Bearer {}\x01\x01",
        server.user, server.password
    )
}

struct Reply {
    code: u16,
    lines: Vec<String>,
}

impl Reply {
    fn good(&self) -> bool {
        (200..400).contains(&self.code)
    }

    fn text(&self) -> String {
        format!("{} {}", self.code, self.lines.join(" "))
    }
}

struct Talk<'a> {
    stream: Stream,
    /// Read, but not used yet.
    rest: Vec<u8>,
    patience: Duration,
    notes: Notes<'a>,
}

/// An error of the network in words.
fn explain(e: &io::Error) -> String {
    let inner = e.get_ref().and_then(|e| e.downcast_ref::<rustls::Error>());
    match (inner, e.kind()) {
        (Some(rustls::Error::InvalidCertificate(why)), _) => {
            format!("The certificate of the mail server is not trusted ({why:?})")
        }
        (Some(e), _) => {
            format!("No encrypted connection with the mail server, perhaps the port is wrong ({e})")
        }
        (_, ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
            "The mail server does not answer".into()
        }
        (
            _,
            ErrorKind::UnexpectedEof | ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted,
        ) => "The mail server has closed the connection".into(),
        _ => format!("The connection to the mail server broke: {e}"),
    }
}

impl Talk<'_> {
    fn write(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.stream.write(bytes).map_err(|e| explain(&e))
    }

    fn line(&mut self, end: Instant) -> Result<String, String> {
        loop {
            if let Some(at) = self.rest.iter().position(|b| *b == b'\n') {
                let line: Vec<_> = self.rest.drain(..=at).collect();
                return Ok(String::from_utf8_lossy(&line).trim_end().to_string());
            }
            if self.rest.len() > LONGEST {
                return Err("This does not seem to be a mail server".into());
            }
            if Instant::now() > end {
                return Err(explain(&ErrorKind::TimedOut.into()));
            }
            let mut buffer = [0; 2048];
            match self.stream.read(&mut buffer) {
                Ok(0) => return Err(explain(&ErrorKind::UnexpectedEof.into())),
                Ok(count) => self.rest.extend(&buffer[..count]),
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(explain(&e)),
            }
        }
    }

    fn reply(&mut self) -> Result<Reply, String> {
        let end = Instant::now() + self.patience;
        let mut lines = Vec::new();
        let mut size = 0;
        loop {
            let line = self.line(end)?;
            self.notes.add(&format!("< {line}"));
            size += line.len() + 1;
            let code = line.get(..3).and_then(|c| c.parse().ok());
            let Some(code) = code.filter(|_| size < LONGEST) else {
                return Err("This does not seem to be a mail server".into());
            };
            lines.push(line.get(4..).unwrap_or_default().to_string());
            if line.as_bytes().get(3) != Some(&b'-') {
                return Ok(Reply { code, lines });
            }
        }
    }

    /// Sends a line and notes something else instead of it.
    fn ask_as(&mut self, line: &str, note: &str) -> Result<Reply, String> {
        self.notes.add(&format!("> {note}"));
        self.write(format!("{line}\r\n").as_bytes())?;
        self.reply()
    }

    fn ask(&mut self, line: &str) -> Result<Reply, String> {
        self.ask_as(line, line)
    }

    fn need(&mut self, line: &str) -> Result<Reply, String> {
        let reply = self.ask(line)?;
        self.check(reply)
    }

    fn check(&self, reply: Reply) -> Result<Reply, String> {
        match reply.good() {
            true => Ok(reply),
            false => Err(self.refusal(&reply)),
        }
    }

    fn refusal(&self, reply: &Reply) -> String {
        format!(
            "The mail server refused: {}",
            self.notes.clean(&reply.text())
        )
    }

    /// Says who we are. What the server can do comes back, in capitals.
    fn greet(&mut self) -> Result<Vec<String>, String> {
        // The name of this computer is nobody's business. The address is one the server sees anyway, or a private one.
        let own = match self.stream.socket().local_addr().map(|a| a.ip()) {
            Ok(std::net::IpAddr::V4(ip)) => format!("[{ip}]"),
            Ok(std::net::IpAddr::V6(ip)) => format!("[IPv6:{ip}]"),
            Err(_) => "localhost".into(),
        };
        let reply = self.ask(&format!("EHLO {own}"))?;
        if reply.good() {
            let offers = reply.lines.iter().skip(1);
            return Ok(offers.map(|l| l.to_uppercase()).collect());
        }
        self.need(&format!("HELO {own}"))?;
        Ok(Vec::new())
    }

    fn sign_in(&mut self, server: &Server, offers: &[String]) -> Result<(), String> {
        let ways: Vec<&str> = offers
            .iter()
            .filter_map(|o| o.strip_prefix("AUTH").map(|o| o.trim_start_matches('=')))
            .flat_map(str::split_whitespace)
            .collect();
        let reply = if server.token {
            let line = format!("AUTH XOAUTH2 {}", STANDARD.encode(oauth(server)));
            let reply = self.ask_as(&line, "AUTH XOAUTH2 ***")?;
            match reply.code {
                // Tells what is wrong and wants an empty line before it refuses.
                334 => self.ask("")?,
                _ => reply,
            }
        } else if ways.contains(&"PLAIN") {
            let line = format!("AUTH PLAIN {}", STANDARD.encode(plain(server)));
            self.ask_as(&line, "AUTH PLAIN ***")?
        } else if ways.contains(&"LOGIN") {
            let mut reply = self.ask("AUTH LOGIN")?;
            for secret in [&server.user, &server.password] {
                if reply.code != 334 {
                    break;
                }
                reply = self.ask_as(&STANDARD.encode(secret), "***")?;
            }
            reply
        } else if ways.is_empty() {
            return Err(
                "The mail server offers no sign-in. Without one the user has to be empty".into(),
            );
        } else {
            return Err(format!(
                "The mail server only knows ways to sign in that are not supported: {}",
                self.notes.clean(&ways.join(", "))
            ));
        };
        if (200..300).contains(&reply.code) {
            return Ok(());
        }
        let hint = match (reply.code, server.token) {
            (530..=539, true) => "The mail server did not accept the user or the token",
            (530..=539, false) => {
                "The mail server did not accept the user or the password. Many providers want a password that was made \
                 for one app"
            }
            _ => "Signing in did not work",
        };
        Err(format!("{hint}: {}", self.notes.clean(&reply.text())))
    }

    fn deliver(&mut self, letter: &Letter, from: &Address, to: &[Address]) -> Result<(), String> {
        self.need(&format!("MAIL FROM:<{}>", from.plain))?;
        let mut refused = Vec::new();
        for address in to {
            let reply = self.ask(&format!("RCPT TO:<{}>", address.plain))?;
            if !reply.good() {
                refused.push(format!(
                    "{} ({})",
                    address.plain,
                    self.notes.clean(&reply.text())
                ));
            }
        }
        if refused.len() == to.len() {
            return Err(format!("The mail server refused {}", refused.join(", ")));
        }
        let reply = self.ask("DATA")?;
        if reply.code != 354 {
            return Err(self.refusal(&reply));
        }
        let text = letter::stuffed(&letter::write(letter, from, to));
        self.notes
            .add(&format!("> (the letter, {} bytes)", text.len()));
        self.write(text.as_bytes())?;
        let reply = self.ask(".")?;
        self.check(reply)?;
        match refused.is_empty() {
            true => Ok(()),
            false => Err(format!(
                "Sent, but the mail server refused {}",
                refused.join(", ")
            )),
        }
    }
}

fn secured(socket: TcpStream, host: &str, config: Config) -> Result<Stream, String> {
    let config = config().map_err(|e| format!("Encryption does not work: {e}"))?;
    let name = ServerName::try_from(host.to_string())
        .map_err(|_| format!("{host} is no name of a server"))?;
    let connection = ClientConnection::new(Arc::new(config), name)
        .map_err(|e| format!("Encryption does not work: {e}"))?;
    let mut stream = StreamOwned::new(connection, socket);
    while stream.conn.is_handshaking() {
        stream
            .conn
            .complete_io(&mut stream.sock)
            .map_err(|e| explain(&e))?;
    }
    Ok(Stream::Tls(Box::new(stream)))
}

fn connect(host: &str, port: u16, patience: Duration) -> Result<TcpStream, String> {
    let addresses = (host, port)
        .to_socket_addrs()
        .map_err(|_| format!("There is no server {host}, or no connection to the internet"))?;
    let mut last = format!("There is no server {host}");
    for address in addresses {
        match TcpStream::connect_timeout(&address, patience) {
            Ok(socket) => {
                // After these times the connection is given up, so nobody reads again.
                let set = socket
                    .set_read_timeout(Some(patience))
                    .and_then(|()| socket.set_write_timeout(Some(patience)));
                return set.map(|()| socket).map_err(|e| explain(&e));
            }
            Err(e) if e.kind() == ErrorKind::ConnectionRefused => {
                last = format!("{host} takes no mail on port {port}");
            }
            Err(_) => last = format!("{host} does not answer on port {port}"),
        }
    }
    Err(last)
}

fn ports(server: &Server) -> &[u16] {
    match (server.port, server.security) {
        (0, Security::Auto) => &[587, 465],
        (0, Security::Tls) => &[465],
        (0, Security::StartTls) => &[587],
        (0, Security::None) => &[25],
        _ => std::slice::from_ref(&server.port),
    }
}

pub fn send(
    server: &Server,
    letter: &Letter,
    log: &mut Vec<String>,
    patience: Duration,
    config: Config,
) -> Result<(), String> {
    let mut notes = Notes {
        log,
        secrets: secrets(server),
    };
    let result = run(server, letter, &mut notes, patience, config).map_err(|e| notes.clean(&e));
    match &result {
        Ok(()) => notes.add("The letter is sent"),
        Err(e) => notes.add(e),
    }
    result
}

fn run(
    server: &Server,
    letter: &Letter,
    notes: &mut Notes,
    patience: Duration,
    config: Config,
) -> Result<(), String> {
    let host = server.host.trim();
    if host.is_empty() {
        return Err("The mail server is missing".into());
    }
    if server.user.contains(char::is_control) || server.password.contains(char::is_control) {
        return Err("The user or the password has a character that cannot be sent".into());
    }
    let from = Address::read(&letter.from)?;
    let to = letter.to.iter().map(|a| Address::read(a));
    let to = to.collect::<Result<Vec<_>, _>>()?;
    if to.is_empty() {
        return Err("Nobody is there to get the letter".into());
    }

    let mut connected = Err(String::new());
    let mut port = 0;
    for choice in ports(server) {
        port = *choice;
        notes.add(&format!("Connecting to {host}, port {port}"));
        connected = connect(host, port, patience);
        match &connected {
            Ok(_) => break,
            Err(e) => notes.add(e),
        }
    }
    let socket = connected?;
    let here = socket.peer_addr().is_ok_and(|a| a.ip().is_loopback());

    let at_once =
        server.security == Security::Tls || server.security == Security::Auto && port == 465;
    let stream = match at_once {
        true => secured(socket, host, config)?,
        false => Stream::Plain(socket),
    };
    if at_once {
        notes.add("The connection is encrypted");
    }
    let mut talk = Talk {
        stream,
        rest: Vec::new(),
        patience,
        notes: Notes {
            log: &mut *notes.log,
            secrets: notes.secrets.clone(),
        },
    };
    let hello = talk.reply()?;
    talk.check(hello)?;
    let mut offers = talk.greet()?;

    let offered = offers.iter().any(|o| o.trim() == "STARTTLS");
    if server.security == Security::StartTls && !offered {
        return Err("The mail server offers no encryption on this port".into());
    }
    if !at_once && server.security != Security::None && offered {
        talk.need("STARTTLS")?;
        // Somebody in between could have added something that would count as said by the server later.
        if !talk.rest.is_empty() {
            return Err("The mail server said something out of turn".into());
        }
        let Stream::Plain(socket) = talk.stream else {
            return Err("The connection is encrypted already".into());
        };
        talk.stream = secured(socket, host, config)?;
        talk.notes.add("The connection is encrypted");
        offers = talk.greet()?;
    }

    if !server.user.is_empty() || !server.password.is_empty() {
        if matches!(talk.stream, Stream::Plain(_)) && !here {
            return Err("The connection is not encrypted, so the password was not sent".into());
        }
        talk.sign_in(server, &offers)?;
    }
    let sent = talk.deliver(letter, &from, &to);
    // The letter is on its way, or it is not. A goodbye that fails changes nothing.
    let _ = talk.ask("QUIT");
    sent
}
