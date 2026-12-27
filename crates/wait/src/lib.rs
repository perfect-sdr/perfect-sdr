// SPDX-License-Identifier: MPL-2.0

//! Waits for something from the network.
//!
//! `set_read_timeout` is not safe on Windows for a socket that is read again after the time was over. If something
//! arrives at that very moment, Windows notes the number of bytes a little later, in memory of the function that has
//! ended meanwhile. Whatever is there now is overwritten, and the program crashes with 0xc0000005. With a wait of 1 ms
//! this happened once in some hundred runs of the tests. So everything that waits a short time, again and again,
//! waits with [`arrives`] first and reads then. A long time after which the connection is given up may stay a timeout.

use std::io::{self, ErrorKind, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fd::AsFd;

/// Waits until a read would not have to wait: because something has arrived, or because the connection has ended.
/// `WouldBlock` if that does not happen in this time.
pub fn arrives(socket: &impl AsFd, wait: Duration) -> io::Result<()> {
    let end = Instant::now() + wait;
    loop {
        let left = end.saturating_duration_since(Instant::now());
        // Whole milliseconds count, and less than one would not wait at all.
        let left = Duration::from_millis(left.as_micros().div_ceil(1000) as u64);
        let left = Timespec::try_from(left).map_err(|_| ErrorKind::InvalidInput)?;
        match poll(&mut [PollFd::new(socket, PollFlags::IN)], Some(&left)) {
            Ok(0) => return Err(ErrorKind::WouldBlock.into()),
            Ok(_) => return Ok(()),
            Err(rustix::io::Errno::INTR) => {}
            Err(e) => return Err(e.into()),
        }
    }
}

/// A connection whose reads end with `WouldBlock` after a time, for what reads by itself.
#[derive(Debug)]
pub struct Patient {
    pub stream: TcpStream,
    pub wait: Duration,
}

impl Read for Patient {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        arrives(&self.stream, self.wait)?;
        self.stream.read(buffer)
    }
}

impl Write for Patient {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.stream.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}

#[cfg(test)]
mod tests {
    use std::net::{TcpListener, UdpSocket};

    use super::*;

    fn pair() -> (TcpStream, TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let near = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        near.set_nodelay(true).unwrap();
        (near, listener.accept().unwrap().0)
    }

    #[test]
    fn waits_as_long_as_it_should() {
        let (mut near, far) = pair();
        let mut far = Patient {
            stream: far,
            wait: Duration::from_millis(60),
        };
        let start = Instant::now();
        let error = far.read(&mut [0; 8]).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::WouldBlock);
        assert!(start.elapsed() >= Duration::from_millis(50));
        near.write_all(b"here").unwrap();
        far.wait = Duration::from_secs(5);
        let mut heard = [0; 8];
        assert_eq!(far.read(&mut heard).unwrap(), 4);
        // Without a wait it only looks.
        assert!(arrives(&far.stream, Duration::ZERO).is_err());
        // The end of the connection counts as well.
        drop(near);
        assert_eq!(far.read(&mut heard).unwrap(), 0);
        assert!(start.elapsed() < Duration::from_secs(4));
    }

    #[test]
    fn works_without_a_connection_too() {
        let [one, two] = [0, 1].map(|_| UdpSocket::bind("127.0.0.1:0").unwrap());
        assert!(arrives(&one, Duration::from_millis(5)).is_err());
        two.send_to(b"packet", one.local_addr().unwrap()).unwrap();
        arrives(&one, Duration::from_secs(5)).unwrap();
        assert_eq!(one.recv(&mut [0; 16]).unwrap(), 6);
    }

    /// What crashed on Windows: something that arrives just when the time is over, again and again.
    #[test]
    fn nothing_breaks_when_the_time_is_over_as_something_arrives() {
        let threads: Vec<_> = (0..4)
            .map(|number| {
                std::thread::spawn(move || {
                    let (mut near, mut far) = pair();
                    let sender = std::thread::spawn(move || {
                        for i in 0..1500 {
                            let pause = Duration::from_micros(900 + (i * 7 + number * 50) % 400);
                            let end = Instant::now() + pause;
                            while Instant::now() < end {
                                std::thread::yield_now();
                            }
                            near.write_all(&[7; 5]).unwrap();
                        }
                    });
                    let mut count = 0;
                    while count < 1500 * 5 {
                        let mut packet = [0; 5];
                        let wait = Duration::from_millis(1);
                        match arrives(&far, wait).and_then(|()| far.read_exact(&mut packet)) {
                            Ok(()) => {
                                assert_eq!(packet, [7; 5]);
                                count += 5;
                            }
                            Err(e) => assert_eq!(e.kind(), ErrorKind::WouldBlock),
                        }
                    }
                    sender.join().unwrap();
                })
            })
            .collect();
        for thread in threads {
            thread.join().unwrap();
        }
    }
}
