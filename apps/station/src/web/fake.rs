// SPDX-License-Identifier: MPL-2.0

//! A made-up server on this computer for the tests, in the place of those on the internet.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener};

/// What somebody asked for.
pub struct Asked {
    pub method: String,
    /// With what stands behind the "?".
    pub path: String,
    /// All in small letters, except for the values.
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Asked {
    pub fn header(&self, name: &str) -> &str {
        let found = self.headers.iter().find(|(n, _)| n == name);
        found.map_or("", |(_, value)| value)
    }
}

pub struct Said {
    pub code: u16,
    /// Each with its line end.
    pub headers: String,
    pub body: String,
}

impl Said {
    pub fn text(body: impl Into<String>) -> Self {
        Self {
            code: 200,
            headers: String::new(),
            body: body.into(),
        }
    }
}

/// Returns where it is, such as "http://127.0.0.1:40000". It answers until the tests end.
pub fn serve(mut answer: impl FnMut(&str, Asked) -> Said + Send + 'static) -> String {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let place = format!("http://{}", listener.local_addr().unwrap());
    let own = place.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut reader = BufReader::new(stream.unwrap());
            let mut line = String::new();
            if !reader.read_line(&mut line).is_ok_and(|n| n > 0) {
                continue;
            }
            let mut words = line.split_whitespace().map(String::from);
            let (method, path) = (words.next().unwrap(), words.next().unwrap());
            let mut headers = Vec::new();
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let Some((name, value)) = line.trim().split_once(':') else {
                    break;
                };
                headers.push((name.to_ascii_lowercase(), value.trim().to_string()));
            }
            let mut asked = Asked {
                method,
                path,
                headers,
                body: String::new(),
            };
            let length = asked.header("content-length").parse().unwrap_or(0);
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            asked.body = String::from_utf8(body).unwrap();
            let is_head = asked.method == "HEAD";
            let said = answer(&own, asked);
            let body = if is_head { "" } else { &said.body };
            let text = format!(
                "HTTP/1.1 {} Fine\r\nConnection: close\r\nContent-Length: {}\r\n{}\r\n{body}",
                said.code,
                said.body.len(),
                said.headers
            );
            let _ = reader.get_mut().write_all(text.as_bytes());
        }
    });
    place
}
