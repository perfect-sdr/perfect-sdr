// SPDX-License-Identifier: MPL-2.0

//! Small sound files, which leave out what is hardly heard: Opus in Ogg (RFC 6716, RFC 7845) and MP3. The codecs
//! themselves are libraries; here is what makes files of them, and what finds a place in such a file.

use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

use chelys_mp3::{ChannelMode, Config, Encoder as Mp3Encoder, Rate, bitrates};
use nanomp3::{Channels, Options, Reader as Mp3Reader};
use opus_pure::{Application, MAX_PACKET_BYTES, MAX_PACKET_SAMPLES, OpusDecoder, OpusEncoder};

use crate::facts::{Facts, mp3_head, opus_tags};
use crate::file::Writer;
use crate::ogg::{self, Head, Page};
use crate::play::Sound;

/// Opus counts in this many samples per second, whatever the sound had.
const OPUS_RATE: u32 = 48_000;
/// Packets of 20 ms on one page, so that a crash costs a second at most.
const ON_A_PAGE: usize = 50;
/// The decoder is exact again after so much sound, in samples of [`OPUS_RATE`]: 80 ms.
const WARM_UP: u64 = 3840;

fn wrong(error: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error.to_string())
}

fn float(value: i16) -> f32 {
    f32::from(value) / 32_768.0
}

pub(crate) struct OpusWriter {
    file: BufWriter<File>,
    encoder: OpusEncoder,
    rate: u32,
    waiting: Vec<f32>,
    packets: Vec<Vec<u8>>,
    /// Pages that are written.
    pages: u32,
    serial: u32,
    /// Samples that came in, and those in finished packets, at the rate of the sound.
    given: u64,
    coded: u64,
    bytes: u64,
}

impl OpusWriter {
    /// `rate` is 8, 12, 16, 24 or 48 kHz.
    pub fn start(file: File, rate: u32, bits: u32, facts: &Facts) -> io::Result<Self> {
        let mut encoder = OpusEncoder::new(rate as i32, 1, Application::Audio).map_err(wrong)?;
        encoder.bitrate_bps = bits.clamp(6_000, 256_000) as i32;
        // Any number will do as long as two files put together have different ones.
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        let mut writer = Self {
            file: BufWriter::new(file),
            encoder,
            rate,
            waiting: Vec::new(),
            packets: Vec::new(),
            pages: 0,
            serial: now.map_or(1, |n| n.as_nanos() as u32),
            given: 0,
            coded: 0,
            bytes: 0,
        };
        let mut head = b"OpusHead\x01\x01".to_vec();
        head.extend((writer.skipped() as u16).to_le_bytes());
        head.extend(rate.to_le_bytes());
        // Neither louder nor softer, and the usual channels.
        head.extend([0, 0, 0]);
        writer.put(ogg::FIRST, 0, &[&head])?;
        writer.put(0, 0, &[&opus_tags(facts)])?;
        Ok(writer)
    }

    /// The encoder is late by so much, in samples of [`OPUS_RATE`].
    fn skipped(&self) -> u64 {
        self.encoder.lookahead() as u64 * self.longer()
    }

    fn longer(&self) -> u64 {
        u64::from(OPUS_RATE / self.rate)
    }

    fn put(&mut self, flags: u8, granule: u64, packets: &[&[u8]]) -> io::Result<()> {
        let page = ogg::page(flags, granule, self.serial, self.pages, packets);
        self.pages += 1;
        self.bytes += page.len() as u64;
        self.file.write_all(&page)
    }

    fn put_packets(&mut self, flags: u8, granule: u64) -> io::Result<()> {
        let packets = std::mem::take(&mut self.packets);
        let packets: Vec<&[u8]> = packets.iter().map(Vec::as_slice).collect();
        self.put(flags, granule, &packets)?;
        self.file.flush()
    }

    fn encode(&mut self) -> io::Result<()> {
        let frame = self.rate as usize / 50;
        let mut packet = vec![0; MAX_PACKET_BYTES];
        let mut waiting = std::mem::take(&mut self.waiting);
        let mut done = 0;
        while waiting.len() - done >= frame {
            // The page before the last one is only written when there is more, because the last one is marked.
            if self.packets.len() == ON_A_PAGE {
                self.put_packets(0, self.coded * self.longer())?;
            }
            let part = &waiting[done..done + frame];
            let length = self
                .encoder
                .encode(part, frame, &mut packet)
                .map_err(wrong)?;
            self.packets.push(packet[..length].to_vec());
            self.coded += frame as u64;
            done += frame;
        }
        waiting.drain(..done);
        self.waiting = waiting;
        Ok(())
    }
}

impl Writer for OpusWriter {
    fn write(&mut self, values: &[i16]) -> io::Result<()> {
        self.given += values.len() as u64;
        self.waiting.extend(values.iter().map(|v| float(*v)));
        self.encode()
    }

    fn finish(&mut self) -> io::Result<()> {
        // What is still inside of the encoder has to come out, in whole packets.
        let needed = self.given + self.encoder.lookahead() as u64;
        let frame = u64::from(self.rate / 50);
        let whole = needed.next_multiple_of(frame).max(frame);
        let more = whole - self.coded;
        self.waiting.resize(more as usize, 0.0);
        self.encode()?;
        let end = self.skipped() + self.given * self.longer();
        self.put_packets(ogg::LAST, end)
    }

    fn bytes(&self) -> u64 {
        self.bytes
    }
}

pub(crate) struct Mp3Writer {
    file: BufWriter<File>,
    /// `None` when the file is finished.
    encoder: Option<Mp3Encoder>,
    /// Where the frame is that says how long the sound is. It is known at the end.
    about: u64,
    bytes: u64,
    /// Finished frames, used again and again.
    frames: Vec<u8>,
}

impl Mp3Writer {
    /// `bits` is one of [`mp3_bits`].
    pub fn start(file: File, rate: u32, bits: u32, facts: &Facts) -> io::Result<Self> {
        let constant = Rate::Constant { kbps: bits / 1000 };
        let config = Config::new(rate, ChannelMode::Mono, constant).info_tag(true);
        let encoder = Mp3Encoder::new(config).map_err(wrong)?;
        let mut file = BufWriter::new(file);
        let head = mp3_head(facts)?;
        file.write_all(&head)?;
        Ok(Self {
            file,
            encoder: Some(encoder),
            about: head.len() as u64,
            bytes: head.len() as u64,
            frames: Vec::new(),
        })
    }

    fn put(&mut self) -> io::Result<()> {
        self.bytes += self.frames.len() as u64;
        self.file.write_all(&self.frames)?;
        self.frames.clear();
        Ok(())
    }
}

impl Writer for Mp3Writer {
    fn write(&mut self, values: &[i16]) -> io::Result<()> {
        if let Some(encoder) = &mut self.encoder {
            let done = encoder.encode_interleaved(values, &mut self.frames);
            done.map_err(wrong)?;
        }
        self.put()
    }

    fn finish(&mut self) -> io::Result<()> {
        let Some(encoder) = self.encoder.take() else {
            return Ok(());
        };
        let about = encoder.finish(&mut self.frames).info_tag;
        self.put()?;
        if let Some(about) = about {
            self.file.seek(SeekFrom::Start(self.about))?;
            self.file.write_all(&about)?;
        }
        self.file.flush()
    }

    fn bytes(&self) -> u64 {
        self.bytes
    }
}

/// What the first page of an Opus file says: how much to leave out, and how much louder it is to be.
fn opus_head(file: &mut File) -> io::Result<(u64, f32, u64)> {
    let first = Page::read(file, 0)?.ok_or_else(|| wrong("the Ogg file is broken"))?;
    let Some([_, channels, a, b, _, _, _, _, c, d, family, ..]) =
        first.body.strip_prefix(b"OpusHead")
    else {
        return Err(wrong("this kind of Ogg file cannot be played"));
    };
    if !(1..=2).contains(channels) || *family != 0 {
        return Err(wrong("this Opus file has too many channels"));
    }
    let louder = f32::from(i16::from_le_bytes([*c, *d])) / 256.0;
    let skipped = u16::from_le_bytes([*a, *b]).into();
    Ok((skipped, 10f32.powf(louder / 20.0), first.length()))
}

/// The length of an Opus file from its last page, in samples of [`OPUS_RATE`].
fn opus_length(file: &mut File, skipped: u64) -> io::Result<u64> {
    let size = file.seek(SeekFrom::End(0))?;
    let from = size.saturating_sub(2 * ogg::LONGEST as u64);
    let mut bytes = Vec::new();
    file.seek(SeekFrom::Start(from))?;
    file.read_to_end(&mut bytes)?;
    let places = bytes.windows(4).enumerate().rev();
    for (i, _) in places.filter(|(_, w)| w == b"OggS") {
        if let Some(page) = Page::read(file, from + i as u64)?
            && page.granule != u64::MAX
        {
            return Ok(page.granule.saturating_sub(skipped));
        }
    }
    Err(wrong("the Ogg file is broken"))
}

pub(crate) struct OpusSound {
    file: File,
    decoder: OpusDecoder,
    skipped: u64,
    louder: f32,
    length: u64,
    /// The place of each page with sound, whether it begins inside of a packet, and the granule at its end.
    pages: Vec<(u64, bool, u64)>,
    /// The next page.
    next: usize,
    /// Packets of the last page, the next one last, and the start of one that goes on.
    packets: Vec<Vec<u8>>,
    open: Vec<u8>,
    /// Where the next packet begins, in granules, and the first one that is wanted.
    at: u64,
    wanted: u64,
    block: Vec<f32>,
}

impl OpusSound {
    pub fn open(path: &Path) -> io::Result<Self> {
        let mut file = File::open(path)?;
        let (skipped, louder, mut place) = opus_head(&mut file)?;
        // The packet with the texts comes first, on one page or on several.
        let mut texts = true;
        while texts {
            let page =
                Page::read(&mut file, place)?.ok_or_else(|| wrong("the Ogg file has no sound"))?;
            place += page.length();
            texts = page.lengths.iter().all(|l| *l == 255);
        }
        let mut pages = Vec::new();
        let mut heads = BufReader::with_capacity(512, file.try_clone()?);
        while let Some(head) = Head::read(&mut heads, place)? {
            let granule = match head.granule {
                u64::MAX => pages.last().map_or(0, |p: &(u64, bool, u64)| p.2),
                granule => granule,
            };
            pages.push((place, head.flags & ogg::CONTINUED != 0, granule));
            place += head.length;
        }
        let end = pages.last().map_or(0, |p| p.2);
        Ok(Self {
            file,
            decoder: OpusDecoder::new(OPUS_RATE as i32, 1).map_err(wrong)?,
            skipped,
            louder,
            length: end.saturating_sub(skipped),
            pages,
            next: 0,
            packets: Vec::new(),
            open: Vec::new(),
            at: 0,
            wanted: skipped,
            block: vec![0.0; MAX_PACKET_SAMPLES],
        })
    }

    fn packet(&mut self) -> io::Result<Option<Vec<u8>>> {
        while self.packets.is_empty() {
            let Some((place, _, _)) = self.pages.get(self.next) else {
                return Ok(None);
            };
            // Behind a broken page nothing is sure any more.
            let Some(page) = Page::read(&mut self.file, *place)? else {
                self.next = self.pages.len();
                return Ok(None);
            };
            self.next += 1;
            for (part, ends) in page.parts() {
                self.open.extend(part);
                if ends {
                    self.packets.push(std::mem::take(&mut self.open));
                }
            }
            self.packets.reverse();
        }
        Ok(self.packets.pop())
    }
}

impl Sound for OpusSound {
    fn rate(&self) -> u32 {
        OPUS_RATE
    }

    fn length(&self) -> u64 {
        self.length
    }

    fn go_to(&mut self, sample: u64) -> io::Result<u64> {
        let sample = sample.min(self.length);
        self.wanted = sample + self.skipped;
        let early = self.wanted.saturating_sub(WARM_UP);
        let mut page = self.pages.partition_point(|p| p.2 <= early);
        // A page that begins inside of a packet is no place to start.
        while page > 0 && self.pages.get(page).is_none_or(|p| p.1) {
            page -= 1;
        }
        self.next = page;
        self.at = match page {
            0 => 0,
            page => self.pages[page - 1].2,
        };
        self.packets.clear();
        self.open.clear();
        self.decoder.reset_state().map_err(wrong)?;
        Ok(sample)
    }

    fn read(&mut self, values: &mut Vec<f32>) -> io::Result<()> {
        values.clear();
        let end = self.skipped + self.length;
        while values.is_empty() && self.at < end {
            let Some(packet) = self.packet()? else {
                return Ok(());
            };
            let most = MAX_PACKET_SAMPLES;
            let count = match self.decoder.decode(&packet, most, &mut self.block) {
                Ok(count) => count,
                // One that is broken is silent, as if it had been lost.
                Err(_) => {
                    let lost = OPUS_RATE as usize / 50;
                    self.block[..lost].fill(0.0);
                    lost
                }
            };
            let from = self.wanted.saturating_sub(self.at).min(count as u64);
            let to = (end - self.at).min(count as u64);
            self.at += count as u64;
            if from < to {
                let part = &self.block[from as usize..to as usize];
                values.extend(part.iter().map(|x| x * self.louder));
            }
        }
        Ok(())
    }
}

/// Where the first frame of an MP3 file can be: behind the texts.
fn mp3_start(file: &mut File) -> io::Result<u64> {
    let mut head = [0; 10];
    file.seek(SeekFrom::Start(0))?;
    file.read_exact(&mut head)?;
    if !head.starts_with(b"ID3") {
        return Ok(0);
    }
    let length = head[6..]
        .iter()
        .fold(0, |n, b| n << 7 | u64::from(b & 0x7f));
    let foot = if head[5] & 0x10 != 0 { 10 } else { 0 };
    Ok(10 + length + foot)
}

pub(crate) struct Mp3Sound {
    reader: Mp3Reader<File>,
    channels: usize,
    length: u64,
}

impl Mp3Sound {
    pub fn open(path: &Path) -> io::Result<Self> {
        let reader = Mp3Reader::new(File::open(path)?).map_err(wrong)?;
        let channels = match reader.channels() {
            Some(Channels::Mono) => 1,
            Some(_) => 2,
            None => return Err(wrong("this is no sound file that can be played")),
        };
        let length = reader.total_samples();
        let length = length.ok_or_else(|| wrong("the MP3 file is broken"))?;
        Ok(Self {
            reader,
            channels,
            length,
        })
    }
}

impl Sound for Mp3Sound {
    fn rate(&self) -> u32 {
        self.reader.sample_rate()
    }

    fn length(&self) -> u64 {
        self.length
    }

    fn go_to(&mut self, sample: u64) -> io::Result<u64> {
        let sample = sample.min(self.length);
        self.reader.seek(sample).map_err(wrong)?;
        Ok(sample)
    }

    fn read(&mut self, values: &mut Vec<f32>) -> io::Result<()> {
        values.clear();
        if let Some(frame) = self.reader.read_frame().map_err(wrong)? {
            values.extend(frame);
            crate::play::mix(values, self.channels);
        }
        Ok(())
    }
}

/// The length in seconds without looking at the whole file, or `None` if it is neither Opus nor MP3.
pub(crate) fn seconds_of(path: &Path, start: [u8; 4]) -> io::Result<Option<f64>> {
    let mut file = File::open(path)?;
    if &start == b"OggS" {
        let (skipped, ..) = opus_head(&mut file)?;
        let length = opus_length(&mut file, skipped)?;
        return Ok(Some(length as f64 / f64::from(OPUS_RATE)));
    }
    if !is_mp3(start) {
        return Ok(None);
    }
    let quick = Options::default().skip_scan(true);
    let reader = Mp3Reader::<_, f32>::with_options(&mut file, quick).map_err(wrong)?;
    if let Some(length) = reader.total_samples() {
        return Ok(Some(length as f64 / f64::from(reader.sample_rate().max(1))));
    }
    // All frames of a file without that are of one size, or nearly.
    let from = mp3_start(&mut file)?;
    let size = file.metadata()?.len();
    let mut bytes = Vec::new();
    file.seek(SeekFrom::Start(from))?;
    Read::take(&mut file, 1 << 17).read_to_end(&mut bytes)?;
    let first = nanomp3::frames(&bytes).next();
    let first = first.ok_or_else(|| wrong("this is no sound file that can be played"))?;
    let frames = (size - from - first.offset as u64) as f64 / first.data.len().max(1) as f64;
    let seconds = first.samples as f64 / f64::from(first.sample_rate.max(1));
    Ok(Some(frames.floor() * seconds))
}

pub(crate) fn is_mp3(start: [u8; 4]) -> bool {
    start.starts_with(b"ID3") || start[0] == 0xff && start[1] & 0xe0 == 0xe0
}

/// The nearest of the bit rates that an MP3 file with this sample rate can have.
pub(crate) fn mp3_bits(rate: u32, bits: u32) -> u32 {
    let all = bitrates(rate).unwrap_or(&[64]).iter().map(|k| k * 1000);
    all.min_by_key(|b| b.abs_diff(bits)).unwrap_or(64_000)
}
