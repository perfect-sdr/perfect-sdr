// SPDX-License-Identifier: MPL-2.0
// Makes the sound of the station large again, plays it, and records it.

const RATE = 48000;
const STEPS = [7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66, 73, 80, 88, 97, 107, 118, 130, 143, 157, 173,
  190, 209, 230, 253, 279, 307, 337, 371, 408, 449, 494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272, 2499,
  2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493, 10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385,
  24623, 27086, 29794, 32767];
const TURNS = [-1, -1, -1, -1, 2, 4, 6, 8];
/** Longest recording in seconds. It is kept in memory. */
const LONGEST = 3600;

/** Reads the waves of a message: `{every, samples}`, 16 bits each. IMA ADPCM, every block says where it begins. */
export function waves(view) {
  const all = [];
  for (let at = 4; at + 6 <= view.byteLength;) {
    const every = view.getUint8(at), count = view.getUint16(at + 4, true);
    let step = Math.min(view.getUint8(at + 1), 88), value = view.getInt16(at + 2, true);
    at += 6;
    if (every === 0) {
      all.push({ every, count });
      continue;
    }
    const samples = new Int16Array(count * 2);
    for (let i = 0; i < samples.length; i++) {
      const pair = view.getUint8(at + (i >> 1)), code = i & 1 ? pair >> 4 : pair & 15, size = STEPS[step];
      let change = size >> 3;
      if (code & 4) change += size;
      if (code & 2) change += size >> 1;
      if (code & 1) change += size >> 2;
      value = Math.max(-32768, Math.min(32767, code & 8 ? value - change : value + change));
      step = Math.max(0, Math.min(88, step + TURNS[code & 7]));
      samples[i] = value;
    }
    at += count;
    all.push({ every, samples });
  }
  return all;
}

/** Puts samples between the ones that were sent, without new tones above them. */
class Smoother {
  constructor(every) {
    this.every = every;
    this.reach = 24;
    const count = this.reach * every, middle = (count - 1) / 2;
    this.taps = Float32Array.from({ length: count }, (_, i) => {
      const x = (i - middle) / every * 0.92, w = i / (count - 1) * 2 * Math.PI;
      const sinc = x === 0 ? 1 : Math.sin(Math.PI * x) / (Math.PI * x);
      return 0.92 * sinc * (0.42 - 0.5 * Math.cos(w) + 0.08 * Math.cos(2 * w)) / 32768;
    });
    this.past = new Float32Array(this.reach);
  }

  make(samples) {
    const { every, reach, taps } = this;
    const line = new Float32Array(reach + samples.length);
    line.set(this.past);
    line.set(samples, reach);
    this.past = line.slice(-reach);
    const out = new Float32Array(samples.length * every);
    for (let i = 0; i < samples.length; i++) {
      for (let part = 0; part < every; part++) {
        let sum = 0;
        for (let tap = part, from = reach + i; tap < taps.length; tap += every) sum += taps[tap] * line[from--];
        out[i * every + part] = sum;
      }
    }
    return out;
  }
}

export class Player {
  constructor() {
    this.volume = 0.7;
    /** -1 is only the left ear, 1 only the right one. Counts from the next start. */
    this.side = 0;
    /** Seconds that are kept ready. Grows if the network is uneven. */
    this.lead = 0.16;
    this.every = 4;
    this.tape = null;
  }

  get on() {
    return this.context !== undefined;
  }

  /** Browsers allow it only when somebody presses something. */
  start() {
    if (this.on) return;
    this.context = new AudioContext({ sampleRate: RATE, latencyHint: "interactive" });
    this.gain = this.context.createGain();
    let out = this.context.destination;
    if (this.side) {
      const pan = this.context.createStereoPanner();
      pan.pan.value = this.side;
      pan.connect(out);
      out = pan;
    }
    this.gain.connect(out);
    this.next = 0;
    this.smoother = null;
    this.setVolume(this.volume);
    this.context.resume();
  }

  stop() {
    this.context?.close();
    this.context = undefined;
  }

  setVolume(volume) {
    this.volume = volume;
    // Loudness is felt in steps, not in sums.
    if (this.on) this.gain.gain.setTargetAtTime(volume * volume * 1.6, this.context.currentTime, 0.02);
  }

  take(message) {
    if (!this.on) return;
    for (const wave of waves(message)) {
      const samples = wave.samples ?? new Int16Array(wave.count / this.every);
      if (wave.samples && wave.every !== this.every) {
        // Another rate would need another file.
        this.finish();
        this.every = wave.every;
      }
      this.keep(samples);
      if (this.smoother?.every !== this.every) this.smoother = new Smoother(this.every);
      this.play(this.smoother.make(samples));
    }
  }

  play(samples) {
    const context = this.context, now = context.currentTime;
    if (this.next < now + 0.01) {
      // The network was too slow. Wait a little longer from now on.
      if (this.next > 0) this.lead = Math.min(this.lead + 0.04, 0.8);
      this.next = now + this.lead;
    } else if (this.next > now + this.lead + 0.3) {
      // What was late comes all at once. Do not stay behind forever.
      return;
    }
    const buffer = context.createBuffer(1, samples.length, RATE);
    buffer.copyToChannel(samples, 0);
    const source = context.createBufferSource();
    source.buffer = buffer;
    source.connect(this.gain);
    source.start(this.next);
    this.next += samples.length / RATE;
  }

  /** `done` gets the file and the seconds. */
  record(facts, done) {
    this.tape = { facts, done, parts: [], count: 0, begun: new Date() };
  }

  /** Seconds that are recorded. */
  get recorded() {
    return this.tape ? this.tape.count * this.every / RATE : 0;
  }

  keep(samples) {
    if (!this.tape) return;
    this.tape.parts.push(samples);
    this.tape.count += samples.length;
    if (this.recorded > LONGEST) this.finish();
  }

  finish() {
    const tape = this.tape;
    this.tape = null;
    if (tape?.count) tape.done(wav(tape, RATE / this.every), tape.begun);
  }
}

/** A WAV file with what, when and where in it. */
function wav(tape, rate) {
  const text = new TextEncoder(), notes = [];
  const facts = { ...tape.facts, ICRD: tape.begun.toISOString() };
  for (const [name, fact] of Object.entries(facts)) {
    const bytes = text.encode(fact + "\0"), size = new Uint8Array(new Uint32Array([bytes.length]).buffer);
    notes.push(text.encode(name), size, bytes, new Uint8Array(bytes.length & 1));
  }
  const noted = notes.reduce((sum, n) => sum + n.length, 4), data = tape.count * 2;
  const head = new DataView(new ArrayBuffer(56));
  const put = (at, word) => text.encode(word).forEach((b, i) => head.setUint8(at + i, b));
  put(0, "RIFF");
  head.setUint32(4, 48 + noted + 8 + data, true);
  put(8, "WAVEfmt ");
  head.setUint32(16, 16, true);
  head.setUint16(20, 1, true);
  head.setUint16(22, 1, true);
  head.setUint32(24, rate, true);
  head.setUint32(28, rate * 2, true);
  head.setUint16(32, 2, true);
  head.setUint16(34, 16, true);
  put(36, "LIST");
  head.setUint32(40, noted, true);
  put(44, "INFO");
  const list = new Uint8Array(head.buffer, 0, 48);
  const begin = new DataView(new ArrayBuffer(8));
  text.encode("data").forEach((b, i) => begin.setUint8(i, b));
  begin.setUint32(4, data, true);
  return new Blob([list, ...notes, begin, ...tape.parts], { type: "audio/wav" });
}
