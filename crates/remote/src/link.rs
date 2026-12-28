// SPDX-License-Identifier: MPL-2.0

//! A line that is open: messages go in and come out, encrypted on the way.

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::message::{LONGEST, Message};
use crate::secret::{Opener, Sealer};

/// So often something is said, if only to show that the line is alive.
const BREATH: Duration = Duration::from_millis(400);
/// After so long without a word the line counts as dead.
pub const PATIENCE: Duration = Duration::from_secs(5);
/// Pictures, and what is sent on the air, are left out if they wait longer than this.
const FRESH: Duration = Duration::from_millis(600);
/// The same for sound that is heard. The app keeps up to so much in reserve, so it still comes in time.
const FRESH_SOUND: Duration = Duration::from_millis(2000);
/// So long the other side has to hear the last word.
const GENTLE: Duration = Duration::from_millis(1000);
/// Bytes that the system may keep until the network takes them.
const SEND_BUFFER: usize = 32 << 10;
/// So often the length of the way is measured.
const MEASURE: Duration = Duration::from_secs(2);
/// Length of the code that shows that a message was not changed.
const TAG: usize = 16;

#[derive(Default)]
struct Queue {
    waiting: VecDeque<(Instant, Message)>,
    /// Sound and pictures that were left out because the network was too slow.
    dropped: u64,
    /// A message was taken out of the queue and may not be with the system yet.
    speaking: bool,
    /// The last word is said, so nothing may follow, not even a sign of life.
    ending: bool,
    closed: bool,
    /// When the last echo was asked for, and its number.
    asked: Option<(Instant, u64)>,
    line: Line,
}

/// How well the line carries.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Line {
    /// Time to the other side and back. Older versions do not answer.
    pub delay: Option<Duration>,
    /// Bytes that came in and went out so far.
    pub heard: u64,
    pub said: u64,
    /// Sound and pictures that were left out so far because the network was too slow.
    pub dropped: u64,
}

struct Shared {
    queue: Mutex<Queue>,
    news: Condvar,
    stream: TcpStream,
}

impl Shared {
    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn close(&self) {
        self.queue().closed = true;
        self.news.notify_all();
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

/// Says something to the other side, from any thread.
#[derive(Clone)]
pub struct Mouth(Arc<Shared>);

impl Mouth {
    /// Never waits. Once the line is dead it does nothing.
    pub fn say(&self, message: Message) {
        let mut queue = self.0.queue();
        if queue.closed || queue.ending {
            return;
        }
        queue.waiting.push_back((Instant::now(), message));
        drop(queue);
        self.0.news.notify_all();
    }

    pub fn is_dead(&self) -> bool {
        self.0.queue().closed
    }

    pub fn line(&self) -> Line {
        let queue = self.0.queue();
        Line {
            dropped: queue.dropped,
            ..queue.line
        }
    }

    /// Sound and pictures that were left out so far.
    pub fn dropped(&self) -> u64 {
        self.0.queue().dropped
    }

    /// Ends the line at once.
    pub fn close(&self) {
        self.0.close();
    }

    /// Ends the line when everything is said and heard, but does not wait long for it.
    pub fn close_gently(&self) {
        let limit = Instant::now() + GENTLE;
        let mut queue = self.0.queue();
        queue.ending = true;
        let mut told = false;
        while !queue.closed && Instant::now() < limit {
            if !told && queue.waiting.is_empty() && !queue.speaking {
                // The other side hears the last word and hangs up. If this side did it first, that word could be lost.
                told = self.0.stream.shutdown(Shutdown::Write).is_ok();
            }
            let wait = Duration::from_millis(20);
            queue = match self.0.news.wait_timeout(queue, wait) {
                Ok(woken) => woken.0,
                Err(e) => e.into_inner().0,
            };
        }
        drop(queue);
        self.close();
    }
}

/// A line to the other side. It ends when this is dropped.
pub struct Link {
    mouth: Mouth,
    stream: TcpStream,
    opener: Opener,
    /// When the other side was heard last.
    heard: Instant,
}

impl Drop for Link {
    fn drop(&mut self) {
        self.mouth.close();
    }
}

impl Link {
    pub(crate) fn new(stream: TcpStream, mut sealer: Sealer, opener: Opener) -> io::Result<Self> {
        stream.set_read_timeout(Some(PATIENCE))?;
        stream.set_write_timeout(Some(PATIENCE))?;
        // What the system keeps can no longer be left out. A slow network would play it seconds later.
        socket2::SockRef::from(&stream).set_send_buffer_size(SEND_BUFFER)?;
        let shared = Arc::new(Shared {
            queue: Mutex::default(),
            news: Condvar::new(),
            stream: stream.try_clone()?,
        });
        let (speaker, mut out) = (shared.clone(), stream.try_clone()?);
        std::thread::Builder::new()
            .name("remote-say".into())
            .spawn(move || {
                while let Some(message) = next(&speaker) {
                    let Ok(length) = write(&mut out, &mut sealer, &message) else {
                        break;
                    };
                    speaker.queue().line.said += length as u64;
                }
                speaker.close();
            })?;
        Ok(Self {
            mouth: Mouth(shared),
            stream,
            opener,
            heard: Instant::now(),
        })
    }

    pub fn mouth(&self) -> Mouth {
        self.mouth.clone()
    }

    /// Whether the other side is on this computer.
    pub fn is_here(&self) -> bool {
        let ends = (self.stream.peer_addr(), self.stream.local_addr());
        matches!(ends, (Ok(there), Ok(here)) if there.ip() == here.ip())
    }

    pub fn say(&self, message: Message) {
        self.mouth.say(message);
    }

    /// Says why there is nothing to do here, and ends the line once that was heard.
    pub fn leave(self, why: &str) {
        self.say(Message::Goodbye(why.into()));
        std::thread::spawn(move || self.mouth.close_gently());
    }

    /// Waits for the next message that says something.
    pub fn hear(&mut self) -> io::Result<Message> {
        loop {
            let message = read(&mut self.stream, &mut self.opener).map_err(|e| self.explain(e));
            let message = message.map(|(message, length)| {
                self.mouth.0.queue().line.heard += length as u64;
                message
            });
            match message {
                Ok(Message::Echo(number)) => {
                    self.heard = Instant::now();
                    // Before everything else that waits, or it would measure the queue.
                    let answer = (Instant::now(), Message::Back(number));
                    let mut queue = self.mouth.0.queue();
                    if !queue.closed && !queue.ending {
                        queue.waiting.push_front(answer);
                    }
                    drop(queue);
                    self.mouth.0.news.notify_all();
                }
                Ok(Message::Back(number)) => {
                    self.heard = Instant::now();
                    let mut queue = self.mouth.0.queue();
                    if let Some((since, _)) = queue.asked.filter(|a| a.1 == number) {
                        queue.line.delay = Some(since.elapsed());
                    }
                }
                Ok(Message::Ping | Message::Unknown) => self.heard = Instant::now(),
                Ok(message) => {
                    self.heard = Instant::now();
                    return Ok(message);
                }
                Err(e) => {
                    self.mouth.close();
                    return Err(e);
                }
            }
        }
    }

    fn explain(&self, e: io::Error) -> io::Error {
        use io::ErrorKind::*;
        let why = match e.kind() {
            WouldBlock | TimedOut => "nothing is heard from the remote station any more",
            UnexpectedEof | ConnectionReset | ConnectionAborted | BrokenPipe => {
                "the line to the remote station is broken"
            }
            _ => return e,
        };
        io::Error::new(e.kind(), why)
    }
}

/// The next message to send, at least a sign of life. Nothing when the line is closed.
fn next(shared: &Shared) -> Option<Message> {
    let end = Instant::now() + BREATH;
    let mut queue = shared.queue();
    queue.speaking = false;
    loop {
        if queue.closed {
            return None;
        }
        if !queue.ending && queue.asked.is_none_or(|a| a.0.elapsed() >= MEASURE) {
            let number = queue.asked.map_or(0, |a| a.1 + 1);
            queue.asked = Some((Instant::now(), number));
            queue.speaking = true;
            return Some(Message::Echo(number));
        }
        while let Some((since, message)) = queue.waiting.pop_front() {
            let fresh = match &message {
                Message::Sound(_) => FRESH_SOUND,
                _ => FRESH,
            };
            if message.is_fleeting() && since.elapsed() > fresh {
                queue.dropped += 1;
                continue;
            }
            queue.speaking = true;
            return Some(message);
        }
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() && !queue.ending {
            queue.speaking = true;
            return Some(Message::Ping);
        }
        queue = match shared
            .news
            .wait_timeout(queue, left.max(Duration::from_millis(5)))
        {
            Ok(woken) => woken.0,
            Err(e) => e.into_inner().0,
        };
    }
}

pub(crate) fn write(
    out: &mut impl Write,
    sealer: &mut Sealer,
    message: &Message,
) -> io::Result<usize> {
    let mut sealed = message.bytes();
    sealer.seal(&mut sealed)?;
    let mut bytes = (sealed.len() as u32).to_le_bytes().to_vec();
    bytes.append(&mut sealed);
    out.write_all(&bytes)?;
    Ok(bytes.len())
}

pub(crate) fn read(input: &mut impl Read, opener: &mut Opener) -> io::Result<(Message, usize)> {
    let mut length = [0; 4];
    input.read_exact(&mut length)?;
    let length = u32::from_le_bytes(length) as usize;
    if !(TAG..=LONGEST + TAG).contains(&length) {
        let why = "the other side does not follow the protocol";
        return Err(io::Error::new(io::ErrorKind::InvalidData, why));
    }
    let mut sealed = vec![0; length];
    input.read_exact(&mut sealed)?;
    opener.open(&mut sealed)?;
    Ok((Message::read(&sealed)?, 4 + length))
}
