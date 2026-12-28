// SPDX-License-Identifier: MPL-2.0
// Draws the band: what is there now, and below it what was there before.

import { accent } from "./shared.js";

/** As the station counts levels. 0 is closed for visitors. */
const STEP = 1.5, LOWEST = -170;
/** Position from noise to strongest, and the color. The same as in the app. */
const COLORS = [[0, 0x000000], [0.12, 0x120604], [0.32, 0x5c140a], [0.55, 0xc43e0e], [0.76, 0xf6a022], [0.9, 0xffe278], [1, 0xfffff0]];
/** From the noise to the brightest color in dB. */
const RANGE = 48;
const CLOSED = 0xff161616;

const palette = Uint32Array.from({ length: 256 }, (_, i) => {
  const at = i / 255, above = Math.max(1, COLORS.findIndex(([place]) => place >= at));
  const [[from, a], [to, b]] = [COLORS[above - 1], COLORS[above]], part = (at - from) / (to - from);
  const mix = (shift) => Math.round((a >> shift & 255) * (1 - part) + (b >> shift & 255) * part);
  return (255 << 24 | mix(0) << 16 | mix(8) << 8 | mix(16)) >>> 0;
});

/** Reads a row: `{low, high, steps}`. Differences in Rice code, see picture.rs. */
export function row(view) {
  const bits = view.getUint8(1), steps = new Uint8Array(view.getUint16(2, true));
  let at = 20 * 8, last = 0;
  const bit = () => view.getUint8(at >> 3) >> (at++ & 7) & 1;
  for (let i = 0; i < steps.length; i++) {
    let difference = 0;
    while (bit()) difference++;
    difference <<= bits;
    for (let b = 0; b < bits; b++) difference |= bit() << b;
    last += (difference >> 1) ^ -(difference & 1);
    steps[i] = last;
  }
  return { low: view.getFloat64(4, true), high: view.getFloat64(12, true), steps };
}

export class Waterfall {
  /** `share` is how much of the height the line above the waterfall gets. */
  constructor(pane, share = 0.36) {
    [this.pane, this.share] = [pane, share];
    this.trace = pane.querySelector("#trace");
    this.fall = pane.querySelector("#fall");
    this.marks = pane.querySelector("#marks");
    this.low = this.high = 0;
    this.noise = null;
    this.latest = null;
    this.smooth = null;
    this.size();
    new ResizeObserver(() => this.size()).observe(pane);
  }

  size() {
    const ratio = Math.min(devicePixelRatio || 1, 2), { clientWidth: width, clientHeight: height } = this.pane;
    if (!width || !height) return;
    this.ratio = ratio;
    this.top = Math.round(Math.min(190, height * this.share));
    const set = (canvas, top, height) => {
      canvas.style.top = top + "px";
      canvas.style.height = height + "px";
      [canvas.width, canvas.height] = [Math.round(width * ratio), Math.round(height * ratio)];
    };
    const old = this.fall.width ? copy(this.fall) : null;
    set(this.trace, 0, this.top);
    set(this.fall, this.top, height - this.top);
    set(this.marks, 0, height);
    if (old?.height) this.fall.getContext("2d").drawImage(old, 0, 0, this.fall.width, old.height);
    this.draw();
  }

  /** How many values fit. */
  get count() {
    return Math.min(this.trace.width || 512, 1024);
  }

  place(hz) {
    return (hz - this.low) / (this.high - this.low) * this.pane.clientWidth;
  }

  hz(x) {
    return this.low + x / this.pane.clientWidth * (this.high - this.low);
  }

  /** The name that is drawn here. */
  named(x, y) {
    return this.boxes?.find((b) => x >= b.from && x <= b.to && y >= b.top && y <= b.bottom)?.signal;
  }

  /** Looks at another part. What was drawn moves along. */
  look(low, high) {
    if (low === this.low && high === this.high) return;
    const { fall } = this, before = [this.low, this.high];
    [this.low, this.high] = [low, high];
    if (before[1] > before[0]) {
      const old = copy(fall), scale = (before[1] - before[0]) / (high - low);
      const context = fall.getContext("2d");
      context.clearRect(0, 0, fall.width, fall.height);
      context.drawImage(old, (before[0] - low) / (high - low) * fall.width, 0, fall.width * scale, fall.height);
    }
    this.draw();
  }

  clear() {
    this.fall.getContext("2d").clearRect(0, 0, this.fall.width, this.fall.height);
    this.latest = this.smooth = this.noise = null;
    this.draw();
  }

  add(row) {
    const { fall } = this, { low, high, steps } = row;
    const open = steps.filter((s) => s > 0).sort();
    if (open.length > 8) {
      const noise = open[Math.floor(open.length * 0.35)] * STEP + LOWEST;
      this.noise = this.noise === null || Math.abs(noise - this.noise) > 15 ? noise : this.noise + (noise - this.noise) * 0.08;
    }
    // A picture of one moment has only the line.
    if (fall.height) this.push(low, high, steps);
    const last = this.latest;
    const fits = last && this.smooth && last.low === low && last.high === high && last.steps.length === steps.length;
    this.smooth = fits ? this.smooth.map((old, i) => steps[i] ? old + (steps[i] - old) * (steps[i] > old ? 0.6 : 0.25) : 0) : Float32Array.from(steps);
    this.latest = row;
    this.drawTrace();
  }

  /** Moves everything down and draws the newest row on top. */
  push(low, high, steps) {
    const { fall } = this;
    const context = fall.getContext("2d"), thick = Math.round(this.ratio * (fall.clientHeight > 300 ? 2 : 1));
    context.drawImage(fall, 0, 0, fall.width, fall.height - thick, 0, thick, fall.width, fall.height - thick);
    const image = context.createImageData(fall.width, thick), pixels = new Uint32Array(image.data.buffer);
    const wide = (this.high - this.low) / fall.width, step = (high - low) / steps.length;
    for (let x = 0; x < fall.width; x++) {
      const i = Math.floor((this.low + (x + 0.5) * wide - low) / step);
      if (i < 0 || i >= steps.length) continue;
      const color = steps[i] ? palette[Math.max(0, Math.min(255, (steps[i] * STEP + LOWEST - this.noise + 3) / RANGE * 255 | 0))] : CLOSED;
      for (let y = 0; y < thick; y++) pixels[y * fall.width + x] = color;
    }
    context.putImageData(image, 0, 0);
  }

  draw() {
    this.drawTrace();
    this.drawMarks();
  }

  drawTrace() {
    const { trace, ratio, latest, smooth, top } = this, context = trace.getContext("2d");
    context.setTransform(ratio, 0, 0, ratio, 0, 0);
    const width = this.pane.clientWidth, height = top - 22;
    context.clearRect(0, 0, width, top);
    if (!latest || this.noise === null) return;
    const y = (db) => height - 6 - (db - this.noise + 6) / 72 * (height - 10);
    context.strokeStyle = "#262626";
    context.fillStyle = "#8d8d8d";
    context.font = "11px Roboto, system-ui, sans-serif";
    context.textAlign = "left";
    context.lineWidth = 1;
    for (let db = Math.ceil(this.noise / 20) * 20; y(db) > 12; db += 20) {
      context.beginPath();
      context.moveTo(0, y(db));
      context.lineTo(width, y(db));
      context.stroke();
      context.fillText(db + " dB", 4, y(db) - 3);
    }
    context.strokeStyle = accent();
    context.lineWidth = 1.3;
    context.beginPath();
    const step = (latest.high - latest.low) / smooth.length;
    let drawn = false;
    for (let i = 0; i < smooth.length; i++) {
      const x = this.place(latest.low + (i + 0.5) * step);
      if (!latest.steps[i]) drawn = false;
      else if (drawn) context.lineTo(x, y(smooth[i] * STEP + LOWEST));
      else {
        context.moveTo(x, y(smooth[i] * STEP + LOWEST));
        drawn = true;
      }
    }
    context.stroke();
  }

  /** The scale, the filter, and names of what is on the air. */
  drawMarks() {
    const { marks, ratio, top, filter } = this, context = marks.getContext("2d");
    const width = this.pane.clientWidth, height = this.pane.clientHeight, span = this.high - this.low;
    context.setTransform(ratio, 0, 0, ratio, 0, 0);
    context.clearRect(0, 0, width, height);
    if (!(span > 0)) return;
    context.font = "12px Roboto, system-ui, sans-serif";
    context.textAlign = "center";
    const rough = span / (width / 90), ten = 10 ** Math.floor(Math.log10(rough));
    const step = [1, 2, 5, 10].map((n) => n * ten).find((s) => s >= rough);
    context.fillStyle = "#1d1d1d";
    context.fillRect(0, top - 20, width, 20);
    context.fillStyle = "#c8c8c8";
    for (let hz = Math.ceil(this.low / step) * step; hz < this.high; hz += step) {
      const x = this.place(hz), text = (hz / 1000).toFixed(step < 1000 ? 1 : 0);
      if (x > 24 && x < width - 24) context.fillText(text, x, top - 6);
      context.fillRect(x, top - 20, 1, 4);
    }
    this.boxes = [];
    const free = [-Infinity, -Infinity];
    context.font = "11px Roboto, system-ui, sans-serif";
    const name = (line, signal, color) => {
      const x = this.place(signal.frequency);
      if (x < 0 || x > width) return;
      const wide = context.measureText(signal.name).width + 10, y = 4 + line * 19;
      if (x - wide / 2 < free[line]) return;
      free[line] = x + wide / 2 + 4;
      context.fillStyle = "#000b";
      context.fillRect(x - wide / 2, y, wide, 16);
      context.fillStyle = color;
      context.fillText(signal.name, x, y + 12);
      if (line) context.fillRect(x - 0.5, y + 16, 1, 5);
      this.boxes.push({ signal, from: x - wide / 2, to: x + wide / 2, top: y, bottom: y + 16 });
    };
    for (const signal of [...(this.names ?? [])].sort((a, b) => a.frequency - b.frequency)) name(0, signal, "#e4e4e4");
    // What the owner has written down, in the order of the band.
    for (const label of this.labels ?? []) name(1, label, accent());
    if (filter) {
      const from = this.place(filter.low), to = this.place(filter.high), x = this.place(filter.frequency);
      context.fillStyle = "#ffffff26";
      context.fillRect(from, 0, Math.max(to - from, 1), top - 20);
      context.fillStyle = "#ffffff12";
      context.fillRect(from, top, Math.max(to - from, 1), height - top);
      context.fillStyle = "#fff";
      context.fillRect(x - 0.75, 0, 1.5, top);
      context.fillStyle = "#ffffff90";
      context.fillRect(x - 0.5, top, 1, 14);
    }
  }
}

function copy(canvas) {
  const other = document.createElement("canvas");
  [other.width, other.height] = [canvas.width, canvas.height];
  if (canvas.width && canvas.height) other.getContext("2d").drawImage(canvas, 0, 0);
  return other;
}
