// SPDX-License-Identifier: MPL-2.0

//! Morse code to text.
//!
//! The strongest tone near [`CW_PITCH`] is followed. Every usual speed has its own [`Reader`], which finds the most
//! likely text for what was heard, given how long dots, dashes and pauses are at that speed. No single dot is decided
//! by itself, so noise and uneven keying do little harm. The speed whose text explains the sound best is shown.

use std::collections::VecDeque;
use std::f32::consts::TAU;
use std::sync::Arc;

use rustfft::{Fft, FftPlanner};

use super::CODES;
use crate::{AUDIO_RATE, CW_PITCH, Complex32, DecimatingFir, lowpass_taps};

/// Tones further from [`CW_PITCH`] than this in Hz are not looked for.
const REACH: f32 = 450.0;
/// Rate at which the tone is looked at. That leaves 500 Hz to each side of [`CW_PITCH`].
const RATE: usize = 1_000;
/// The slowest and the fastest speed in words per minute, and how far two readers are apart.
const SPEEDS: (f32, f32) = (6.0, 50.0);
const SPEED_STEP: f32 = 1.12;
/// All speeds are compared on sound that is smoothed over the same time in seconds. Else the fast readers would win,
/// because short dots are blurred less by them.
const SMOOTH: f32 = 0.028;
/// Steps of a reader in one dot.
const UNIT: usize = 6;
/// So much sound a reader looks at to know how strong signal and noise are, in seconds, and how much of it is ahead of
/// what it reads.
const LOOK: f32 = 4.0;
const AHEAD: f32 = 0.8;
/// Amplitude of the signal against the noise in a dot, below which nothing is read, unless something else is wished for.
const LEAST: f32 = 3.0;
/// Stronger signals are read as if they had this strength, so that a fading one is not lost.
const MOST: f32 = 6.0;
/// A signal of this strength is read more closely.
const STRONG: f32 = 6.3;
/// Speeds are compared over about so many seconds.
const JUDGED: f32 = 8.0;
/// Words that explain the sound better than silence by less than this are taken for noise.
const DOUBT: f32 = 16.0;
/// Text older than this many seconds no longer changes.
const SETTLED: f64 = 4.0;
/// Sound kept to read it again on another tone, in seconds.
const KEPT: f64 = 8.0;
/// Characters that are kept.
const LONGEST: usize = 4_000;

/// Signs that are no letters: end of contact, only the called station may answer, please wait, mistake. They are written
/// as is usual. `<KN>` has the code of the opening bracket, which hardly anybody sends.
const SIGNALS: [(&str, &str); 4] = [
    ("<SK>", "...-.-"),
    ("<KN>", "-.--."),
    ("<AS>", ".-..."),
    ("<HH>", "........"),
];

/// How the sound is read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wish {
    /// Only this speed in words per minute. `None` finds it out.
    pub speed: Option<f32>,
    /// How clear a signal has to be, 0 to 1. At 0 everything is written, noise too.
    pub squelch: f32,
    /// How far from the tuned frequency in Hz a tone may be.
    pub reach: f32,
}

impl Default for Wish {
    fn default() -> Self {
        Self {
            speed: None,
            squelch: 0.5,
            reach: REACH,
        }
    }
}

impl Wish {
    /// As a factor for what is usual.
    fn strictness(&self) -> f32 {
        2.0 * self.squelch.clamp(0.0, 1.0)
    }
}

/// What was read, and how it is sent.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reading {
    pub text: String,
    /// So many bytes of the text are certain not to change any more.
    pub settled: usize,
    /// In words per minute, while a signal is read.
    pub speed: Option<f32>,
    /// How far the tone is from the tuned frequency in Hz, while a signal is read.
    pub beside: Option<f32>,
    /// Strength of the held tone in dB against the noise in 2500 Hz, while a signal is read.
    pub snr: Option<f32>,
}

/// One point in the tree of all codes: the way there is made of dots and dashes.
struct Node {
    /// Where a dot and a dash lead.
    next: [Option<usize>; 2],
    sign: Option<&'static str>,
    /// Logarithm of how likely it is, roughly.
    likely: f32,
}

fn tree() -> Vec<Node> {
    let new = || Node {
        next: [None; 2],
        sign: None,
        likely: 0.0,
    };
    let mut nodes = vec![new()];
    let signals = SIGNALS.map(|(sign, code)| (sign, code, -2.5));
    let signs = CODES.iter().filter(|c| c.0 != "(").map(|&(sign, code)| {
        let first = sign.as_bytes()[0];
        let likely = match first {
            b'A'..=b'Z' => 0.0,
            b'0'..=b'9' => -0.7,
            b'?' | b'/' | b'=' | b'+' | b'.' | b',' => -1.5,
            _ => -3.5,
        };
        (sign, code, likely)
    });
    for (sign, code, likely) in signs.chain(signals) {
        let mut at = 0;
        for part in code.bytes() {
            let way = usize::from(part == b'-');
            at = nodes[at].next[way].unwrap_or_else(|| {
                nodes.push(new());
                let made = nodes.len() - 1;
                nodes[at].next[way] = Some(made);
                made
            });
        }
        nodes[at].sign = Some(sign);
        nodes[at].likely = likely;
    }
    nodes
}

/// How likely each length in steps is for something that should be `units` dots long, as (steps, logarithm).
/// `spread` is by how many dots people miss it.
fn lengths(units: f32, spread: f32, range: (f32, f32), step: f32) -> Vec<(usize, f32)> {
    let from = (range.0 * UNIT as f32).round() as usize;
    let to = (range.1 * UNIT as f32).round() as usize;
    (from.max(1)..=to)
        .map(|steps| {
            let away = (steps as f32 / UNIT as f32 - units) / spread;
            // Per 2 ms, so that readers of different speeds can be compared.
            let spread = spread * UNIT as f32 * step / 0.002;
            (steps, -0.5 * away * away - (spread * TAU.sqrt()).ln())
        })
        .collect()
}

/// Logarithm of the Bessel function I0, good enough here.
fn ln_i0(x: f32) -> f32 {
    if x < 3.75 {
        let t = (x / 3.75).powi(2);
        (1.0 + t * (3.5156 + t * (3.0899 + t * (1.2067 + t * 0.2660)))).ln()
    } else {
        x - 0.5 * (TAU * x).ln() + 0.125 / x
    }
}

const NEVER: f32 = f32::NEG_INFINITY;

/// The best way to be somewhere: its score, and the step at which the present character began.
#[derive(Clone, Copy)]
struct Way {
    score: f32,
    from: u64,
}

const NO_WAY: Way = Way {
    score: NEVER,
    from: 0,
};

impl Way {
    fn better(&mut self, score: f32, from: u64) {
        if score > self.score {
            *self = Way { score, from };
        }
    }
}

/// The best ways to be at each point in the tree. Scores have a list of their own, so that many are compared at once.
#[derive(Clone)]
struct Ways {
    scores: Vec<f32>,
    from: Vec<u64>,
    /// The best of all.
    top: Way,
}

impl Ways {
    fn none(nodes: usize) -> Self {
        Self {
            scores: vec![NEVER; nodes],
            from: vec![0; nodes],
            top: NO_WAY,
        }
    }

    fn better(&mut self, node: usize, score: f32, from: u64) {
        if score > self.scores[node] {
            (self.scores[node], self.from[node]) = (score, from);
        }
    }

    fn find_top(&mut self) {
        self.top = NO_WAY;
        for (score, from) in self.scores.iter().zip(&self.from) {
            self.top.better(*score, *from);
        }
    }
}

/// The best of several steps for each point in the tree: its score, and how many steps ago it was.
#[derive(Default)]
struct Best {
    scores: Vec<f32>,
    back: Vec<u32>,
}

impl Best {
    fn clear(&mut self, nodes: usize) {
        self.scores.clear();
        self.scores.resize(nodes, NEVER);
        self.back.clear();
        self.back.resize(nodes, 0);
    }

    fn try_all(&mut self, scores: &[f32], gain: f32, back: usize) {
        let best = self.scores.iter_mut().zip(&mut self.back);
        for ((best, best_back), score) in best.zip(scores) {
            let score = score + gain;
            let is_better = score > *best;
            *best = if is_better { score } else { *best };
            *best_back = if is_better { back as u32 } else { *best_back };
        }
    }
}

/// What is known about one step of a reader.
#[derive(Clone)]
struct Step {
    /// A mark or a pause inside a character ended here, for each point in the tree.
    marks: Ways,
    pauses: Ways,
    /// The best character that ended here, and where in the tree.
    end: Way,
    sign: usize,
    /// A character may begin here: the score, at which step the last one ended, and whether a word ended with it.
    begin: f32,
    last: Option<u64>,
    is_word: bool,
    /// The sum of how much more likely signal than noise was, up to here.
    sum: f64,
}

/// A character with the times it began and ended, in seconds.
#[derive(Clone, Copy, Debug)]
struct Sign {
    sign: &'static str,
    from: f64,
    to: f64,
    /// Whether a word ended with it.
    ends_word: bool,
    /// How much better it explains the sound than silence does.
    gain: f32,
}

/// Reads one speed.
struct Reader {
    speed: f32,
    /// The sample at which it began.
    origin: u64,
    /// Samples at [`RATE`] in one step.
    hop: f64,
    taps: Vec<f32>,
    /// Samples after which the noise is another one.
    alike: f32,
    /// Levels in one step, and how many independent looks at the signal one level is.
    parts: usize,
    weight: f32,
    dots: Vec<(usize, f32)>,
    dashes: Vec<(usize, f32)>,
    inside: Vec<(usize, f32)>,
    between: Vec<(usize, f32)>,
    /// Strength of the tone, the newest last. The first one belongs to the beginning of step `first_level`.
    levels: VecDeque<f32>,
    first_level: u64,
    ahead: usize,
    look: usize,
    noise: f32,
    signal: f32,
    /// How strong it is while the key is down for longer than the sound is smoothed.
    top: f32,
    /// The noise in the deepest part of the pauses, where nothing of the marks is left.
    quiet: f32,
    /// Amplitude against the noise from which on it is read.
    least: f32,
    /// Steps already read; the last ones are kept.
    steps: VecDeque<Step>,
    first_step: u64,
    /// Pause after a word, however long.
    silence: Step,
    /// The gain in score of the last seconds.
    gain: f32,
    best: f32,
    /// Kept only to not ask for memory in every step.
    scratch: Best,
    sorted: Vec<f32>,
}

impl Reader {
    /// Smooths the tone over so many seconds and begins at this sample.
    fn new(speed: f32, smooth: f32, origin: u64, nodes: usize, wish: &Wish) -> Self {
        let dot = 1.2 / speed;
        let step = dot / UNIT as f32;
        let hop = step as f64 * RATE as f64;
        let length = ((smooth * RATE as f32) as usize).max(4);
        let taps: Vec<f32> = (0..length)
            .map(|i| 0.5 - 0.5 * (TAU * (i as f32 + 0.5) / length as f32).cos())
            .collect();
        let sum: f32 = taps.iter().sum();
        let taps: Vec<f32> = taps.into_iter().map(|t| t / sum).collect();
        // The noise of steps this close together is nearly the same.
        let alike = 1.0 / taps.iter().map(|t| t * t).sum::<f32>();
        // Close enough to miss nothing.
        let parts = (2.0 * hop as f32 / alike).ceil().max(1.0) as usize;
        let steps = |seconds: f32| (seconds / step) as usize;
        let empty = Step {
            marks: Ways::none(nodes),
            pauses: Ways::none(nodes),
            end: NO_WAY,
            sign: 0,
            begin: 0.0,
            last: None,
            is_word: true,
            sum: 0.0,
        };
        Self {
            speed,
            origin,
            hop,
            taps,
            alike,
            weight: hop as f32 / parts as f32 / alike,
            parts,
            dots: lengths(1.0, 0.18, (0.4, 2.0), step),
            dashes: lengths(3.0, 0.32, (1.8, 5.0), step),
            inside: lengths(1.0, 0.18, (0.4, 2.2), step),
            between: lengths(3.0, 0.5, (1.8, 5.2), step),
            levels: VecDeque::new(),
            first_level: 0,
            ahead: steps(AHEAD).max(4 * UNIT),
            look: steps(LOOK),
            noise: 0.0,
            signal: 0.0,
            top: 0.0,
            quiet: 0.0,
            least: LEAST * wish.strictness(),
            steps: VecDeque::from([empty.clone()]),
            first_step: 0,
            silence: empty,
            gain: 0.0,
            best: 0.0,
            scratch: Best::default(),
            sorted: Vec::new(),
        }
    }

    fn time(&self, step: u64) -> f64 {
        (self.origin as f64 + step as f64 * self.hop) / RATE as f64
    }

    fn step(&self, back: usize) -> Option<&Step> {
        self.steps.len().checked_sub(back).map(|i| &self.steps[i])
    }

    /// `sound` begins at sample `first` and has the tone at 0 Hz.
    fn hear(&mut self, sound: &VecDeque<Complex32>, first: u64, nodes: &[Node]) {
        loop {
            let count = self.first_level * self.parts as u64 + self.levels.len() as u64;
            let middle = self.origin + (count as f64 * self.hop / self.parts as f64) as u64;
            let from = middle as i64 - (self.taps.len() / 2) as i64;
            let end = from + self.taps.len() as i64;
            if end > (first + sound.len() as u64) as i64 {
                return;
            }
            let sum: Complex32 = (from.max(first as i64)..end)
                .map(|i| sound[(i - first as i64) as usize] * self.taps[(i - from) as usize])
                .sum();
            self.levels.push_back(sum.norm());
            if !(count + 1).is_multiple_of(self.parts as u64) {
                continue;
            }
            let step = count / self.parts as u64;
            if self.levels.len() > self.look * self.parts {
                self.levels.drain(..self.parts);
                self.first_level += 1;
            }
            if step.is_multiple_of(2 * UNIT as u64) {
                self.measure();
            }
            if step >= self.ahead as u64 {
                self.read(step - self.ahead as u64, nodes);
            }
        }
    }

    /// Finds out how strong signal and noise are: which levels belong to which, and from that both, a few times over.
    fn measure(&mut self) {
        let mut sorted = std::mem::take(&mut self.sorted);
        sorted.clear();
        // Levels much closer together tell the same twice.
        let apart = (self.parts as f32 / self.hop as f32 * self.alike / 2.0) as usize;
        sorted.extend(self.levels.iter().step_by(apart.max(1)));
        sorted.sort_unstable_by(f32::total_cmp);
        let at = |part: f32| sorted[((sorted.len() - 1) as f32 * part) as usize];
        self.noise = at(0.25) / 0.76;
        self.signal = at(0.97);
        self.top = at(0.85);
        // Neighbours in the order are nearly the same, so one stands for a few.
        let few = (sorted.len() / 160).max(1);
        let loudest = self.signal;
        for _ in 0..6 {
            self.noise = self.noise.max(loudest * 0.03).max(1e-9);
            let (mut off, mut off_count, mut on, mut on_count) = (0.0f32, 1e-6f32, 0.0f32, 1e-6f32);
            for &level in sorted.iter().skip(few / 2).step_by(few) {
                let more = self.compare(level);
                let is_on = 1.0 / (1.0 + (-more).clamp(-30.0, 30.0).exp());
                off += (1.0 - is_on) * level * level;
                off_count += 1.0 - is_on;
                on += is_on * level;
                on_count += is_on;
            }
            self.noise = (off / off_count / 2.0).sqrt();
            if on_count * few as f32 > 1.0 {
                self.signal = on / on_count;
            }
            // A quarter of the noise is below this part of its strength.
            let pauses = off_count / (off_count + on_count);
            self.quiet = at(0.25 * pauses) / 0.76;
        }
        self.noise = self.noise.max(loudest * 0.03).max(1e-9);
        self.sorted = sorted;
    }

    /// How much more likely this level is with the signal than without it, as a logarithm.
    fn compare(&self, level: f32) -> f32 {
        let strength = self.signal / self.noise;
        let used = strength.min(MOST);
        // Louder than the signal is not more likely than the signal.
        let level = level.min(self.signal * 1.1) / self.noise * (used / strength);
        ln_i0(level * used) - used * used / 2.0
    }

    fn is_signal(&self) -> bool {
        self.strength() > self.least
    }

    /// The same in dB, with the noise in 2500 Hz.
    fn snr(&self) -> f32 {
        let part: f32 = self.taps.iter().map(|t| t * t).sum::<f32>() * RATE as f32;
        // Noise is a part of what is heard with the tone.
        let ratio = (self.top / self.quiet.max(1e-9)).powi(2) / 2.0 - 1.0;
        crate::power_db(ratio * part / 2_500.0)
    }

    /// Amplitude of the signal against the noise.
    fn strength(&self) -> f32 {
        self.signal / self.noise.max(1e-9)
    }

    /// The next step: the best way to every point in the tree.
    fn read(&mut self, number: u64, nodes: &[Node]) {
        let first = (number - self.first_level) as usize * self.parts;
        let more: f32 = match self.is_signal() {
            true => (first..first + self.parts)
                .map(|i| self.compare(self.levels[i]))
                .sum(),
            false => -2.0 * self.parts as f32,
        };
        let sum = self.steps.back().map_or(0.0, |s| s.sum) + (more * self.weight) as f64;
        let now = self.first_step + self.steps.len() as u64;
        let mut new = Step {
            marks: Ways::none(nodes.len()),
            pauses: Ways::none(nodes.len()),
            end: NO_WAY,
            sign: 0,
            begin: NEVER,
            last: None,
            is_word: false,
            sum,
        };
        let mut best = std::mem::take(&mut self.scratch);
        for (way, lengths) in [&self.dots, &self.dashes].into_iter().enumerate() {
            best.clear(nodes.len());
            for &(length, likely) in lengths {
                let Some(before) = self.step(length) else {
                    break;
                };
                let gain = (sum - before.sum) as f32 + likely;
                if let Some(first) = nodes[0].next[way] {
                    (new.marks).better(first, before.begin + gain, now - length as u64);
                }
                best.try_all(&before.pauses.scores, gain, length);
            }
            for (i, node) in nodes.iter().enumerate().skip(1) {
                if let Some(next) = node.next[way]
                    && best.scores[i] > NEVER
                    && let Some(before) = self.step(best.back[i] as usize)
                {
                    (new.marks).better(next, best.scores[i], before.pauses.from[i]);
                }
            }
        }
        best.clear(nodes.len());
        for &(length, likely) in &self.inside {
            let Some(before) = self.step(length) else {
                break;
            };
            best.try_all(&before.marks.scores, likely, length);
        }
        for i in 1..nodes.len() {
            if best.scores[i] > NEVER
                && let Some(before) = self.step(best.back[i] as usize)
            {
                (new.pauses).better(i, best.scores[i], before.marks.from[i]);
            }
        }
        self.scratch = best;
        new.marks.find_top();
        new.pauses.find_top();
        for (i, node) in nodes.iter().enumerate().skip(1) {
            let score = new.marks.scores[i] + node.likely;
            if node.sign.is_some() && score > new.end.score {
                let from = new.marks.from[i];
                new.end = Way { score, from };
                new.sign = i;
            }
        }
        for &(length, likely) in &self.between {
            let Some(before) = self.step(length) else {
                break;
            };
            if before.end.score + likely > new.begin {
                new.begin = before.end.score + likely;
                new.last = Some(now - length as u64);
            }
        }
        // A pause between words may be of any length.
        let word = 5 * UNIT;
        if let Some(before) = self.step(word) {
            let score = before.end.score - 5.0;
            if score > self.silence.begin {
                self.silence.begin = score;
                self.silence.last = Some(now - word as u64);
            }
        }
        if self.silence.begin > new.begin {
            new.begin = self.silence.begin;
            new.last = self.silence.last;
            new.is_word = true;
        }
        self.steps.push_back(new);
        let best = self.present().0;
        let fade = (-(self.hop as f32) / RATE as f32 / JUDGED).exp();
        self.gain = self.gain * fade + (best - self.best);
        self.best = best;
        self.tidy();
    }

    /// Keeps the scores small and forgets steps that are too old.
    fn tidy(&mut self) {
        if self.best > 1e4 {
            let off = self.best;
            for step in &mut self.steps {
                for ways in [&mut step.marks, &mut step.pauses] {
                    ways.scores.iter_mut().for_each(|s| *s -= off);
                    ways.top.score -= off;
                }
                step.end.score -= off;
                step.begin -= off;
            }
            self.silence.begin -= off;
            self.best = 0.0;
        }
        // Only the characters of older steps are still needed.
        if let Some(old) = self.steps.len().checked_sub(8 * UNIT) {
            let old = &mut self.steps[old];
            (old.marks, old.pauses) = (Ways::none(0), Ways::none(0));
        }
        let longest = ((KEPT + 4.0) * RATE as f64 / self.hop) as usize;
        while self.steps.len() > longest {
            self.steps.pop_front();
            self.first_step += 1;
        }
    }

    /// The best score of all ways that lead to now, and the step at which the last character of it ended.
    fn present(&self) -> (f32, Option<u64>) {
        let Some(now) = self.steps.back() else {
            return (0.0, None);
        };
        let number = self.first_step + self.steps.len() as u64 - 1;
        let mut best = (now.begin, now.last);
        let mut try_way = |score: f32, last: Option<u64>| {
            if score > best.0 {
                best = (score, last);
            }
        };
        let before = |step: u64| {
            step.checked_sub(self.first_step)
                .and_then(|i| self.steps.get(i as usize))
                .and_then(|s| s.last)
        };
        // The pause after a mark goes on: it may be the end of a character.
        for back in 0..5 * UNIT {
            let Some(step) = self.step(back + 1) else {
                break;
            };
            if back >= 2 * UNIT {
                try_way(step.end.score - 3.0, Some(number - back as u64));
            } else {
                try_way(step.marks.top.score - 2.0, before(step.marks.top.from));
            }
        }
        // A mark goes on.
        for back in 1..4 * UNIT {
            let Some(step) = self.step(back + 1) else {
                break;
            };
            let gain = (now.sum - step.sum) as f32 - 3.0;
            try_way(step.begin + gain, step.last);
            try_way(step.pauses.top.score + gain, before(step.pauses.top.from));
        }
        best
    }

    /// The most likely characters that ended after this time in seconds, the oldest first.
    fn signs(&self, after: f64, nodes: &[Node]) -> Vec<Sign> {
        let mut signs = Vec::new();
        let mut last = self.present().1;
        let number = self.first_step + self.steps.len() as u64 - 1;
        let mut ends_word = last.is_some_and(|l| number - l >= 5 * UNIT as u64);
        while let Some(end) = last.and_then(|l| l.checked_sub(self.first_step)) {
            let step = &self.steps[end as usize];
            let from = step.end.from;
            let to = self.time(self.first_step + end);
            // Another reader may have seen the end of a settled character a little earlier or later.
            if (self.time(from) + to) / 2.0 <= after {
                break;
            }
            let Some(sign) = nodes[step.sign].sign else {
                break;
            };
            let begin = from
                .checked_sub(self.first_step)
                .map(|i| &self.steps[i as usize]);
            signs.push(Sign {
                sign,
                from: self.time(from),
                to,
                ends_word,
                gain: begin.map_or(0.0, |b| step.end.score - b.begin),
            });
            let Some(begin) = begin else {
                break;
            };
            (last, ends_word) = (begin.last, begin.is_word);
        }
        signs.reverse();
        signs
    }
}

/// Finds the strongest tone and follows it.
struct Tuner {
    fft: Arc<dyn Fft<f32>>,
    buffer: Vec<Complex32>,
    power: Vec<f32>,
    heard: u64,
}

/// Length of a look at the tones, about half a second, and how often there is one.
const TONES: usize = 512;
const EVERY: usize = 128;
/// How far beacons that never go off send the pauses below the marks, in Hz.
const SHIFT: f32 = 400.0;
/// The last few seconds count.
const MEMORY: f32 = 1.5;

impl Tuner {
    fn new() -> Self {
        Self {
            fft: FftPlanner::new().plan_fft_forward(TONES),
            buffer: vec![Complex32::default(); TONES],
            power: vec![0.0; TONES],
            heard: 0,
        }
    }

    /// The last sound, as long as [`TONES`].
    fn hear(&mut self, sound: impl Iterator<Item = Complex32>) {
        for (i, (to, x)) in self.buffer.iter_mut().zip(sound).enumerate() {
            *to = x * (0.5 - 0.5 * (TAU * i as f32 / TONES as f32).cos());
        }
        self.fft.process(&mut self.buffer);
        self.heard += 1;
        let new = (1.0 / self.heard as f32).max(EVERY as f32 / RATE as f32 / MEMORY);
        for (power, x) in self.power.iter_mut().zip(&self.buffer) {
            *power += (x.norm_sqr() - *power) * new;
        }
    }

    fn at(&self, bin: i32) -> f32 {
        self.power[bin.rem_euclid(TONES as i32) as usize]
    }

    fn sum(&self, bin: i32) -> f32 {
        (-1..=1).map(|i| self.at(bin + i)).sum()
    }

    /// What [`Tuner::sum`] is without a tone.
    fn noise(&self) -> f32 {
        // Tones beside the filter of the receiver are quieter than the noise in it.
        let mut inside: Vec<f32> = (-120..=120).map(|bin| self.at(bin)).collect();
        inside.sort_unstable_by(f32::total_cmp);
        (3.0 * inside[inside.len() * 3 / 4]).max(1e-30)
    }

    /// The middle of the strongest tone among these, in Hz, and its power.
    fn strongest(&self, from: f32, to: f32) -> (f32, f32) {
        let width = RATE as f32 / TONES as f32;
        let bins = (from / width).round() as i32..=(to / width).round() as i32;
        let peak = bins
            .max_by(|a, b| self.sum(*a).total_cmp(&self.sum(*b)))
            .unwrap_or(0);
        let sum = self.sum(peak);
        let lean = (self.at(peak + 1) - self.at(peak - 1)) / sum.max(1e-30);
        ((peak as f32 + lean) * width, sum)
    }
}

/// Reads Morse code in the sound of a receiver in CW.
pub struct Decoder {
    wish: Wish,
    nodes: Vec<Node>,
    readers: Vec<Reader>,
    /// The reader whose speed fits best, and one that hears weaker signals at that speed: its text is shown.
    chosen: usize,
    fine: Reader,
    /// Whether the signal stands out so much that `fine` can look closely at uneven keying.
    is_strong: bool,
    tuner: Tuner,
    /// Turns [`CW_PITCH`] to 0 Hz.
    turn: Turn,
    slow: DecimatingFir<Complex32>,
    /// The sound at [`RATE`], and the same with the followed tone at 0 Hz. Both begin at sample `first`.
    sound: VecDeque<Complex32>,
    tuned: VecDeque<Complex32>,
    first: u64,
    /// Where the followed tone is, against [`CW_PITCH`] in Hz.
    tone: f32,
    follow: Turn,
    is_following: bool,
    /// The readers began at this sample.
    began: u64,
    /// Up to this time, in seconds since the readers began, the text is settled.
    settled: f64,
    text: String,
    /// The last word ended, so the next character follows a space.
    space: bool,
    reading: Reading,
}

/// Turns samples by a frequency.
struct Turn {
    now: Complex32,
    step: Complex32,
}

impl Turn {
    fn new(hz: f64, rate: f64) -> Self {
        let mut turn = Self {
            now: Complex32::new(1.0, 0.0),
            step: Complex32::default(),
        };
        turn.set(hz, rate);
        turn
    }

    fn set(&mut self, hz: f64, rate: f64) {
        self.step = Complex32::from_polar(1.0, (std::f64::consts::TAU * hz / rate) as f32);
    }

    fn next(&mut self) -> Complex32 {
        let now = self.now;
        self.now *= self.step;
        // Close enough to 1 to get by without a root.
        self.now *= 1.5 - 0.5 * self.now.norm_sqr();
        now
    }
}

impl Default for Decoder {
    fn default() -> Self {
        Self::new()
    }
}

impl Decoder {
    pub fn new() -> Self {
        Self::with(Wish::default())
    }

    pub fn with(wish: Wish) -> Self {
        let nodes = tree();
        Self {
            readers: readers(nodes.len(), &wish),
            fine: fine_reader(SPEEDS.0, false, 0, nodes.len(), &wish),
            wish,
            is_strong: false,
            nodes,
            chosen: 0,
            tuner: Tuner::new(),
            turn: Turn::new(-CW_PITCH, AUDIO_RATE as f64),
            slow: DecimatingFir::new(
                lowpass_taps(AUDIO_RATE as f32, 480.0, 250.0),
                AUDIO_RATE as usize / RATE,
            ),
            sound: VecDeque::new(),
            tuned: VecDeque::new(),
            first: 0,
            tone: 0.0,
            follow: Turn::new(0.0, RATE as f64),
            is_following: false,
            began: 0,
            settled: 0.0,
            text: String::new(),
            space: false,
            reading: Reading::default(),
        }
    }

    /// Reads in another way from now on. What was read stays.
    pub fn set(&mut self, wish: Wish) {
        if self.wish == wish {
            return;
        }
        let is_only_strictness = Wish {
            squelch: wish.squelch,
            ..self.wish
        } == wish;
        self.wish = wish;
        if is_only_strictness {
            let least = LEAST * wish.strictness();
            let readers = self.readers.iter_mut().chain([&mut self.fine]);
            readers.for_each(|r| r.least = least);
            return;
        }
        self.settle(f64::INFINITY);
        self.space = true;
        self.start_at(self.first + self.sound.len() as u64);
        self.is_following = false;
    }

    /// What was read so far.
    pub fn reading(&self) -> &Reading {
        &self.reading
    }

    /// Forgets the text but keeps listening.
    pub fn clear(&mut self) {
        self.settled = self.now();
        self.text.clear();
        self.space = false;
        self.show();
    }

    /// Another signal follows, on a new line.
    pub fn retune(&mut self) {
        if !self.is_following {
            return;
        }
        // Reads what it has not looked at yet.
        self.hear(&vec![Complex32::default(); RATE * 3 / 2]);
        self.settle(f64::INFINITY);
        self.break_line();
        self.tuner = Tuner::new();
        self.is_following = false;
        (self.sound, self.tuned) = (VecDeque::new(), VecDeque::new());
        self.start_at(self.first);
        self.show();
    }

    /// Seconds since the readers began.
    fn now(&self) -> f64 {
        (self.first + self.sound.len() as u64 - self.began) as f64 / RATE as f64
    }

    fn break_line(&mut self) {
        if !self.text.is_empty() && !self.text.ends_with('\n') {
            self.text.push('\n');
        }
        self.space = false;
    }

    /// Lets new readers begin with this sample.
    fn start_at(&mut self, sample: u64) {
        while self.first < sample && self.sound.pop_front().is_some() {
            self.tuned.pop_front();
            self.first += 1;
        }
        self.began = self.first;
        self.settled = 0.0;
        self.readers = readers(self.nodes.len(), &self.wish);
        self.chosen = 0;
        self.fine = fine_reader(SPEEDS.0, self.is_strong, 0, self.nodes.len(), &self.wish);
    }

    /// Takes sound at [`AUDIO_RATE`], as the receiver has it before squelch and gain.
    pub fn process(&mut self, sound: &[f32]) {
        let turned: Vec<Complex32> = sound.iter().map(|x| self.turn.next() * *x).collect();
        let mut slow = Vec::new();
        self.slow.process(&turned, &mut slow);
        self.hear(&slow);
    }

    /// Takes a part of the band around the tone, at [`RATE`].
    pub(super) fn hear(&mut self, slow: &[Complex32]) {
        for x in slow {
            self.sound.push_back(*x);
            self.tuned.push_back(x * self.follow.next());
            let count = self.first + self.sound.len() as u64;
            if count.is_multiple_of(EVERY as u64) {
                self.look();
            }
        }
    }

    fn look(&mut self) {
        if self.sound.len() >= TONES {
            let last = self.sound.iter().skip(self.sound.len() - TONES).copied();
            self.tuner.hear(last);
            self.follow_tone();
        }
        let first = self.first - self.began;
        for reader in &mut self.readers {
            reader.hear(&self.tuned, first, &self.nodes);
        }
        self.choose();
        self.fine.hear(&self.tuned, first, &self.nodes);
        self.settle(self.now() - SETTLED);
        self.show();
        let kept = (KEPT * RATE as f64) as usize;
        if self.sound.len() > kept {
            let old = self.sound.len() - kept;
            self.sound.drain(..old);
            self.tuned.drain(..old);
            self.first += old as u64;
        }
    }

    fn follow_tone(&mut self) {
        let reach = self.wish.reach.min(REACH);
        let (mut tone, power) = self.tuner.strongest(-reach, reach);
        // Some beacons, such as the lower one of QO-100, never go off but send the pauses lower.
        let upper = self.tuner.strongest(tone + SHIFT - 8.0, tone + SHIFT + 8.0);
        let over_noise = power / self.tuner.noise();
        let is_pause = over_noise > 100.0 && tone + SHIFT < reach && upper.1 > 0.2 * power;
        if is_pause {
            tone = upper.0;
        }
        if !self.is_following {
            self.is_following = true;
            return self.go_to(tone, is_pause);
        }
        let (near, near_power) = self.tuner.strongest(self.tone - 8.0, self.tone + 8.0);
        let is_long_pause = (self.tone - SHIFT - tone).abs() < 12.0;
        if over_noise > 6.0
            && (tone - self.tone).abs() > 12.0
            && (is_pause || power > 4.0 * near_power)
            && !is_long_pause
        {
            return self.go_to(tone, is_pause);
        }
        // It may drift.
        if self.readers[self.chosen].is_signal() {
            self.tone += (near - self.tone) * 0.15;
            self.follow.set(-self.tone as f64, RATE as f64);
        }
    }

    /// Reads another tone, beginning where the text ends that was read on the last one.
    /// With `anew`, what is not settled yet is read again too, because the last tone was the wrong one.
    fn go_to(&mut self, tone: f32, anew: bool) {
        let signs = match anew {
            true => Vec::new(),
            false => self.signs(),
        };
        let end = signs.last().map_or(self.settled, |s| s.to + 0.1);
        let had_text = !signs.is_empty();
        if had_text {
            self.settle(f64::INFINITY);
            self.space = true;
        }
        self.start_at(self.began + (end * RATE as f64) as u64);
        self.tone = tone;
        self.follow = Turn::new(-tone as f64, RATE as f64);
        self.tuned = self.sound.iter().map(|x| x * self.follow.next()).collect();
    }

    /// Shows the speed that explains the sound best. The present one is kept unless another is clearly better.
    fn choose(&mut self) {
        let best = (0..self.readers.len())
            .max_by(|a, b| self.readers[*a].gain.total_cmp(&self.readers[*b].gain))
            .unwrap_or(0);
        // With a single speed it is the only one.
        let mut changed = self.fine.speed != self.readers[self.chosen].speed;
        changed |= self.readers[best].gain > self.readers[self.chosen].gain + 4.0;
        if changed {
            self.chosen = best;
        }
        let strength = self.readers[self.chosen].strength();
        if strength > STRONG * 1.15 && !self.is_strong || strength < STRONG && self.is_strong {
            self.is_strong = !self.is_strong;
            changed = true;
        }
        if changed {
            // It reads again what is still known.
            let first = self.first - self.began;
            let speed = self.readers[self.chosen].speed;
            self.fine = fine_reader(speed, self.is_strong, first, self.nodes.len(), &self.wish);
        }
    }

    /// What is not settled yet, without words that noise explains nearly as well.
    fn signs(&self) -> Vec<Sign> {
        let mut signs = self.fine.signs(self.settled, &self.nodes);
        let mut goes_on = !self.space && !self.text.is_empty();
        let mut at = 0;
        while at < signs.len() {
            let ends = signs[at..].iter().position(|s| s.ends_word);
            let end = ends.map_or(signs.len(), |i| at + i + 1);
            let gain: f32 = signs[at..end].iter().map(|s| s.gain).sum();
            if goes_on || gain > DOUBT * self.wish.strictness() {
                at = end;
            } else {
                signs.drain(at..end);
            }
            goes_on = false;
        }
        signs
    }

    /// Makes the text final up to this time.
    fn settle(&mut self, until: f64) {
        for sign in self.signs().iter().take_while(|s| s.to < until) {
            self.settled = sign.to;
            append(&mut self.text, &mut self.space, sign);
        }
        if self.text.len() > LONGEST {
            let cut = self.text.len() - LONGEST * 3 / 4;
            self.text.drain(..cut);
        }
    }

    fn show(&mut self) {
        let signs = self.signs();
        let mut text = self.text.clone();
        let mut space = self.space;
        for sign in &signs {
            append(&mut text, &mut space, sign);
        }
        let is_read = !signs.is_empty();
        // In a long pause the strength is not known any more.
        let is_sent = (signs.last()).is_some_and(|s| s.to > self.now() - f64::from(AHEAD) - 1.0);
        self.reading = Reading {
            settled: self.text.len(),
            speed: match is_read {
                true => speed(&signs).or(self.reading.speed),
                false => None,
            },
            beside: is_read.then_some(self.tone),
            snr: match is_sent {
                true => Some(self.fine.snr()),
                false => self.reading.snr.filter(|_| is_read),
            },
            text,
        };
    }
}

fn readers(nodes: usize, wish: &Wish) -> Vec<Reader> {
    if let Some(speed) = wish.speed {
        let speed = speed.clamp(SPEEDS.0, SPEEDS.1);
        return vec![Reader::new(speed, SMOOTH, 0, nodes, wish)];
    }
    std::iter::successors(Some(SPEEDS.0), |s| Some(s * SPEED_STEP))
        .take_while(|s| *s <= SPEEDS.1)
        .map(|s| Reader::new(s, SMOOTH, 0, nodes, wish))
        .collect()
}

fn fine_reader(speed: f32, is_strong: bool, origin: u64, nodes: usize, wish: &Wish) -> Reader {
    let part = if is_strong { 0.4 } else { 0.8 };
    Reader::new(speed, part * 1.2 / speed, origin, nodes, wish)
}

fn append(text: &mut String, space: &mut bool, sign: &Sign) {
    if *space && !text.is_empty() && !text.ends_with('\n') {
        text.push(' ');
    }
    text.push_str(sign.sign);
    *space = sign.ends_word;
}

/// The speed at which these characters were sent, in words per minute.
fn speed(signs: &[Sign]) -> Option<f32> {
    let (mut dots, mut seconds) = (0, 0.0);
    for sign in signs {
        let codes = CODES.iter().chain(&SIGNALS);
        let code = codes.into_iter().find(|c| c.0 == sign.sign)?.1;
        let marks: usize = code.bytes().map(|b| if b == b'-' { 3 } else { 1 }).sum();
        dots += marks + code.len() - 1;
        seconds += sign.to - sign.from;
    }
    (dots >= 10).then_some((1.2 * dots as f64 / seconds) as f32)
}

#[cfg(test)]
mod tests {
    use super::super::key;
    use super::*;

    /// Always the same noise.
    struct Noise(u64);

    impl Noise {
        fn even(&mut self) -> f32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 40) as f32 / (1u64 << 24) as f32
        }

        fn next(&mut self) -> f32 {
            let length = (-2.0 * (1.0 - self.even()).max(1e-9).ln()).sqrt();
            length * (TAU * self.even()).cos()
        }
    }

    /// A tone keyed like this. `over_noise` is the strength of the held tone against the noise in 500 Hz, in dB.
    fn sound(key: &[f32], hz: f32, over_noise: f32, seed: u64) -> Vec<f32> {
        let mut noise = Noise(seed);
        // Of all the noise at this rate, 500 Hz are one part in 48.
        let level = (0.5 * 10f32.powf(-over_noise / 10.0) * 48.0).sqrt();
        let step = hz / AUDIO_RATE as f32;
        key.iter()
            .enumerate()
            .map(|(i, k)| {
                let turned = (i as f64 * step as f64).fract() as f32;
                (k * (TAU * turned).sin() + noise.next() * level) * 0.1
            })
            .collect()
    }

    fn silence(seconds: f32) -> Vec<f32> {
        vec![0.0; (seconds * AUDIO_RATE as f32) as usize]
    }

    fn read(sound: &[f32]) -> Decoder {
        let mut decoder = Decoder::new();
        for block in sound.chunks(960) {
            decoder.process(block);
        }
        decoder
    }

    /// Keys like a person: every mark and pause is a little too long or too short.
    fn by_hand(text: &str, speed: f32, uneven: f32, seed: u64) -> Vec<f32> {
        let mut noise = Noise(seed);
        let even = key(text, speed);
        let mut key = Vec::new();
        for part in even.chunk_by(|a, b| (*a > 0.5) == (*b > 0.5)) {
            let dot = AUDIO_RATE as f32 * 1.2 / speed;
            let change = (noise.next().clamp(-2.0, 2.0) * uneven * dot) as isize;
            let length = (part.len() as isize + change).max(1) as usize;
            key.extend((0..length).map(|i| part[i * part.len() / length]));
        }
        key
    }

    /// Changes needed to make one text out of the other.
    fn mistakes(a: &str, b: &str) -> usize {
        let b: Vec<char> = b.chars().collect();
        let mut row: Vec<usize> = (0..=b.len()).collect();
        for (i, x) in a.chars().enumerate() {
            let mut before = row[0];
            row[0] = i + 1;
            for (j, y) in b.iter().enumerate() {
                let new = (before + usize::from(x != *y)).min(row[j] + 1);
                before = row[j + 1];
                row[j + 1] = new.min(before + 1);
            }
        }
        row[b.len()]
    }

    const TEXT: &str =
        "CQ CQ DE Q1ABC Q1ABC K Q1ABC DE Q2XYZ GM UR RST 579 = NAME MARIA QTH LONDON 73";

    /// The text with this many dB over the noise in 500 Hz.
    fn copy(key: &[f32], hz: f32, over_noise: f32) -> Reading {
        let all = [silence(1.0), key.to_vec(), silence(3.0)].concat();
        read(&sound(&all, hz, over_noise, 77)).reading().clone()
    }

    #[test]
    fn reads_every_speed_beside_the_frequency() {
        for (speed, hz) in [(12.0, 700.0), (20.0, 520.0), (28.0, 900.0), (40.0, 760.0)] {
            let reading = copy(&key(TEXT, speed), hz, 20.0);
            assert_eq!(reading.text, TEXT, "{speed}");
        }
    }

    #[test]
    fn tells_speed_and_tone_while_it_reads() {
        let decoder = read(&sound(&key(TEXT, 20.0), 640.0, 20.0, 3));
        let reading = decoder.reading();
        assert!((reading.speed.unwrap() - 20.0).abs() < 1.0, "{reading:?}");
        assert!((reading.beside.unwrap() + 60.0).abs() < 3.0, "{reading:?}");
        assert!(reading.settled < reading.text.len(), "{reading:?}");
    }

    #[test]
    fn reads_weak_signals() {
        for speed in [12.0, 20.0, 28.0] {
            let reading = copy(&key(TEXT, speed), 700.0, 3.0);
            let wrong = mistakes(&reading.text, TEXT);
            assert!(wrong <= 3, "{speed}: {wrong} wrong in {reading:?}");
        }
    }

    #[test]
    fn reads_uneven_keying() {
        for uneven in [0.1, 0.2] {
            let reading = copy(&by_hand(TEXT, 18.0, uneven, 5), 640.0, 15.0);
            let wrong = mistakes(&reading.text, TEXT);
            assert!(wrong <= 3, "{uneven}: {wrong} wrong in {reading:?}");
        }
    }

    #[test]
    fn follows_the_next_station_and_another_speed() {
        let first = sound(&key("CQ CQ DE Q1ABC Q1ABC K", 24.0), 650.0, 20.0, 5);
        let second = sound(&key("Q1ABC DE Q2XYZ Q2XYZ K", 16.0), 800.0, 20.0, 6);
        let pause = |seed| sound(&silence(2.0), 700.0, 20.0, seed);
        let decoder = read(&[pause(1), first, pause(2), second, pause(3)].concat());
        let text = &decoder.reading().text;
        let wrong = mistakes(text, "CQ CQ DE Q1ABC Q1ABC K Q1ABC DE Q2XYZ Q2XYZ K");
        assert!(wrong <= 2, "{text}");
    }

    #[test]
    fn reads_a_beacon_that_sends_the_pauses_lower() {
        let key = [
            silence(1.0),
            key("HI HI DE Q0ABC BEACON", 14.0),
            silence(3.0),
        ]
        .concat();
        let pauses: Vec<f32> = key.iter().map(|k| 1.0 - k).collect();
        let marks = sound(&key, 900.0, 25.0, 8);
        let both: Vec<f32> = (marks.iter().zip(sound(&pauses, 500.0, 25.0, 9)))
            .map(|(a, b)| a + b)
            .collect();
        let text = read(&both).reading().text.clone();
        let wrong = mistakes(&text, "HI HI DE Q0ABC BEACON");
        assert!(wrong <= 2, "{text}");
    }

    #[test]
    fn finds_nothing_in_noise_and_a_steady_tone() {
        for seed in 1..4 {
            let noise = read(&sound(&silence(30.0), 700.0, 0.0, seed * 991));
            assert!(noise.reading().text.len() < 3, "{:?}", noise.reading());
        }
        let tone = read(&sound(&vec![1.0; 48_000 * 20], 700.0, 20.0, 4));
        assert!(tone.reading().text.len() < 3, "{:?}", tone.reading());
    }

    #[test]
    fn begins_a_new_line_for_another_signal_and_forgets() {
        let mut decoder = read(&sound(&key("TEST DE Q1ABC", 20.0), 700.0, 20.0, 5));
        decoder.retune();
        for block in sound(&key("QRZ DE Q2XYZ", 20.0), 700.0, 20.0, 6).chunks(960) {
            decoder.process(block);
        }
        decoder.process(&silence(3.0));
        assert_eq!(decoder.reading().text, "TEST DE Q1ABC\nQRZ DE Q2XYZ");
        decoder.clear();
        assert_eq!(decoder.reading().text, "");
    }

    #[test]
    fn measures_the_strength_of_the_tone() {
        // 500 Hz are a fifth of the 2500 Hz that count.
        for over_noise in [3.0, 10.0, 17.0] {
            let reading = {
                let all = [silence(1.0), key(TEXT, 20.0)].concat();
                read(&sound(&all, 700.0, over_noise, 9)).reading().clone()
            };
            let snr = reading.snr.unwrap() + 7.0;
            assert!((snr - over_noise).abs() < 2.5, "{over_noise} {snr}");
        }
    }

    fn read_as(wish: Wish, sound: &[f32]) -> Reading {
        let mut decoder = Decoder::with(wish);
        sound.chunks(960).for_each(|block| decoder.process(block));
        decoder.reading().clone()
    }

    #[test]
    fn stays_at_a_speed() {
        let locked = |speed| Wish {
            speed: Some(speed),
            ..Default::default()
        };
        let all = [key(TEXT, 25.0), silence(3.0)].concat();
        let sound = sound(&all, 700.0, 15.0, 21);
        let right = read_as(locked(25.0), &sound);
        assert_eq!(right.text, TEXT);
        let wrong = read_as(locked(8.0), &sound);
        assert!(mistakes(&wrong.text, TEXT) > 30, "{wrong:?}");
        // Another wish while it reads keeps the text.
        let mut decoder = read(&sound);
        decoder.set(locked(12.0));
        assert_eq!(decoder.reading().text.trim(), TEXT);
    }

    #[test]
    fn squelch_decides_what_is_noise() {
        let open = Wish {
            squelch: 0.0,
            ..Default::default()
        };
        let closed = Wish {
            squelch: 1.0,
            ..Default::default()
        };
        let lost = sound(&key(TEXT, 20.0), 700.0, -2.0, 5);
        let usual = read_as(Wish::default(), &lost).text;
        assert!(read_as(open, &lost).text.len() > usual.len(), "{usual}");
        let weak = sound(&key(TEXT, 20.0), 700.0, 2.0, 5);
        assert!(read_as(closed, &weak).text.len() < 5);
        let strong = sound(&key(TEXT, 20.0), 700.0, 20.0, 5);
        assert!(read_as(closed, &strong).text.len() > 60);
    }

    #[test]
    fn looks_only_as_far_as_wished() {
        let near = sound(&key("TEST DE Q1ABC", 20.0), 710.0, 15.0, 3);
        let far = sound(&key("QRZ QRZ QRZ DE Q2XYZ", 22.0), 900.0, 25.0, 4);
        let end = near.len().min(far.len());
        let both: Vec<f32> = (near.iter().zip(&far)).map(|(a, b)| a + b).collect();
        let wish = Wish {
            reach: 40.0,
            ..Default::default()
        };
        let all = [
            both,
            near[end..].to_vec(),
            sound(&silence(3.0), 700.0, 15.0, 6),
        ]
        .concat();
        let text = read_as(wish, &all).text;
        assert!(mistakes(&text, "TEST DE Q1ABC") < 2, "{text}");
    }

    /// What can be chosen for the key still has to be read on the other side.
    #[test]
    fn reads_every_style() {
        use super::super::{Style, key_with};
        let even = Style::new(20.0);
        for style in [
            Style {
                spacing: 12.0,
                ..even
            },
            Style {
                weight: 58.0,
                ..even
            },
            Style {
                weight: 42.0,
                ..even
            },
            Style {
                first_ms: 30.0,
                compensation_ms: 8.0,
                ..even
            },
            Style::new(48.0),
        ] {
            let reading = copy(&key_with(TEXT, &style), 700.0, 20.0);
            let letters = |text: &str| text.replace(' ', "");
            let wrong = mistakes(&letters(&reading.text), &letters(TEXT));
            assert!(wrong <= 1, "{style:?} {reading:?}");
        }
    }

    #[test]
    fn all_codes_are_different() {
        let mut codes: Vec<_> = CODES.iter().filter(|c| c.0 != "(").map(|c| c.1).collect();
        codes.extend(SIGNALS.map(|s| s.1));
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), CODES.len() - 1 + SIGNALS.len());
    }
}
