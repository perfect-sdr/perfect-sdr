// SPDX-License-Identifier: MPL-2.0
// The small widgets on other websites: the card of the station, the player of one frequency, and how lively the bands are.

import { drawMap, loadLand, place } from "./map.js";
import { Player } from "./sound.js";
import { embedded, facts, khz, onlyOne, stepsOf, strength, tell } from "./shared.js";
import { Waterfall, row } from "./waterfall.js";
import "./more-words.js";
import { choose, t } from "./words.js";

const $ = (id) => document.getElementById(id);
const kind = location.pathname.split("/").pop(), asked = new URLSearchParams(location.search);
/** Usual width of a mode, and how much of the band the player shows. */
const MODES = { LSB: [2700, 12e3], USB: [2700, 12e3], CW: [500, 4e3], AM: [10000, 30e3], NFM: [15000, 60e3], WFM: [180000, 600e3] };
/** Between two looks at the station. */
const PAUSE = 60e3;
/** So often there are new messages in FT8. */
const SLOT = 15e3;
let station = null, seen = 0;

function make(name, words = "", more = {}) {
  const element = Object.assign(document.createElement(name), more);
  if (words) element.textContent = words;
  return element;
}

function dress() {
  const root = document.documentElement, theme = asked.get("theme"), accent = asked.get("accent");
  const likes = matchMedia("(prefers-color-scheme: light)");
  const paint = () => root.classList.toggle("light", theme === "light" || theme === "auto" && likes.matches);
  likes.addEventListener("change", paint);
  paint();
  if (/^[0-9a-f]{6}$/i.test(accent ?? "")) {
    const [r, g, b] = [0, 2, 4].map((i) => parseInt(accent.slice(i, i + 2), 16));
    root.style.setProperty("--accent", "#" + accent);
    root.style.setProperty("--on", r * 0.3 + g * 0.59 + b * 0.11 > 140 ? "#111" : "#fff");
  }
}

function say(text) {
  $("notice").textContent = text;
  $("notice").hidden = !text;
}

const link = (parts) => "/" + (parts ? "#" + new URLSearchParams(parts) : "");
const bandNames = () => station.bands.map((b) => b.name).join(", ");

async function fetched(path) {
  const answer = await fetch(path, { cache: "no-store" });
  if (!answer.ok) throw new Error(answer.status);
  seen = Date.now();
  return answer.json();
}

function off() {
  const time = seen && new Date(seen).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  say(time ? t("The station is off the air. It was there at {}.", time) : t("The station is off the air."));
}

// The card.

function card() {
  const facts = [["Antenna", station.antenna || station.bands[0].antenna], ["Radio", station.radio], ["Computer", station.computer], ["Bands", bandNames()],
    ["Listeners", t("{} of {} places taken", station.listeners, station.places)]];
  $("more").textContent = [station.callsign, station.locator].filter(Boolean).join(" · ");
  const list = make("dl");
  for (const [name, fact] of facts.filter(([, fact]) => fact)) {
    const pair = make("div");
    pair.append(make("dt", t(name)), make("dd", fact));
    list.append(pair);
  }
  const go = make("a", t("Listen"), { className: "go", href: link(), target: "_blank", rel: "noopener" });
  $("body").replaceChildren(list, go);
}

// How lively the bands are.

async function activity() {
  const now = await fetched("/now.json");
  $("more").textContent = t("On the air now");
  $("body").replaceChildren(...now.bands.map((band, i) => {
    const signals = band.signals, count = signals?.length ?? 0;
    // Everything counts, and what is strong counts more.
    const lively = Math.min((signals ?? []).reduce((sum, s) => sum + 6 + Math.min(s.above, 40) / 3, 0), 100);
    const line = make("a", "", { className: "band", href: link({ b: i, f: station.bands[i].frequency / 1000, m: station.bands[i].mode }), target: "_blank", rel: "noopener" });
    const bar = make("span", "", { className: "bar" }), full = make("i");
    full.style.width = lively + "%";
    bar.append(full);
    const words = !signals ? t("Looking") : count ? t(count === 1 ? "1 signal" : "{} signals", count) : t("Quiet");
    line.append(make("b", band.name), bar, make("span", words, { className: "dim" }));
    return line;
  }));
  // The station looks at a band only when somebody asks, and needs a few seconds.
  if (now.bands.some((b) => !b.signals)) setTimeout(refresh, 6000);
}

// What the station reads.

async function decodes() {
  const told = await fetched("/decodes.json?ask=1&count=12");
  const all = told.bands.flatMap((band, i) => band.decodes.map((d) => ({ ...d, band: i }))).sort((a, b) => b.time - a.time);
  $("more").textContent = t("Read by the station");
  const morse = told.bands.flatMap((band, i) => band.morse.map((m) => ({ ...m, band: i }))).slice(0, 6).map((m) => {
    const line = make("a", "", { className: "decode", href: link({ b: m.band, f: m.frequency / 1000, m: "CW" }), target: "_blank", rel: "noopener" });
    const about = [m.call, `${m.frequency / 1000} kHz`, m.speed && t("{} words/min", m.speed), m.country].filter(Boolean).join(" · ");
    line.append(make("b", m.text.slice(-60)), make("span", about, { className: "dim" }));
    return line;
  });
  if (!all.length && !morse.length) return $("body").replaceChildren(make("p", t("Nothing was read yet. FT8 comes every 15 seconds."), { className: "dim" }));
  $("body").replaceChildren(...morse, ...all.slice(0, 12 - morse.length).map((d) => {
    const line = make("a", "", { className: "decode", href: link({ b: d.band, f: d.dial / 1000, m: "USB" }), target: "_blank", rel: "noopener" });
    line.append(make("b", d.text), make("span", facts(d, document.documentElement.lang), { className: "dim" }));
    return line;
  }));
}

// What comes next.

function event() {
  const next = station.events.find((e) => e.to > Date.now() / 1000), language = document.documentElement.lang;
  $("more").textContent = t("Announced");
  if (!next) return $("body").replaceChildren(make("p", t("Nothing is announced."), { className: "dim" }));
  const from = new Date(next.from * 1000), clock = { hour: "2-digit", minute: "2-digit" }, line = make("div", "", { className: "decode" });
  const when = `${from.toLocaleString(language, { weekday: "long", day: "numeric", month: "long", ...clock })}–${new Date(next.to * 1000).toLocaleTimeString(language, clock)}`;
  line.append(make("b", next.name), make("span", when, { className: "dim" }));
  if (next.text) line.append(make("span", next.text, { className: "dim" }));
  const minutes = Math.ceil((next.from - Date.now() / 1000) / 60), days = Math.floor(minutes / 1440), hours = Math.floor(minutes / 60);
  const wait = minutes <= 0 ? t("Now") : minutes < 60 ? t("In {} min", minutes) : hours < 48 ? t("In {} h {} min", hours, minutes % 60) : t("In {} days", days);
  const spot = next.frequency ? { f: next.frequency / 1000, m: next.mode } : null;
  const go = make("a", minutes <= 0 ? t("Listen") : t("To the station"), { className: "go", href: link(spot), target: "_blank", rel: "noopener" });
  const row = make("div", "", { className: "line" });
  row.append(make("b", wait, { className: "wait" }), make("span", spot ? `${khz(next.frequency, 1)} kHz ${next.mode}` : "", { className: "dim gap" }), go);
  $("body").replaceChildren(line, row);
}

// Whom the station hears.

async function map() {
  const told = await fetched("/decodes.json?ask=1&count=300");
  if (!$("map")) {
    await loadLand();
    $("body").replaceChildren(make("canvas", "", { id: "map", role: "img" }), make("p", "", { id: "under", className: "dim" }));
  }
  const calls = new Map();
  for (const d of told.bands.flatMap((b) => b.decodes)) if (d.from && place(d.grid)) calls.set(d.from, { point: place(d.grid), at: [true], km: d.km });
  const color = getComputedStyle(document.documentElement).getPropertyValue("--accent").trim();
  drawMap($("map"), [{ name: station.title, point: place(station.locator), is_there: true }], [...calls.values()], color);
  const far = Math.max(0, ...[...calls.values()].map((c) => c.km ?? 0));
  const words = [t("{} callsigns in the last hour", calls.size), far && t("the farthest {} km away", far.toLocaleString(document.documentElement.lang))];
  $("under").textContent = words.filter(Boolean).join(", ");
  $("map").setAttribute("aria-label", $("under").textContent);
  $("more").textContent = bandNames();
}

// The player.

const player = new Player();
const wish = { frequency: 0, mode: "USB", band: 0 };
let fall, socket, state = {}, resting = true, tries = 0;

function pick() {
  const frequency = parseFloat(asked.get("f")) * 1e3, mode = asked.get("m")?.toUpperCase();
  const place = parseInt(asked.get("b")), inside = station.bands.findIndex((b) => frequency >= b.low && frequency <= b.high);
  wish.band = station.bands[place] ? place : Math.max(inside, 0);
  const usual = station.bands[wish.band];
  wish.frequency = frequency > 0 ? frequency : usual.frequency;
  wish.mode = mode in MODES ? mode : usual.mode;
}

const PLAY = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M7 4l13 8-13 8z"/></svg>';
const STOP = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 5h4v14H6zM14 5h4v14h-4z"/></svg>';

function showPlayer() {
  const name = asked.get("name")?.slice(0, 80);
  $("name").textContent = name || station.title;
  $("name").href = link({ f: +(wish.frequency / 1000).toFixed(3), m: wish.mode, b: wish.band });
  $("more").textContent = `${khz(wish.frequency)} kHz ${wish.mode}` + (name ? " · " + station.title : "");
  $("play").innerHTML = player.on ? STOP : PLAY;
  $("play").append(t(player.on ? "Stop" : "Listen"));
  $("volume").hidden = !player.on;
  fall.share = player.on ? 0.5 : 1;
  $("pane").classList.toggle("live", player.on);
  const wide = MODES[wish.mode][0], side = { USB: [0, 1], LSB: [-1, 0] }[wish.mode] ?? [-0.5, 0.5];
  fall.filter = { frequency: wish.frequency, low: wish.frequency + side[0] * wide, high: wish.frequency + side[1] * wide };
  const span = parseFloat(asked.get("span")) * 1e3 || MODES[wish.mode][1], usual = station.bands[wish.band];
  const from = Math.max(usual.low, Math.min(wish.frequency - span / 2, usual.high - span));
  if (!fall.low || wish.frequency < fall.low || wish.frequency > fall.high) fall.look(from, from + span);
  fall.drawMarks();
}

function makePlayer() {
  const pane = make("div", "", { id: "pane" }), line = make("div", "", { className: "line" });
  pane.innerHTML = '<canvas id="trace" aria-hidden="true"></canvas><canvas id="fall" aria-hidden="true"></canvas><canvas id="marks" aria-hidden="true"></canvas>';
  const button = make("button", "", { id: "play" }), volume = make("input", "", { id: "volume", type: "range", min: 0, max: 100, value: 70 });
  volume.setAttribute("aria-label", t("Volume"));
  volume.oninput = () => player.setVolume(volume.value / 100);
  button.onclick = press;
  line.append(button, volume, make("span", "", { id: "level" }));
  $("body").replaceChildren(pane, line);
  // Before somebody listens there is only one moment to be seen.
  fall = new Waterfall(pane, 1);
  if (asked.get("tune") === "1") {
    pane.classList.add("tunes");
    pane.onclick = (e) => {
      const named = fall.named(e.offsetX, e.offsetY);
      wish.frequency = named?.frequency ?? Math.round(fall.hz(e.offsetX) / 100) * 100;
      wish.mode = named?.mode ?? wish.mode;
      showPlayer();
      send();
    };
  }
}

function send() {
  if (socket?.readyState !== WebSocket.OPEN) return;
  const look = document.hidden ? null : { low: fall.low, high: fall.high, count: fall.count, every: 1 };
  socket.send(JSON.stringify({ frequency: wish.frequency, mode: wish.mode, sound: player.on, agc: "medium", look }));
}

const REASONS = {
  full: "The station is full. This page tries again by itself.",
  many: "Too many pages from your network are open already. This page tries again by itself.",
  blocked: "The owner of the station does not let you listen.",
  over: "You have used your listening time of today. It begins again at midnight UTC.",
  idle: "The station is full and nothing was touched here for a while, so somebody else has got the place. Press Play to come back.",
};

function stop() {
  resting = true;
  clearTimeout(connect.later);
  socket?.close();
  socket = null;
  player.stop();
  $("level").textContent = "";
  showPlayer();
}

function press() {
  say("");
  if (player.on) {
    stop();
    return refresh();
  }
  // Two at once on one website would only be noise.
  only.mine();
  player.start();
  resting = false;
  tries = 0;
  showPlayer();
  connect();
}
const only = onlyOne(() => player.on && stop());

function connect() {
  socket?.close();
  const place = embedded();
  const mine = socket = new WebSocket(`${location.protocol === "https:" ? "wss" : "ws"}://${location.host}/listen?band=${wish.band}${place ? "&site=" + place : ""}`);
  mine.binaryType = "arraybuffer";
  mine.onopen = send;
  mine.onmessage = ({ data }) => {
    if (mine !== socket) return;
    if (typeof data !== "string") {
      const view = new DataView(data);
      if (view.getUint8(0) === 2) return fall.add(row(view));
      player.take(view);
      $("level").textContent = strength(view.getInt16(2, true) / 10, wish.frequency, station.bands[wish.band].is_measured);
      return;
    }
    const message = JSON.parse(data);
    if (message.type === "away") {
      const goes = message.why === "full" || message.why === "many";
      if (!goes) stop();
      // The player that has just stopped may still have the place for a moment.
      if (goes && !tries) return;
      return say(t(REASONS[message.why]));
    }
    if (message.type !== "state") return;
    const isIn = !message.ready || wish.frequency >= message.low && wish.frequency <= message.high;
    const why = message.refused[0] > (state.refused?.[0] ?? 0) && message.refused[1];
    if (why === "closed") say(t("This frequency is not open to visitors."));
    else if (!isIn) say(t("The radio does not receive this frequency now."));
    else if (message.ready) say("");
    tries = 0;
    state = message;
  };
  mine.onclose = () => {
    if (mine !== socket || resting) return;
    socket = null;
    state = {};
    if (tries++ > 1 && $("notice").hidden) say(t("The station does not answer. This page tries again by itself."));
    const seconds = tries > 1 ? Math.min(2 ** (tries - 1), 20) : 0.5;
    connect.later = setTimeout(connect, seconds * 1000 * (0.7 + Math.random() * 0.6));
  };
}

/** A picture from a moment ago, so that nobody takes a place who only passes by. */
async function preview() {
  if (player.on) return;
  const { low, high } = fall;
  const now = await fetched(`/now.json?${new URLSearchParams({ band: wish.band, low, high, count: fall.count })}`);
  const band = now.bands[0];
  if (!band?.levels) return setTimeout(refresh, 6000);
  if (!player.on) fall.add({ low: band.low, high: band.high, steps: stepsOf(band.levels) });
}

// All of them.

async function refresh() {
  if (document.hidden || player.on) return;
  try {
    station = await fetched("/station.json");
    say("");
    if (kind === "card") card();
    if (kind === "activity") await activity();
    if (kind === "decodes") await decodes();
    if (kind === "event") event();
    if (kind === "map") await map();
    if (kind === "player") {
      if (!fall) {
        pick();
        makePlayer();
        fall.labels = await fetched("/labels.json");
      }
      showPlayer();
      await preview();
    }
    if (station.logo && kind !== "player") {
      $("logo").src = "/logo";
      $("logo").hidden = false;
    }
  } catch {
    off();
  }
  tell(document.getElementById("widget").offsetHeight);
}

dress();
choose(asked.get("lang"));
$("name").href = link();
new ResizeObserver(() => tell($("widget").offsetHeight)).observe($("widget"));
document.addEventListener("visibilitychange", () => {
  send();
  refresh();
});
setInterval(refresh, kind === "decodes" ? SLOT : PAUSE);
refresh();
