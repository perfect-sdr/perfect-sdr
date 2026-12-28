// SPDX-License-Identifier: MPL-2.0
// Several stations at once: where they are, who hears a frequency best, and which callsigns each of them reads.

import { drawMap, loadLand, place } from "./map.js";
import { accent, khz, remember, remembered, strength, utc } from "./shared.js";
import { Player } from "./sound.js";
import "./more-words.js";
import { choose, t } from "./words.js";

const $ = (id) => document.getElementById(id);
const make = (name, text, more) => Object.assign(document.createElement(name), { textContent: text ?? "" }, more);
const MODES = ["LSB", "USB", "CW", "AM", "NFM", "WFM"];
const saved = remembered();
const link = new URLSearchParams(location.hash.slice(1));
const wish = { frequency: parseFloat(link.get("f")) * 1e3 || 0, mode: MODES.includes(link.get("m")) ? link.get("m") : "" };
let own, stations = [], ears = [], both = false, volume = saved.volume ?? 0.7, spots = [], onlyShared = false;

const fetched = async (path) => {
  const answer = await fetch(path, { cache: "no-store" });
  if (!answer.ok) throw new Error(answer.status);
  return answer.json();
};

/** This station looks like the others. */
async function look() {
  if (document.hidden) return;
  try {
    const [now, read, others] = await Promise.all([fetched("/now.json"), fetched("/decodes.json?ask=1"), fetched("/stations.json?read=1")]);
    own = await fetched("/station.json");
    const bands = own.bands.map((b, i) => ({ ...b, signals: now.bands[i]?.signals ?? [] }));
    const me = { ...own, name: own.title, link: "/", km: null, is_there: true, bands, heard: read.bands.flatMap((b) => b.decodes) };
    stations = [me, ...others.stations];
    if (!wish.frequency) {
      const first = own.bands.find((b) => b.first && b.active) ?? own.bands.find((b) => b.active) ?? own.bands[0];
      [wish.frequency, wish.mode] = [first.frequency, first.mode];
    }
    wish.mode ||= "USB";
    show();
  } catch {
    say(t("The station does not answer. This page tries again by itself."));
  }
}

function say(text) {
  $("notice").textContent = text;
  $("notice").hidden = !text;
}

const bandOf = (s) => s.bands.findIndex((b) => b.active && wish.frequency >= b.low && wish.frequency <= b.high);

/** How far the signal there is above the noise, in dB. */
function above(s) {
  const near = wish.mode === "CW" ? 300 : 1500, signals = s.bands[bandOf(s)]?.signals ?? [];
  return Math.max(0, ...signals.filter((x) => Math.abs(x.frequency - wish.frequency) < near).map((x) => x.above));
}

// Listening.

/** One station that is heard, in both ears or in one of them. */
class Ear {
  constructor(i, side) {
    this.i = i;
    this.player = new Player();
    this.player.side = side;
    this.player.volume = volume;
    this.player.start();
    this.tries = 0;
    this.connect(bandOf(stations[i]));
  }

  end() {
    clearTimeout(this.again);
    this.socket?.close();
    this.socket = null;
    this.player.stop();
    ears = ears.filter((ear) => ear !== this);
    show();
  }

  refuse(words = "{} can only be heard on its own page.") {
    this.end();
    say(t(words, stations[this.i].name));
  }

  connect(band) {
    clearTimeout(this.again);
    this.socket?.close();
    this.band = band;
    const s = stations[this.i], base = new URL(s.link, location.href);
    const site = this.i ? `&site=${encodeURIComponent(location.hostname)}` : "";
    // A browser lets no page with encryption listen to one without.
    if (location.protocol === "https:" && base.protocol === "http:") return setTimeout(() => this.refuse());
    const mine = this.socket = new WebSocket(`${base.protocol === "https:" ? "wss" : "ws"}://${base.host}${base.pathname}listen?band=${band}${site}`);
    let opened = false;
    mine.binaryType = "arraybuffer";
    mine.onopen = () => {
      opened = true;
      this.send();
    };
    mine.onmessage = ({ data }) => {
      if (mine !== this.socket) return;
      if (typeof data !== "string") {
        const view = new DataView(data);
        if (view.getUint8(0) !== 1) return;
        this.tries = 0;
        this.player.take(view);
        this.level = strength(view.getInt16(2, true) / 10, wish.frequency, s.bands[band]?.is_measured);
        const shown = $("all").children[this.i]?.querySelector("output");
        if (shown) shown.textContent = this.level;
        return;
      }
      const message = JSON.parse(data);
      if (message.type === "moved") return this.connect(message.band);
      if (message.type === "away") this.refuse(message.why === "full" || message.why === "kept" ? "{} is full." : undefined);
    };
    mine.onclose = () => {
      if (mine !== this.socket) return;
      if (!opened && this.tries++ > 1 || this.tries > 4) return this.refuse();
      this.again = setTimeout(() => this.connect(Math.max(bandOf(stations[this.i]), 0)), 700);
    };
  }

  send() {
    if (this.socket?.readyState !== WebSocket.OPEN) return;
    this.socket.send(JSON.stringify({ frequency: wish.frequency, mode: wish.mode, sound: true, agc: "medium", look: null }));
  }

  /** After the frequency has changed. */
  follow() {
    const band = bandOf(stations[this.i]);
    if (band < 0) this.end();
    else if (band !== this.band) this.connect(band);
    else this.send();
  }
}

function hear(i) {
  const s = stations[i], old = ears.find((ear) => ear.i === i);
  if (!s || bandOf(s) < 0) return say(t("{} does not have this frequency now.", s?.name ?? ""));
  say("");
  if (old) return old.end();
  if (!both) ears.forEach((ear) => ear.end());
  // The first one stays where it is, so that the ear always knows it again.
  if (ears.length > 1) ears.find((ear) => ear.player.side > 0).end();
  ears.push(new Ear(i, !both ? 0 : ears[0]?.player.side < 0 ? 1 : -1));
  show();
}

function stop() {
  for (const ear of [...ears]) ear.end();
}

/** From one station in both ears to one in each, or back. */
function split() {
  both = !both;
  const first = ears.find((ear) => ear.player.side <= 0)?.i ?? ears[0]?.i;
  stop();
  if (first !== undefined) hear(first);
  show();
}

function tune(frequency, mode) {
  if (!(frequency > 0)) return show();
  [wish.frequency, wish.mode] = [frequency, mode ?? wish.mode];
  history.replaceState(null, "", "#" + new URLSearchParams({ f: +khz(frequency, 3), m: wish.mode }));
  for (const ear of [...ears]) ear.follow();
  show();
}

// What is on the page.

function show() {
  if (document.activeElement !== $("frequency")) $("frequency").value = khz(wish.frequency, 3).replace(/\.?0+$/, "");
  $("mode").value = wish.mode;
  $("stop").hidden = !ears.length;
  $("both").setAttribute("aria-pressed", both);
  const focused = $("all").contains(document.activeElement) ? [...$("all").querySelectorAll("button")].indexOf(document.activeElement) : -1;
  // They keep their places, so that the keys always mean the same.
  const best = Math.max(0, ...stations.map(above));
  $("all").replaceChildren(...stations.map((s, i) => {
    const line = make("div"), button = make("button"), has = bandOf(s) >= 0, signal = has ? above(s) : 0;
    const ear = ears.find((e) => e.i === i);
    line.className = ear ? "on" : "";
    button.setAttribute("aria-pressed", !!ear);
    button.disabled = !has;
    button.append(make("kbd", i < 9 ? i + 1 : ""), make("b", s.name));
    if (signal) {
      button.append(make("small", signal === best && best > 0 && stations.length > 1 ? t("Best signal here") : `+${Math.round(signal)} dB`));
      const bar = make("i");
      bar.style.width = Math.min(signal, 60) + "px";
      button.append(bar);
    } else button.append(make("small", !s.is_there ? t("Not known whether it is on") : has ? t("Has this frequency") : s.bands.filter((b) => b.active).map((b) => b.name).join(", ")));
    if (ear?.player.side) button.append(make("em", t(ear.player.side < 0 ? "Left" : "Right")));
    if (ear) button.append(make("output", ear.level));
    button.onclick = () => hear(i);
    const page = make("a", t("Page"), { href: s.link + (has ? "#" + new URLSearchParams({ f: +khz(wish.frequency, 3), m: wish.mode }) : ""), rel: "noopener" });
    page.setAttribute("aria-label", `${t("Page")}, ${s.name}`);
    line.append(button, page);
    return line;
  }));
  if (focused >= 0) $("all").querySelectorAll("button")[focused]?.focus();
  showCalls();
  draw();
}

/** Each callsign with how well every station has read it, the newest first. */
function gather() {
  const calls = new Map();
  stations.forEach((s, i) => {
    for (const d of s.heard ?? []) {
      if (!d.from) continue;
      const call = calls.get(d.from) ?? { from: d.from, at: [], time: 0 };
      call.grid = d.grid ?? call.grid;
      call.country = d.country ?? call.country;
      if (d.time >= call.time) [call.time, call.dial] = [d.time, d.dial];
      if (!(call.at[i]?.time > d.time)) call.at[i] = { snr: d.snr, time: d.time };
      calls.set(d.from, call);
    }
  });
  return [...calls.values()].sort((a, b) => b.time - a.time);
}

function showCalls() {
  const all = gather(), count = (c) => c.at.filter(Boolean).length;
  const reading = stations.map((s, i) => [s, i]).filter(([s]) => s.heard?.length);
  const rows = all.filter((c) => !onlyShared || count(c) > 1).slice(0, 60);
  $("nothing").hidden = rows.length > 0;
  $("shared").setAttribute("aria-pressed", onlyShared);
  const head = make("tr"), body = rows.map((c) => {
    const line = make("tr"), best = Math.max(...c.at.filter(Boolean).map((a) => a.snr)), name = make("th", "", { scope: "row" });
    const button = make("button", c.from, { onclick: () => tune(c.dial, "USB") });
    name.append(button, make("small", [c.country, `${khz(c.dial, 0)} kHz`, utc(c.time)].filter(Boolean).join(" · ")));
    line.append(name, ...reading.map(([, i]) => make("td", c.at[i] ? `${c.at[i].snr} dB` : "", { className: count(c) > 1 && c.at[i]?.snr === best ? "best" : "" })));
    return line;
  });
  head.append(make("th", t("Callsign"), { scope: "col" }), ...reading.map(([s]) => make("th", s.name, { scope: "col" })));
  $("calls").replaceChildren(...rows.length ? [head, ...body] : []);
}

// The map.

function draw() {
  const calls = gather().map((c) => ({ ...c, point: place(c.grid) })).filter((c) => c.point).slice(0, 200);
  spots = drawMap($("map"), stations.map((s) => ({ ...s, point: place(s.locator) })), calls, accent(), ears.map((ear) => ear.i));
  const without = stations.filter((s) => !place(s.locator)).map((s) => s.name);
  $("map").setAttribute("aria-label", t("Map with {} stations and {} callsigns", stations.length - without.length, calls.length));
  $("under").textContent = [t("{} callsigns with a known place", calls.length), without.length && t("Not on the map: {}", without.join(", "))].filter(Boolean).join(" · ");
}

$("map").onclick = (e) => {
  const near = spots.map((s) => ({ ...s, far: Math.hypot(s.x - e.offsetX, s.y - e.offsetY) })).sort((a, b) => a.far - b.far)[0];
  if (near?.far < 24) hear(near.i);
};
$("shared").onclick = () => {
  onlyShared = !onlyShared;
  showCalls();
};
$("stop").onclick = stop;
$("both").onclick = split;
$("frequency").onchange = () => tune(parseFloat($("frequency").value.replace(",", ".")) * 1e3);
$("mode").append(...MODES.map((m) => make("option", m, { value: m })));
$("mode").onchange = () => tune(wish.frequency, $("mode").value);
$("volume").value = volume * 100;
$("volume").oninput = () => {
  saved.volume = volume = $("volume").value / 100;
  for (const ear of ears) ear.player.setVolume(volume);
  remember(saved);
};
$("language").onchange = () => {
  saved.language = $("language").value;
  remember(saved);
  choose($("language").value);
  show();
};
addEventListener("keydown", (e) => {
  if (e.ctrlKey || e.metaKey || e.altKey || /INPUT|SELECT/.test(e.target.tagName)) return;
  const i = parseInt(e.key) - 1;
  if (stations[i]) hear(i);
});
new ResizeObserver(draw).observe($("map"));
document.addEventListener("visibilitychange", look);
$("language").value = choose(saved.language);
(async () => {
  try {
    await loadLand();
  } catch { /* The list works without the map. */ }
  await look();
  // The others are asked only now, and their radios may have to begin first.
  for (const wait of [3e3, 14e3]) setTimeout(look, wait);
  setInterval(look, 20e3);
})();
