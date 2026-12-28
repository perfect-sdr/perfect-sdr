// SPDX-License-Identifier: MPL-2.0

//! A connection that a web page would use, for radios that speak this way.
//!
//! The thread that reads owns the connection. Others hand it what they want to send.

use std::io;
use std::net::{Shutdown, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use perfect_sdr_wait::Patient;
use tungstenite::error::Error;
use tungstenite::{HandshakeError, Message, WebSocket};

use crate::address::open;

const ANSWER: Duration = Duration::from_secs(6);
/// How often a waiting read looks whether there is something to send.
const PATIENCE: Duration = Duration::from_millis(50);
/// How long the other side may say nothing.
const SILENCE: Duration = Duration::from_secs(8);

pub(crate) struct Connection {
    socket: WebSocket<Patient>,
    orders: Receiver<String>,
    closed: Arc<AtomicBool>,
}

/// The other half.
pub(crate) struct Orders {
    orders: Sender<String>,
    stream: TcpStream,
    closed: Arc<AtomicBool>,
}

/// Connects to `ws://host:port/path`.
pub(crate) fn connect(host: &str, port: u16, path: &str) -> io::Result<(Connection, Orders)> {
    let stream = open(host, port)?;
    stream.set_nodelay(true)?;
    stream.set_write_timeout(Some(ANSWER))?;
    let other = stream.try_clone()?;
    let stream = Patient {
        stream,
        wait: ANSWER,
    };
    let shown = match host.contains(':') {
        true => format!("[{host}]"),
        false => host.to_string(),
    };
    let address = format!("ws://{shown}:{port}{path}");
    let (mut socket, _) = tungstenite::client(address, stream).map_err(|e| match e {
        HandshakeError::Interrupted(_) => io::Error::new(
            io::ErrorKind::TimedOut,
            "connected, but nobody answers as this kind of radio",
        ),
        HandshakeError::Failure(Error::Io(e)) => e,
        HandshakeError::Failure(_) => io::Error::new(
            io::ErrorKind::InvalidData,
            "there is something else at this address",
        ),
    })?;
    socket.get_mut().wait = PATIENCE;
    let (sender, orders) = channel();
    let closed = Arc::new(AtomicBool::new(false));
    Ok((
        Connection {
            socket,
            orders,
            closed: closed.clone(),
        },
        Orders {
            orders: sender,
            stream: other,
            closed,
        },
    ))
}

impl Connection {
    pub fn send(&mut self, text: &str) -> io::Result<()> {
        self.socket.send(Message::text(text)).map_err(explain)
    }

    /// Waits for the next message with text or data, and sends what others want to send meanwhile.
    pub fn next(&mut self) -> io::Result<Message> {
        let limit = Instant::now() + SILENCE;
        loop {
            if self.closed.load(Relaxed) {
                return Err(io::Error::other("closed"));
            }
            while let Ok(order) = self.orders.try_recv() {
                self.send(&order)?;
            }
            match self.socket.read() {
                Ok(message @ (Message::Text(_) | Message::Binary(_))) => return Ok(message),
                Ok(_) => {}
                Err(Error::Io(e)) if is_waiting(&e) && Instant::now() < limit => {}
                Err(e) => return Err(explain(e)),
            }
        }
    }
}

fn is_waiting(e: &io::Error) -> bool {
    use io::ErrorKind::*;
    matches!(e.kind(), WouldBlock | TimedOut | Interrupted)
}

fn explain(e: Error) -> io::Error {
    match e {
        Error::Io(e) if is_waiting(&e) => {
            io::Error::new(io::ErrorKind::TimedOut, "the radio stopped sending samples")
        }
        Error::Io(e) => e,
        Error::ConnectionClosed | Error::AlreadyClosed | Error::Protocol(_) => io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "the radio ended the connection",
        ),
        e => io::Error::other(e),
    }
}

impl Orders {
    pub fn send(&self, text: String) -> io::Result<()> {
        self.orders
            .send(text)
            .map_err(|_| io::Error::other("closed"))
    }

    /// Also wakes up a waiting [`Connection::next`].
    pub fn close(&self) {
        self.closed.store(true, Relaxed);
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::net::TcpListener;

    use super::*;

    /// A made-up radio at `host:port`, which does this with the first who connects.
    pub fn server(
        what: impl FnOnce(WebSocket<TcpStream>) + Send + 'static,
    ) -> (String, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let thread = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            // A test that goes wrong has to end as well.
            stream
                .set_read_timeout(Some(Duration::from_secs(60)))
                .unwrap();
            what(tungstenite::accept(stream).unwrap());
        });
        (address, thread)
    }

    #[test]
    fn passes_on_what_others_send() {
        let (address, thread) = server(|mut socket| {
            assert_eq!(socket.read().unwrap(), Message::text("first"));
            assert_eq!(socket.read().unwrap(), Message::text("second"));
            socket.send(Message::text("done")).unwrap();
            assert!(socket.read().is_err(), "closed");
        });
        let (host, port) = address.split_once(':').unwrap();
        let (mut connection, orders) = connect(host, port.parse().unwrap(), "/").unwrap();
        connection.send("first").unwrap();
        orders.send("second".into()).unwrap();
        assert_eq!(connection.next().unwrap(), Message::text("done"));
        orders.close();
        assert!(connection.next().is_err());
        // Twice this waited for ever on Windows, probably for the end that `close` announces. So nothing keeps it open.
        drop((connection, orders));
        thread.join().unwrap();
    }

    #[test]
    fn notices_something_else() {
        use std::io::{Read, Write};
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let thread = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0; 1000]);
            stream
                .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")
                .unwrap();
        });
        let error = connect("127.0.0.1", port, "/").err().unwrap();
        assert!(error.to_string().contains("something else"), "{error}");
        thread.join().unwrap();
    }
}
