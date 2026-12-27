// SPDX-License-Identifier: MPL-2.0

//! Client for the network server of Linux's Industrial I/O devices (`iiod`), through which an ADALM-Pluto is used.
//!
//! Commands are lines of text. The answer begins with a line with a number: how many bytes follow, or what was wrong as
//! a negative error number of Linux. Written from the description of the protocol by Analog Devices, "About libiio".
//! Each buffer of samples needs a connection of its own, because reading and writing them waits.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::time::Duration;

use crate::address::open;

pub const PORT: u16 = 30_431;

const TIMEOUT: Duration = Duration::from_secs(5);
/// No description of a radio and no value is longer.
const LONGEST: usize = 1 << 20;

/// A part of a device that has values of its own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part<'a> {
    Device,
    Input(&'a str),
    Output(&'a str),
}

pub struct Client {
    stream: BufReader<TcpStream>,
}

fn wrong(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what)
}

fn silent(e: io::Error) -> io::Error {
    match e.kind() {
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => {
            io::Error::new(io::ErrorKind::TimedOut, "the radio does not answer")
        }
        io::ErrorKind::UnexpectedEof => io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "the radio closed the connection",
        ),
        _ => e,
    }
}

impl Client {
    pub fn connect(host: &str, port: u16) -> io::Result<Self> {
        let stream = open(host, port)?;
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(TIMEOUT))?;
        stream.set_write_timeout(Some(TIMEOUT))?;
        Ok(Self {
            stream: BufReader::with_capacity(1 << 16, stream),
        })
    }

    /// Another handle to the connection, to end it from another thread.
    pub fn handle(&self) -> io::Result<TcpStream> {
        self.stream.get_ref().try_clone()
    }

    fn line(&mut self) -> io::Result<String> {
        let mut line = Vec::new();
        // A number needs few characters. Something else may send no end of the line at all.
        let read = (&mut self.stream).take(64).read_until(b'\n', &mut line);
        read.map_err(silent)?;
        if line.is_empty() {
            return Err(silent(io::ErrorKind::UnexpectedEof.into()));
        }
        match line.pop() {
            Some(b'\n') => Ok(String::from_utf8_lossy(&line).trim().into()),
            _ => Err(wrong("this is no radio with an IIO server")),
        }
    }

    fn number(&mut self) -> io::Result<usize> {
        let line = self.line()?;
        let number: i64 = line
            .parse()
            .map_err(|_| wrong("this is no radio with an IIO server"))?;
        usize::try_from(number).map_err(|_| {
            let code = i32::try_from(-number).unwrap_or(0);
            // The numbers are those of Linux, whatever this computer runs.
            match code {
                16 => io::Error::new(
                    io::ErrorKind::ResourceBusy,
                    "another program uses this radio",
                ),
                19 | 2 => io::Error::new(io::ErrorKind::NotFound, "the radio does not have this"),
                22 | 34 => io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "the radio does not take this value",
                ),
                110 => io::Error::new(io::ErrorKind::TimedOut, "the radio does not answer"),
                _ => io::Error::other(format!("the radio reports error {code}")),
            }
        })
    }

    fn command(&mut self, line: &str, data: &[u8]) -> io::Result<()> {
        // In one piece, because each would wait for the other side otherwise.
        let mut bytes = Vec::with_capacity(line.len() + 2 + data.len());
        bytes.extend(line.as_bytes());
        bytes.extend(b"\r\n");
        bytes.extend(data);
        self.stream.get_mut().write_all(&bytes).map_err(silent)
    }

    fn text(&mut self) -> io::Result<String> {
        let length = self.number()?;
        if length > LONGEST {
            return Err(wrong("this is no radio with an IIO server"));
        }
        // An end of the line follows, which does not count.
        let mut bytes = vec![0; length + 1];
        self.stream.read_exact(&mut bytes).map_err(silent)?;
        bytes.pop();
        let text = String::from_utf8_lossy(&bytes);
        Ok(text.trim_end_matches(['\0', '\n']).into())
    }

    /// The description of all devices as XML.
    pub fn describe(&mut self) -> io::Result<String> {
        self.command("PRINT", &[])?;
        self.text()
    }

    fn place(device: &str, part: Part, name: &str) -> String {
        match part {
            Part::Device => format!("{device} {name}"),
            Part::Input(channel) => format!("{device} INPUT {channel} {name}"),
            Part::Output(channel) => format!("{device} OUTPUT {channel} {name}"),
        }
    }

    pub fn read(&mut self, device: &str, part: Part, name: &str) -> io::Result<String> {
        self.command(&format!("READ {}", Self::place(device, part, name)), &[])?;
        self.text()
    }

    pub fn write(&mut self, device: &str, part: Part, name: &str, value: &str) -> io::Result<()> {
        let place = Self::place(device, part, name);
        let command = format!("WRITE {place} {}", value.len());
        self.command(&command, value.as_bytes())?;
        self.number().map(drop)
    }

    /// Makes a buffer for so many samples of the channels whose bits are set. So many of them wait in the radio.
    pub fn open(&mut self, device: &str, samples: usize, mask: u32, count: u32) -> io::Result<()> {
        self.command(&format!("SET {device} BUFFERS_COUNT {count}"), &[])?;
        // Old servers cannot do it and have four.
        let _ = self.number();
        self.command(&format!("OPEN {device} {samples} {mask:08x}"), &[])?;
        self.number().map(drop)
    }

    /// Ends the buffer. The server notices a closed connection too.
    pub fn close(&mut self, device: &str) -> io::Result<()> {
        self.command(&format!("CLOSE {device}"), &[])?;
        self.number().map(drop)
    }

    /// Waits for a full buffer.
    pub fn read_buffer(&mut self, device: &str, bytes: &mut [u8]) -> io::Result<()> {
        self.command(&format!("READBUF {device} {}", bytes.len()), &[])?;
        let mut done = 0;
        while done < bytes.len() {
            let count = self.number()?;
            if count == 0 || count > bytes.len() - done {
                return Err(wrong("the radio stopped sending samples"));
            }
            if done == 0 {
                // Which channels follow. They are those that were asked for.
                self.line()?;
            }
            let part = &mut bytes[done..done + count];
            self.stream.read_exact(part).map_err(silent)?;
            done += count;
        }
        Ok(())
    }

    /// Waits until the radio has taken them.
    pub fn write_buffer(&mut self, device: &str, bytes: &[u8]) -> io::Result<()> {
        self.command(&format!("WRITEBUF {device} {}", bytes.len()), bytes)?;
        // Servers first say with a zero that they are ready. The samples need not wait for that.
        let count = match self.number()? {
            0 => self.number()?,
            count => count,
        };
        match count {
            n if n == bytes.len() => Ok(()),
            _ => Err(wrong("the radio did not take all samples")),
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.stream.get_ref().shutdown(Shutdown::Both);
    }
}
