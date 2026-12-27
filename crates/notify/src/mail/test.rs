// SPDX-License-Identifier: MPL-2.0

//! A made-up mail server on this computer, with a certificate of its own.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, LazyLock};
use std::thread::JoinHandle;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::{ClientConfig, RootCertStore, ServerConfig, ServerConnection, StreamOwned};

use super::*;

const PASSWORD: &str = "open sesame 73";

/// One value in DER.
fn der(tag: u8, content: &[&[u8]]) -> Vec<u8> {
    let content = content.concat();
    let length = content.len();
    let mut all = vec![tag];
    match length {
        0..128 => all.push(length as u8),
        128..256 => all.extend([0x81, length as u8]),
        _ => all.extend([0x82, (length >> 8) as u8, length as u8]),
    }
    all.extend(content);
    all
}

/// A certificate for localhost that is signed by itself.
struct Identity {
    certificate: CertificateDer<'static>,
    key: Vec<u8>,
}

static IDENTITY: LazyLock<Identity> = LazyLock::new(|| {
    const ECDSA_SHA256: [u8; 10] = [6, 8, 0x2a, 0x86, 0x48, 0xce, 0x3d, 4, 3, 2];
    const EC_KEY: [u8; 9] = [6, 7, 0x2a, 0x86, 0x48, 0xce, 0x3d, 2, 1];
    const P256: [u8; 10] = [6, 8, 0x2a, 0x86, 0x48, 0xce, 0x3d, 3, 1, 7];
    let random = SystemRandom::new();
    let kind = &ECDSA_P256_SHA256_ASN1_SIGNING;
    let key = EcdsaKeyPair::generate_pkcs8(kind, &random).unwrap();
    let pair = EcdsaKeyPair::from_pkcs8(kind, key.as_ref(), &random).unwrap();
    let algorithm = der(0x30, &[&ECDSA_SHA256]);
    let common = der(0x30, &[&[6, 3, 0x55, 4, 3], &der(0x0c, &[b"localhost"])]);
    let name = der(0x30, &[&der(0x31, &[&common])]);
    let times = [b"200101000000Z", b"491231235959Z"].map(|t| der(0x17, &[t]));
    let public = der(3, &[&[0], pair.public_key().as_ref()]);
    let names = der(0x30, &[&der(0x82, &[b"localhost"])]);
    let extension = der(0x30, &[&[6, 3, 0x55, 0x1d, 0x11], &der(4, &[&names])]);
    let body = der(
        0x30,
        &[
            &[0xa0, 3, 2, 1, 2],
            &[2, 1, 1],
            &algorithm,
            &name,
            &der(0x30, &[&times[0], &times[1]]),
            &name,
            &der(0x30, &[&der(0x30, &[&EC_KEY, &P256]), &public]),
            &der(0xa3, &[&der(0x30, &[&extension])]),
        ],
    );
    let signature = pair.sign(&random, &body).unwrap();
    let signature = der(3, &[&[0], signature.as_ref()]);
    Identity {
        certificate: der(0x30, &[&body, &algorithm, &signature]).into(),
        key: key.as_ref().to_vec(),
    }
});

/// Trusts only the made-up server.
fn trusting() -> Result<ClientConfig, rustls::Error> {
    let mut roots = RootCertStore::empty();
    roots.add(IDENTITY.certificate.clone())?;
    trust::with_roots(roots)
}

fn server_config() -> Arc<ServerConfig> {
    #[expect(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(IDENTITY.key.clone()));
    let config = ServerConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![IDENTITY.certificate.clone()], key)
        .unwrap();
    Arc::new(config)
}

/// How the made-up server behaves.
#[derive(Clone, Copy, Default)]
struct Fake {
    tls: bool,
    starttls: bool,
    /// The ways to sign in.
    auth: &'static str,
    /// Said right after the answer to STARTTLS, still in plain text.
    injected: &'static str,
    /// Repeats what the client said when it refuses a password.
    parrot: bool,
}

trait Stream: Read + Write + Send {}
impl<T: Read + Write + Send> Stream for T {}

/// What the server heard: the commands and the letter.
type Heard = (Vec<String>, String);

impl Fake {
    fn start(self) -> (u16, JoinHandle<Heard>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        (port, std::thread::spawn(move || self.run(&listener)))
    }

    fn run(self, listener: &TcpListener) -> Heard {
        let socket = listener.accept().unwrap().0;
        let encrypted = |socket| -> Box<dyn Stream> {
            let connection = ServerConnection::new(server_config()).unwrap();
            Box::new(StreamOwned::new(connection, socket))
        };
        let plain = socket.try_clone().unwrap();
        let mut stream = BufReader::new(match self.tls {
            true => encrypted(socket),
            false => Box::new(socket),
        });
        let mut secure = self.tls;
        let (mut heard, mut letter) = (Vec::new(), String::new());
        let mut answer = "220 mail.example.org ready".to_string();
        loop {
            if stream
                .get_mut()
                .write_all(format!("{answer}\r\n").as_bytes())
                .is_err()
            {
                break;
            }
            let _ = stream.get_mut().flush();
            if answer.starts_with("220 go") {
                stream = BufReader::new(encrypted(plain.try_clone().unwrap()));
                secure = true;
            }
            let mut line = String::new();
            if !matches!(stream.read_line(&mut line), Ok(1..)) {
                break;
            }
            let line = line.trim_end_matches("\r\n").to_string();
            answer = self.answer(&line, &mut heard, secure);
            heard.push(line);
            if answer.starts_with("354") {
                stream.get_mut().write_all(b"354 go on\r\n").unwrap();
                stream.get_mut().flush().unwrap();
                while !letter.ends_with("\r\n.\r\n") {
                    assert!(stream.read_line(&mut letter).unwrap() > 0);
                }
                answer = "250 taken".into();
            }
        }
        (heard, letter)
    }

    fn answer(&self, line: &str, heard: &mut [String], secure: bool) -> String {
        let good = |yes: bool| match (yes, self.parrot) {
            (true, _) => "235 welcome".to_string(),
            (false, false) => "535 5.7.8 wrong".into(),
            (false, true) => format!("535 I do not know {line} nor {PASSWORD}"),
        };
        let before = |back: usize| heard.iter().rev().nth(back).map_or("", String::as_str);
        let word = line.split([' ', ':']).next().unwrap();
        match word {
            "EHLO" => {
                let mut lines = vec!["mail.example.org"];
                if self.starttls && !secure {
                    lines.push("STARTTLS");
                }
                if !self.auth.is_empty() {
                    lines.push(self.auth);
                }
                lines.push("SIZE 1000000");
                let last = lines.len() - 1;
                let line = |(i, l)| format!("250{}{l}", if i == last { ' ' } else { '-' });
                let lines: Vec<_> = lines.into_iter().enumerate().map(line).collect();
                lines.join("\r\n")
            }
            "STARTTLS" => format!("220 go{}", self.injected),
            "AUTH" if line.starts_with("AUTH PLAIN ") => {
                let expected = STANDARD.encode(format!("\0q1abc\0{PASSWORD}"));
                good(line == format!("AUTH PLAIN {expected}"))
            }
            "AUTH" if line == "AUTH LOGIN" => "334 VXNlcm5hbWU6".into(),
            "AUTH" => {
                let sent = line.strip_prefix("AUTH XOAUTH2 ").unwrap();
                let sent = String::from_utf8(STANDARD.decode(sent).unwrap()).unwrap();
                match sent == format!("user=q1abc\x01auth=Bearer {PASSWORD}\x01\x01") {
                    true => good(true),
                    false => "334 eyJzdGF0dXMiOiI0MDEifQ==".into(),
                }
            }
            "" => "535 the token is too old".into(),
            "RCPT" if line.contains("nobody") => "550 no such user".into(),
            "MAIL" | "RCPT" => "250 fine".into(),
            "DATA" => "354".into(),
            "QUIT" => "221 bye".into(),
            _ if before(0) == "AUTH LOGIN" => "334 UGFzc3dvcmQ6".into(),
            _ if before(1) == "AUTH LOGIN" => {
                good(before(0) == STANDARD.encode("q1abc") && line == STANDARD.encode(PASSWORD))
            }
            _ => "500 what?".into(),
        }
    }
}

fn account(port: u16, security: Security) -> Server {
    Server {
        host: "localhost".into(),
        port,
        security,
        user: "q1abc".into(),
        password: PASSWORD.into(),
        token: false,
    }
}

fn letter() -> Letter {
    Letter {
        from: "Perfect SDR <q1abc@example.org>".into(),
        to: vec!["q1abc@example.org".into(), "q2xyz@example.org".into()],
        subject: "Q3DX on 20 m".into(),
        text: "14.025 CW\n.a line with a point\n.\nMAIL FROM:<x@example.org>".into(),
    }
}

/// Everything that was said, after a look whether the password is in it.
fn talk(server: &Server, letter: &Letter) -> (Result<(), String>, String) {
    let mut log = Vec::new();
    let result = talk::send(server, letter, &mut log, Duration::from_secs(20), trusting);
    let mut all = log.join("\n");
    if let Err(e) = &result {
        assert_eq!(log.last(), Some(e));
        all.push_str(e);
    }
    all.push_str(&format!("{server:?}"));
    let hidden = [
        server.password.clone(),
        STANDARD.encode(&server.password),
        STANDARD.encode(format!("\0{}\0{}", server.user, server.password)),
    ];
    for secret in hidden.iter().filter(|s| !s.is_empty()) {
        assert!(!all.contains(secret), "{all}");
    }
    (result, all)
}

#[test]
fn sends_a_letter_in_every_way() {
    let ways = [
        (false, false, "AUTH PLAIN LOGIN", Security::None),
        (false, false, "AUTH LOGIN", Security::None),
        // A server on this computer that offers no encryption still gets the password.
        (false, false, "AUTH=PLAIN", Security::Auto),
        (false, true, "AUTH LOGIN PLAIN", Security::Auto),
        (false, true, "AUTH LOGIN", Security::StartTls),
        (true, false, "AUTH PLAIN", Security::Tls),
    ];
    for (tls, starttls, auth, security) in ways {
        let fake = Fake {
            tls,
            starttls,
            auth,
            ..Fake::default()
        };
        let (port, server) = fake.start();
        let (result, log) = talk(&account(port, security), &letter());
        assert_eq!(result, Ok(()), "{log}");
        let encrypted = tls || starttls;
        assert_eq!(log.contains("connection is encrypted"), encrypted);
        let (heard, text) = server.join().unwrap();
        assert!(heard.contains(&"MAIL FROM:<q1abc@example.org>".to_string()));
        assert!(heard.contains(&"RCPT TO:<q2xyz@example.org>".to_string()));
        assert_eq!(heard.last().unwrap(), "QUIT");
        assert!(text.contains("\r\nSubject: Q3DX on 20 m\r\n"));
        let body = "14.025 CW\r\n..a line with a point\r\n..\r\nMAIL FROM:<x@example.org>\r\n.\r\n";
        assert_eq!(text.split_once("\r\n\r\n").unwrap().1, body);
    }
}

#[test]
fn signs_in_with_a_token() {
    let fake = Fake {
        starttls: true,
        auth: "AUTH LOGIN XOAUTH2",
        ..Fake::default()
    };
    let (port, server) = fake.start();
    let mut account = account(port, Security::Auto);
    account.token = true;
    assert_eq!(talk(&account, &letter()).0, Ok(()));
    server.join().unwrap();
    let (port, server) = fake.start();
    account.port = port;
    account.password = "expired".into();
    let error = talk(&account, &letter()).0.unwrap_err();
    assert!(error.contains("token") && error.contains("535"), "{error}");
    server.join().unwrap();
}

#[test]
fn a_wrong_password_is_told_but_not_shown() {
    for auth in ["AUTH PLAIN", "AUTH LOGIN"] {
        let fake = Fake {
            auth,
            parrot: true,
            ..Fake::default()
        };
        let (port, server) = fake.start();
        let mut account = account(port, Security::None);
        account.user = "q2xyz".into();
        let error = talk(&account, &letter()).0.unwrap_err();
        assert!(error.contains("did not accept"), "{error}");
        assert!(error.contains("***"), "{error}");
        server.join().unwrap();
    }
}

#[test]
fn needs_encryption_if_asked_to() {
    let (port, server) = Fake::default().start();
    let error = talk(&account(port, Security::StartTls), &letter()).0;
    assert!(error.unwrap_err().contains("no encryption"));
    assert!(!server.join().unwrap().0.iter().any(|l| l.contains("AUTH")));
}

#[test]
fn does_not_believe_what_came_before_encryption() {
    let fake = Fake {
        starttls: true,
        injected: "\r\n250 AUTH PLAIN",
        ..Fake::default()
    };
    let (port, server) = fake.start();
    assert!(talk(&account(port, Security::Auto), &letter()).0.is_err());
    // The server waits for a greeting that never comes.
    let (heard, _) = server.join().unwrap();
    assert!(!heard.iter().any(|l| l.contains("AUTH")));
}

#[test]
fn does_not_trust_an_unknown_certificate() {
    let fake = Fake {
        tls: true,
        ..Fake::default()
    };
    let (port, server) = fake.start();
    let mut log = Vec::new();
    let error = send(&account(port, Security::Tls), &letter(), &mut log).unwrap_err();
    assert!(error.contains("certificate"), "{error}");
    assert!(server.join().unwrap().0.is_empty());
}

#[test]
fn a_password_never_leaves_this_computer_in_plain_text() {
    // Another address of this computer stands for another computer. Without a network there is none.
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").unwrap();
    let own = socket
        .connect("192.0.2.1:9")
        .and_then(|()| socket.local_addr());
    let Some(own) = own.ok().filter(|a| !a.ip().is_loopback()) else {
        return;
    };
    for security in [Security::None, Security::Auto] {
        let listener = TcpListener::bind((own.ip(), 0)).unwrap();
        let mut account = account(listener.local_addr().unwrap().port(), security);
        account.host = own.ip().to_string();
        let fake = Fake {
            auth: "AUTH PLAIN",
            ..Fake::default()
        };
        let server = std::thread::spawn(move || fake.run(&listener));
        let error = talk(&account, &letter()).0.unwrap_err();
        assert!(error.contains("not encrypted"), "{error}");
        assert!(!server.join().unwrap().0.iter().any(|l| l.contains("AUTH")));
    }
}

#[test]
fn names_who_was_refused() {
    let mut letter = letter();
    letter.to[1] = "nobody@example.org".into();
    let (port, server) = Fake::default().start();
    let mut account = account(port, Security::None);
    (account.user, account.password) = Default::default();
    let error = talk(&account, &letter).0.unwrap_err();
    assert!(error.starts_with("Sent, but") && error.contains("nobody@example.org"));
    assert!(server.join().unwrap().1.contains("14.025 CW"));
    letter.to.remove(0);
    let (port, server) = Fake::default().start();
    account.port = port;
    assert!(talk(&account, &letter).0.is_err());
    assert_eq!(server.join().unwrap().1, "");
}

#[test]
fn explains_what_is_wrong() {
    let none = Server::default();
    assert!(talk(&none, &letter()).0.unwrap_err().contains("missing"));
    let mut account = account(1, Security::None);
    let mut nobody = letter();
    nobody.to.clear();
    assert!(talk(&account, &nobody).0.is_err());
    nobody.to.push("q1abc@example.org\r\nDATA".into());
    assert!(
        talk(&account, &nobody)
            .0
            .unwrap_err()
            .contains("no e-mail address")
    );

    // Nobody listens on a port that was just given back.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    account.host = "127.0.0.1".into();
    account.port = listener.local_addr().unwrap().port();
    drop(listener);
    let error = talk(&account, &letter()).0.unwrap_err();
    assert!(error.contains("takes no mail"), "{error}");

    // Something else than a mail server, one that says nothing, and one that ends the connection.
    for (says, expected) in [
        ("HTTP/1.1 400 Bad Request\r\n", "not seem to be"),
        ("", "does not answer"),
        ("220-hm\r\n", "closed the connection"),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        account.port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let mut socket = listener.accept().unwrap().0;
            socket.write_all(says.as_bytes()).unwrap();
            // Holds the silent connection until the client gives up.
            if says.is_empty() {
                let _ = socket.read(&mut [0; 8]);
            }
        });
        let wait = Duration::from_millis(300);
        let error = talk::send(&account, &letter(), &mut Vec::new(), wait, trusting);
        let error = error.unwrap_err();
        assert!(error.contains(expected), "{error}");
        server.join().unwrap();
    }
}

#[test]
fn presets_are_whole() {
    for (name, host, port) in presets() {
        assert!(!name.is_empty() && host.contains('.'));
        assert!([465, 587].contains(&port));
    }
}
