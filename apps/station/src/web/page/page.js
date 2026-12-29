// SPDX-License-Identifier: MPL-2.0
// The page for listeners: what they press, and the line to the station.

import { accent, embedded, facts, khz, onlyOne, remember, remembered, stepsOf, strength, tell } from "./shared.js";
import { Player } from "./sound.js";
import { Waterfall, row } from "./waterfall.js";
import { choose, t } from "./words.js";

const $ = (id) => document.getElementById(id);
/** Usual width, narrowest and widest filter, step of the slider, and steps to tune in Hz. The first is the usual one. */
const MODES = {
  LSB: { width: [2700, 500, 6000, 100], steps: [100, 10, 500, 1000] },
  USB: { width: [2700, 500, 6000, 100], steps: [100, 10, 500, 1000] },
  CW: { width: [500, 50, 2000, 50], steps: [10, 1, 50, 100, 500] },
  AM: { width: [10000, 3000, 10000, 500], steps: [5000, 1000, 9000, 10000, 100] },
  NFM: { width: [15000, 6000, 15000, 500], steps: [12500, 5000, 6250, 10000, 25000, 1000] },
  WFM: { width: [180000, 80000, 200000, 10000], steps: [100000, 50000, 200000] },
};
/** Narrowest part of the band that can be looked at, in Hz. */
const NARROWEST = 2000;

/** On another website it takes no place until somebody listens. */
const isWidget = document.documentElement.classList.contains("widget"), asked = new URLSearchParams(location.search);

const player = new Player();
const fall = new Waterfall($("pane"));
const saved = remembered();
const wish = { frequency: 0, mode: "USB", width: null, squelch: null, agc: "medium", reduction: false, notch: false, blanker: false, fine: false,
  sound: false, ...saved.wish };
/** Of an event, for one of the places that are kept. It stands in the link. */
const CODE = encodeURIComponent(new URLSearchParams(location.search).get("code") ?? "");
let station = null, band = 0, socket = null, state = {}, signals = [], refused = 0, tuned = false, tries = 0, resting = isWidget, away = "";

function save() {
  const { agc, reduction, notch, blanker, fine } = wish;
  Object.assign(saved, { wish: { agc, reduction, notch, blanker, fine }, volume: player.volume });
  remember(saved);
}

// What the page says.

let noticed;
function say(text, seconds = 0) {
  clearTimeout(noticed);
  $("notice").textContent = text;
  $("notice").hidden = !text;
  if (seconds) noticed = setTimeout(show, seconds * 1000);
}

const wide = (hz) => hz >= 1000 ? +(hz / 1000).toFixed(1) + " kHz" : Math.round(hz) + " Hz";
const told = (db) => strength(db, wish.frequency, station?.bands[band].is_measured);
const width = () => wish.width ?? MODES[wish.mode].width[0];
const isIn = (hz) => hz >= state.low && hz <= state.high;
/** The part of the band that is open to visitors. */
const edges = () => state.open?.length ? [state.open[0][0], state.open.at(-1)[1]] : [state.low, state.high];

const REASONS = {
  full: "The station is full. This page tries again by itself.",
  many: "Too many pages from your network are open already. This page tries again by itself.",
  blocked: "The owner of the station does not let you listen.",
  over: "You have used your listening time of today. It begins again at midnight UTC.",
  kept: "Your place was kept for an event that begins now. This page tries again by itself.",
  idle: "The station is full and nothing was touched here for a while, so somebody else has got the place. Press Play to come back.",
};

/** What lasts: the reason why there is nothing to hear. */
function trouble() {
  if (away) return REASONS[away];
  if (isWidget && resting) return "";
  if (!socket) return tries > 1 ? "The station does not answer. This page tries again by itself." : "";
  if (!state.ready && state.since < Date.now() - 6000) return "The radio of the station does not answer now.";
  if (state.ready && !isIn(wish.frequency)) return "The frequency is not in the band any more. Choose another one.";
  if (state.home === false) return "The owner uses the radio right now, so the band may change.";
  return "";
}

const time = (seconds) => new Date(seconds * 1000).toLocaleTimeString(saved.language, { hour: "2-digit", minute: "2-digit" });
const day = (seconds) => new Date(seconds * 1000).toLocaleDateString(saved.language, { weekday: "short", day: "numeric", month: "short" });

/** The radio goes to another band soon. */
function coming() {
  const change = station?.bands[band].active && station.bands[band].change, left = change ? change.at - Date.now() / 1000 : Infinity;
  return left > 0 && left < 300 ? t("At {} this radio changes to {}. You come along by yourself.", time(change.at), station.bands[change.to].name) : "";
}

function show() {
  say(trouble() ? t(trouble()) : coming());
  const mode = MODES[wish.mode];
  if (document.activeElement !== $("frequency")) $("frequency").value = khz(wish.frequency);
  for (const button of $("modes").children) button.setAttribute("aria-pressed", button.textContent === wish.mode);
  for (const button of document.querySelectorAll("[data-switch]")) button.setAttribute("aria-pressed", wish[button.dataset.switch]);
  [, $("width").min, $("width").max, $("width").step] = mode.width;
  $("width").value = width();
  $("widthout").textContent = wide(width());
  $("squelch").value = wish.squelch ?? -121;
  $("squelchout").textContent = wish.squelch === null ? t("Off") : told(wish.squelch);
  $("agc").value = wish.agc;
  $("play").querySelector("span").textContent = t(player.on ? "Stop" : "Play");
  $("playing").setAttribute("d", player.on ? "M6 5h4v14H6zM14 5h4v14h-4z" : "M7 4l13 8-13 8z");
  $("record").querySelector("span").textContent = player.tape ? clock(player.recorded) : t("Record");
  $("record").setAttribute("aria-pressed", !!player.tape);
  $("begin").hidden = player.on;
  $("time").hidden = !station?.rewind || !player.on;
  $("live").setAttribute("aria-pressed", !state.ago);
  $("ago").textContent = state.ago ? t("{} s ago", state.ago) : "";
  $("span").textContent = wide(fall.high - fall.low);
  $("crowd").textContent = station ? t("{} of {} places taken", station.listeners, station.places) : "";
  const { frequency } = wish, side = { USB: [0, 1], LSB: [-1, 0] }[wish.mode] ?? [-0.5, 0.5];
  fall.filter = { frequency, low: frequency + side[0] * width(), high: frequency + side[1] * width() };
  fall.drawMarks();
}

const clock = (seconds) => Math.floor(seconds / 60) + ":" + String(Math.floor(seconds % 60)).padStart(2, "0");

function steps() {
  $("step").replaceChildren(...[...MODES[wish.mode].steps].sort((a, b) => a - b).map((hz) => new Option(wide(hz), hz)));
  $("step").value = MODES[wish.mode].steps[0];
}

/** A line of a list, to be pressed. */
function item(frequency, mode, words, more) {
  const line = document.createElement("div"), button = document.createElement("button");
  const number = document.createElement("b"), name = document.createElement("span");
  number.textContent = khz(frequency, 1);
  name.textContent = words;
  button.append(number, name, ...more.inside ?? []);
  button.onclick = () => tune(frequency, mode, true);
  line.append(button, ...more.beside ?? []);
  return line;
}

// What the owner announces, and what visitors write.

function showEvents() {
  $("owner").textContent = station.notice;
  $("owner").hidden = !station.notice;
  $("letter").hidden = !station.letters || isWidget;
  $("events").hidden = !station.events.length;
  if ($("next").contains(document.activeElement)) return;
  $("next").replaceChildren(...station.events.slice(0, 8).map((e) => {
    const line = document.createElement("div"), button = document.createElement("button");
    const part = (name, text) => Object.assign(document.createElement(name), { textContent: text });
    const isNow = e.from <= Date.now() / 1000;
    const when = isNow ? t("Now, until {}", time(e.to)) : `${day(e.from)}, ${time(e.from)}–${time(e.to)}`;
    line.classList.toggle("on", isNow);
    button.append(part("b", e.name), part("small", [when, e.frequency && `${khz(e.frequency, 1)} ${e.mode}`].filter(Boolean).join(" · ")));
    if (e.text) button.append(part("small", e.text));
    button.disabled = !e.frequency;
    button.onclick = () => {
      const place = station.bands.findIndex((b) => b.active && e.frequency >= b.low && e.frequency <= b.high);
      if (place === band) tune(e.frequency, e.mode, true);
      else if (place >= 0) enter(place, e.frequency, e.mode);
      else say(t("No radio of the station has this band now."), 5);
    };
    line.append(button);
    return line;
  }));
}

$("write").onsubmit = async (event) => {
  event.preventDefault();
  const letter = { name: $("sender").value, contact: $("contact").value, text: $("words").value };
  $("sent").textContent = "";
  try {
    const answer = await fetch("/letter", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(letter) });
    $("sent").textContent = t(answer.ok ? "The owner has your message." : await answer.text());
    if (answer.ok) $("words").value = "";
  } catch {
    $("sent").textContent = t("The station does not answer.");
  }
};

// What was heard most in the last weeks, if the owner shows it.

async function showHeard() {
  const told = station.statistics && await (await fetch("/statistics.json")).json();
  $("heard").hidden = !told?.spots.length;
  if ($("heard").hidden || $("spots").contains(document.activeElement)) return;
  // The station counts the hours in UTC.
  const ahead = -Math.round(new Date().getTimezoneOffset() / 60);
  const hours = told.hours.map((_, i) => told.hours[(i - ahead + 48) % 24]), most = Math.max(...hours, 1);
  $("hours").replaceChildren(...hours.map((seconds, i) => {
    const bar = document.createElement("i");
    bar.style.height = `${100 * seconds / most}%`;
    bar.title = `${i}:00`;
    return bar;
  }));
  const top = hours.indexOf(Math.max(...hours));
  $("busy").textContent = t("Most is heard from {} to {}, your time. The last 30 days.", `${top}:00`, `${(top + 1) % 24}:00`);
  $("hours").setAttribute("aria-label", $("busy").textContent);
  $("spots").replaceChildren(...told.spots.slice(0, 8).flatMap(({ frequency, mode }) => {
    const place = station.bands.findIndex((b) => frequency >= b.low && frequency <= b.high);
    if (place < 0) return [];
    const line = item(frequency, mode, station.bands.length > 1 ? `${mode} · ${station.bands[place].name}` : mode, {});
    line.firstChild.onclick = () => place === band ? tune(frequency, mode, true) : location.hash = new URLSearchParams({ f: frequency / 1000, m: mode, b: place });
    return [line];
  }));
}

// What the station reads for everybody, the newest first.

const MOST_READ = 300, SHOWN = 60;
let decodes = [], morse = [];

/** Who sends Morse code there, if the station has found out. */
const caller = (frequency) => morse.find((m) => m.call && Math.abs(m.frequency - frequency) < 80)?.call;

function showMorse() {
  if ($("morse").contains(document.activeElement)) return;
  $("morse").replaceChildren(...morse.map((m) => {
    const line = document.createElement("div"), button = document.createElement("button");
    const part = (name, text) => Object.assign(document.createElement(name), { textContent: text });
    const about = [`${khz(m.frequency)} kHz`, m.speed && t("{} words/min", m.speed), m.country].filter(Boolean).join(" · ");
    // The newest letters stand at the right, where the line ends.
    const text = part("bdi", m.text);
    const letters = Object.assign(document.createElement("b"), { className: "letters", title: m.text });
    letters.append(text);
    button.append(letters, part("small", m.call ? `${m.call} · ${about}` : about));
    button.onclick = () => tune(m.frequency, "CW", true);
    line.append(button);
    return line;
  }));
}

function showDecodes() {
  const reads = station?.bands[band].reads ?? [];
  $("read").hidden = !reads.length && !station?.bands[band].morse;
  $("cq").hidden = !reads.length;
  $("cq").setAttribute("aria-pressed", !!saved.cq);
  $("reads").textContent = reads.map((r) => `${r.protocol} ${khz(r.frequency, 1)}`).join(" · ");
  if (!reads.length) return $("decodes").replaceChildren();
  if ($("decodes").contains(document.activeElement)) return;
  const shown = decodes.filter((d) => d.cq || !saved.cq).slice(0, SHOWN);
  $("decodes").replaceChildren(...shown.map((d) => {
    const line = document.createElement("div"), button = document.createElement("button");
    const part = (name, text) => Object.assign(document.createElement(name), { textContent: text });
    button.append(part("b", d.text), part("small", facts(d, saved.language)));
    button.classList.toggle("cq", d.cq);
    button.title = `${d.protocol}, ${khz(d.dial, 1)} kHz`;
    button.onclick = () => tune(d.dial, "USB", true);
    line.append(button);
    return line;
  }));
  if (!shown.length) $("decodes").textContent = t("Nothing was read yet. FT8 comes every 15 seconds.");
}

function read(fresh) {
  decodes = [...fresh.slice().reverse(), ...decodes].slice(0, MOST_READ);
  showDecodes();
}

/** What was read before somebody came. */
async function readBefore() {
  const mine = band;
  decodes = [];
  morse = [];
  showDecodes();
  showMorse();
  if ($("read").hidden) return;
  try {
    const told = await (await fetch(`/decodes.json?band=${mine}&count=${MOST_READ}`)).json();
    if (mine !== band) return;
    const newest = decodes.at(-1)?.time ?? Infinity;
    decodes = [...decodes, ...told.bands[0].decodes.reverse().filter((d) => d.time < newest)].slice(0, MOST_READ);
    showDecodes();
    if (!morse.length) morse = told.bands[0].morse;
    showMorse();
  } catch { /* New ones come anyway. */ }
}

const kind = (s) => caller(s.frequency) && s.kind === "morse" ? `${t("Morse code")}, ${caller(s.frequency)}` : s.kind === "voice" ? `${t("Voice")}, ${s.mode}` : t(s.kind === "data" ? "Digital, FT8" : "Morse code");

function showSignals() {
  fall.names = signals.map((s) => ({ frequency: s.frequency, mode: s.mode, name: s.kind === "data" ? "FT8" : caller(s.frequency) ?? `${s.mode} ${khz(s.frequency, 1)}` }));
  const focused = $("signals").contains(document.activeElement);
  // Nothing moves away under the finger of somebody who uses the keyboard.
  if (focused) return;
  $("signals").replaceChildren(...signals.map((s) => {
    const bar = document.createElement("i");
    bar.style.width = Math.min(s.above, 60) + "px";
    return item(s.frequency, s.mode, kind(s), { inside: [bar] });
  }));
  if (!signals.length) $("signals").textContent = t("Nothing stands out right now.");
}

function showKept() {
  $("kept").replaceChildren(...(saved.kept ?? []).map((k, i) => {
    const remove = document.createElement("button");
    remove.textContent = "✕";
    remove.setAttribute("aria-label", `${t("Remove")} ${khz(k.frequency, 1)}`);
    remove.onclick = () => {
      saved.kept.splice(i, 1);
      save();
      showKept();
    };
    return item(k.frequency, k.mode, k.mode, { beside: [remove] });
  }));
}

function showStation() {
  const facts = [["Callsign", station.callsign], ["Locator", station.locator], ["Antenna", station.bands[band].antenna || station.antenna],
    ["Radio", station.radio], ["Computer", station.computer], ["", station.text], ["More", station.link], ["Support this station", station.donate]];
  $("facts").replaceChildren(...facts.filter(([, fact]) => fact).map(([name, fact]) => {
    const pair = document.createElement("div"), dt = document.createElement("dt"), dd = document.createElement("dd");
    dt.textContent = name && t(name);
    if (name === "More" || name === "Support this station") {
      const link = document.createElement("a");
      [link.href, link.rel, link.textContent] = [fact, "noopener nofollow", fact];
      dd.append(link);
    } else dd.textContent = fact;
    pair.append(...name ? [dt, dd] : [dd]);
    return pair;
  }));
  showEvents();
  showOthers();
  $("station").hidden = !$("facts").children.length;
  $("logo").hidden = !station.logo;
  if (station.logo) $("logo").src = "/logo";
  $("who").textContent = [station.callsign, station.locator].filter(Boolean).join(" · ");
  $("bandname").textContent = station.bands[band].name;
  $("antenna").textContent = station.bands[band].antenna;
  $("bands").replaceChildren(...station.bands.length < 2 ? [] : station.bands.map((b, i) => {
    const button = document.createElement("button");
    button.className = "c";
    button.textContent = b.name;
    button.setAttribute("aria-pressed", i === band);
    if (!b.active) {
      // Whose radio has another band now.
      const small = document.createElement("small");
      small.textContent = station.choose ? t("can be chosen") : b.change?.to === i ? t("from {}", time(b.change.at)) : t("not now");
      button.append(small);
      if (!station.choose) button.setAttribute("aria-disabled", true);
    }
    button.onclick = () => i === band ? 0 : b.active ? enter(i) : station.choose ? chooseBand(i) : say(t("The radio has another band now."), 5);
    return button;
  }));
}

/** Asks for another band of a radio, where the owner lets visitors choose. Whoever listens to that radio comes along. */
async function chooseBand(place) {
  const told = await fetch(`/choose?band=${place}`, { method: "POST" }).then((answer) => answer.json()).catch(() => ({}));
  const name = station.bands[place].name;
  if (told.moved) {
    say(t("The radio goes to {}. It stays there at least until {}.", name, time(told.until)), 8);
    // Whoever was with another radio goes there too.
    await news().catch(() => 0);
    if (station.bands[place].active && place !== band) enter(place);
  } else if (told.why === "held") say(t("Somebody has just chosen this band. It stays until {}.", time(told.until)), 6);
  else if (told.why === "others") say(t("Others listen here too, so the band stays."), 6);
  else if (told.why === "votes") say(t("{} of the {} that are needed want {}. The band changes when enough ask for it.", told.votes, told.needed, name), 8);
  else say(t("The radio has another band now."), 5);
}

/** What the other stations of the club are doing, those first that have this frequency too. */
let others = [], heardOthers = 0;
async function lookAround() {
  if (!station?.stations || isWidget || document.hidden) return;
  try {
    others = (await (await fetch("/stations.json")).json()).stations;
    showOthers();
  } catch { /* The next look comes soon. */ }
}

function showOthers() {
  $("others").hidden = !others.length;
  if (!others.length || $("friends").contains(document.activeElement)) return;
  const near = wish.mode === "CW" ? 300 : 1500, all = others.map((other) => {
    const has = other.bands.find((b) => b.active && wish.frequency >= b.low && wish.frequency <= b.high);
    const signal = has?.signals.filter((s) => Math.abs(s.frequency - wish.frequency) < near).sort((a, b) => b.above - a.above)[0];
    return { other, has, above: signal?.above ?? 0 };
  });
  all.sort((a, b) => !!b.has - !!a.has || b.above - a.above);
  $("many").href = "/stations#" + new URLSearchParams({ f: +khz(wish.frequency, 3), m: wish.mode });
  $("friends").replaceChildren(...all.map(({ other, has, above }) => {
    const line = document.createElement("div"), link = document.createElement("a");
    const part = (name, text) => Object.assign(document.createElement(name), { textContent: text });
    link.href = other.link + (has ? "#" + new URLSearchParams({ f: +khz(wish.frequency, 3), m: wish.mode }) : "");
    link.rel = "noopener";
    link.append(part("b", other.name));
    if (above) {
      const bar = document.createElement("i");
      bar.style.width = Math.min(above, 60) + "px";
      link.append(bar);
    }
    const bands = other.bands.filter((b) => b.active).map((b) => b.name).join(", ");
    const place = [other.callsign, other.locator, other.km === null ? "" : `${other.km.toLocaleString(saved.language)} km`];
    const busy = other.places ? t("{} of {} places taken", other.listeners ?? 0, other.places) : "";
    link.append(part("small", (other.is_there ? [...place, bands, busy] : [t("Not known whether it is on")]).filter(Boolean).join(" · ")));
    if (has) link.append(part("em", above ? t("Has this frequency, signal {} dB above the noise", Math.round(above)) : t("Has this frequency too")));
    line.append(link);
    return line;
  }));
}

// The line to the station.

function connect() {
  clearTimeout(connect.later);
  if (isWidget && resting) {
    socket?.close();
    socket = null;
    return preview();
  }
  socket?.close();
  const mine = socket = new WebSocket(`${location.protocol === "https:" ? "wss" : "ws"}://${location.host}/listen?band=${band}${embedded() && "&site=" + embedded()}${CODE && "&code=" + CODE}`);
  mine.binaryType = "arraybuffer";
  state = { since: Date.now() };
  refused = 0;
  // Who comes back is in the present.
  delete wish.back;
  mine.onopen = () => send();
  mine.onmessage = ({ data }) => mine === socket && (typeof data === "string" ? hear(JSON.parse(data)) : receive(new DataView(data)));
  mine.onclose = () => {
    if (mine !== socket) return;
    socket = null;
    // Not all at the same time when the station comes back.
    if (!resting) connect.later = setTimeout(connect, Math.min(2 ** tries++, 20) * 1000 * (0.7 + Math.random() * 0.6));
    show();
  };
}

/** Tells the station everything, but not more often than it helps. */
function send() {
  if (send.waits) return;
  send.waits = setTimeout(() => {
    send.waits = 0;
    if (socket?.readyState !== WebSocket.OPEN || !wish.frequency) return;
    const look = document.hidden ? null : { low: fall.low, high: fall.high, count: fall.count, every: 1 };
    socket.send(JSON.stringify({ ...wish, sound: player.on, look }));
  }, 60);
}

function hear(message) {
  if (message.type === "away") {
    // The player beside this widget, which has just stopped, may still have the place for a moment.
    if (isWidget && !tries && message.why === "full") return;
    away = message.why;
    // Trying again helps only if somebody else goes.
    resting = away !== "full" && away !== "many" && away !== "kept";
    if (resting && player.on) {
      player.finish();
      player.stop();
    }
  }
  if (message.type === "moved") {
    // Whoever has chosen a frequency stays there if the other band has it, and is not taken to a strong signal.
    const move = () => {
      const next = station.bands[message.band], has = tuned && next && wish.frequency > next.low && wish.frequency < next.high;
      if (has) enter(message.band, wish.frequency, wish.mode);
      else if (next) enter(message.band, tuned ? next.frequency : undefined);
    };
    return news().then(move, move);
  }
  if (message.type === "decodes") return read(message.decodes);
  if (message.type === "morse") {
    morse = message.stations;
    return showMorse();
  }
  if (message.type === "signals") {
    // In the order of the band, so that the lines do not change places all the time.
    signals = message.signals.sort((a, b) => a.frequency - b.frequency);
    showSignals();
    if (player.on && !tuned) begin();
  }
  if (message.type === "state") {
    tries = 0;
    away = "";
    const moved = message.low !== undefined && (message.low !== state.low || message.high !== state.high);
    state = { ...message, since: message.ready === state.ready ? state.since : Date.now() };
    // Nothing more may come that would show the reason.
    if (!message.ready) setTimeout(() => $("notice").hidden && show(), 6100);
    station.listeners = Math.max(station.listeners, message.listeners);
    if (moved) {
      fall.clear();
      // Who comes with a link sees what is around it.
      if (tuned && isIn(wish.frequency) && wish.mode !== "WFM") zoom(wish.frequency, 50e3);
      else look(...edges());
    }
    const [count, why] = message.refused;
    if (count > refused) {
      refused = count;
      // Back to where the station still is.
      if (message.frequency) [wish.frequency, wish.mode] = [message.frequency, message.mode];
      show();
      return say(t(why === "closed" ? "This frequency is not open to visitors." : "The radio does not receive this frequency now."), 5);
    }
  }
  if ($("notice").hidden || !noticed) show();
}

function receive(view) {
  if (view.getUint8(0) === 2) return fall.add(row(view));
  player.take(view);
  meter(view.getInt16(2, true) / 10, view.getUint8(1) === 1);
}

// The strength now and in the last minute, so that antennas and times can be compared.

const levels = [];
let level = null, metered = 0;
function meter(db, open) {
  level = level === null || db > level ? db : level + (db - level) * 0.15;
  if (performance.now() - metered < 100) return;
  metered = performance.now();
  levels.push(level);
  if (levels.length > 600) levels.shift();
  $("level").textContent = told(level);
  if (player.tape) $("record").querySelector("span").textContent = clock(player.recorded);
  const canvas = $("history"), context = canvas.getContext("2d");
  [canvas.width, canvas.height] = [600, 44];
  const floor = Math.min(...levels) - 3, range = Math.max(Math.max(...levels) - floor, 30);
  context.fillStyle = open ? accent() : "#6a6a6a";
  levels.forEach((l, i) => {
    const high = (l - floor) / range * 40;
    context.fillRect(600 - levels.length + i, 44 - high, 1, high);
  });
}

// What the listener does.

function tune(frequency, mode = wish.mode, isFar = false) {
  tuned = true;
  if (mode !== wish.mode) {
    [wish.mode, wish.width] = [mode, null];
    steps();
  }
  wish.frequency = Math.round(Math.max(0, frequency));
  const span = fall.high - fall.low;
  if (isFar && isIn(wish.frequency) && span > 100e3 && wish.mode !== "WFM") zoom(wish.frequency, 50e3);
  else if (wish.frequency < fall.low + span * 0.03 || wish.frequency > fall.high - span * 0.03) zoom(wish.frequency, span);
  changed();
}

function changed() {
  const parts = { f: khz(wish.frequency, 3).replace(/\.?0+$/, ""), m: wish.mode };
  if (wish.width) parts.w = wish.width;
  if (station?.bands.length > 1) parts.b = band;
  history.replaceState(null, "", "#" + new URLSearchParams(parts));
  show();
  clearTimeout(heardOthers);
  heardOthers = setTimeout(showOthers, 300);
  send();
  if ("mediaSession" in navigator && player.on) {
    navigator.mediaSession.metadata = new MediaMetadata({ title: `${khz(wish.frequency)} kHz ${wish.mode}`, artist: station.title });
  }
}

function look(low, high) {
  if (state.low === undefined) return;
  const [least, most] = edges(), span = Math.min(Math.max(high - low, NARROWEST), most - least);
  const middle = (low + high) / 2, from = Math.max(least, Math.min(middle - span / 2, most - span));
  fall.look(from, from + span);
  $("span").textContent = wide(span);
  send();
}
const zoom = (middle, span) => look(middle - span / 2, middle + span / 2);

/** Zooms so that what is at `hz` stays where it is. */
function closer(hz, factor) {
  const [least, most] = edges(), all = (most - least) / (fall.high - fall.low);
  factor = Math.max(NARROWEST / (fall.high - fall.low), Math.min(factor, all));
  look(hz - (hz - fall.low) * factor, hz + (fall.high - hz) * factor);
}

function begin() {
  // A voice is easier to like than Morse code.
  const by = (a, b) => b.above + (b.kind === "voice" ? 25 : 0) - a.above - (a.kind === "voice" ? 25 : 0);
  const best = [...signals].sort(by)[0];
  if (!best) return;
  tune(best.frequency, best.mode, true);
  say(t("This is a strong signal right now: {}", `${khz(best.frequency, 1)} kHz, ${kind(best)}`), 8);
}

// Two at once on another website would only be noise.
const only = isWidget ? onlyOne(() => player.on && play()) : { mine() {} };

/** What the band looked like a moment ago. */
async function preview() {
  const { low, high } = station.bands[band], count = fall.count;
  try {
    const now = await (await fetch(`/now.json?${new URLSearchParams({ band, low, high, count })}`)).json(), seen = now.bands[0];
    if (!resting) return;
    if (!seen?.levels) return connect.later = setTimeout(connect, 6000);
    signals = seen.signals;
    showSignals();
    fall.add({ low: seen.low, high: seen.high, steps: stepsOf(seen.levels) });
    fall.drawMarks();
  } catch { /* The next one may work. */ }
  connect.later = setTimeout(connect, 60e3);
}

function play() {
  if (player.on) {
    player.finish();
    player.stop();
    if (isWidget) {
      resting = true;
      connect();
    }
  } else {
    only.mine();
    player.start();
    if (resting) wake();
    if (!tuned) begin();
  }
  changed();
}

function record() {
  if (player.tape) player.finish();
  else {
    if (!player.on) play();
    const { frequency, mode } = wish, title = `${khz(frequency)} kHz ${mode}`;
    player.record({ INAM: title, IART: station.title, ICMT: location.href, ISFT: `Perfect SDR ${station.version}` }, (file, begun) => {
      const time = begun.toISOString().slice(0, 19).replaceAll(":", "").replace("T", "_"), link = document.createElement("a");
      link.href = URL.createObjectURL(file);
      link.download = `${time}Z_${khz(frequency)}kHz_${mode}_${station.title}`.replace(/[^\p{L}\p{N}._-]+/gu, "-") + ".wav";
      link.click();
      setTimeout(() => URL.revokeObjectURL(link.href), 60e3);
      show();
    });
  }
  show();
}

function volume(value) {
  player.setVolume(Math.max(0, Math.min(1, value)));
  $("volume").value = player.volume * 100;
  save();
}

/** Somebody typed 7090, 7.09 or 7090000. */
function typed(text) {
  const value = parseFloat(text.replace(/\s/g, "").replace(",", "."));
  if (!(value > 0)) return show();
  const all = [value * 1e3, value * 1e6, value];
  tune(all.find(isIn) ?? all[0]);
}

const step = (count) => {
  const by = +$("step").value;
  // Onto the grid first.
  tune((count > 0 ? Math.floor(wish.frequency / by + 1e-6) : Math.ceil(wish.frequency / by - 1e-6)) * by + count * by);
};

$("frequency").onchange = () => {
  $("frequency").blur();
  typed($("frequency").value);
};
$("frequency").onfocus = () => $("frequency").select();
$("frequency").onkeydown = (e) => {
  if (e.key === "Escape") $("frequency").value = khz(wish.frequency), $("frequency").blur();
};
$("frequency").addEventListener("wheel", (e) => {
  e.preventDefault();
  step(e.deltaY < 0 ? 1 : -1);
}, { passive: false });
$("up").onclick = () => step(1);
$("down").onclick = () => step(-1);
$("play").onclick = $("begin").onclick = play;
$("record").onclick = record;
$("volume").oninput = () => volume($("volume").value / 100);
$("width").oninput = () => {
  wish.width = +$("width").value;
  changed();
};
$("squelch").oninput = () => {
  wish.squelch = +$("squelch").value < -120 ? null : +$("squelch").value;
  changed();
};
$("agc").onchange = () => {
  wish.agc = $("agc").value;
  save();
  changed();
};
for (const button of document.querySelectorAll("[data-switch]")) {
  button.onclick = () => {
    wish[button.dataset.switch] = !wish[button.dataset.switch];
    save();
    changed();
  };
}
for (const mode of Object.keys(MODES)) {
  const button = document.createElement("button");
  button.textContent = mode;
  button.onclick = () => tune(wish.frequency, mode);
  $("modes").append(button);
}
$("in").onclick = () => closer(isIn(wish.frequency) ? wish.frequency : (fall.low + fall.high) / 2, 0.5);
$("out").onclick = () => closer(isIn(wish.frequency) ? wish.frequency : (fall.low + fall.high) / 2, 2);
$("all").onclick = () => look(...edges());
// The number says that it is a new wish.
function goBack(seconds) {
  wish.back = [(wish.back?.[0] ?? 0) + 1, seconds];
  send();
}
$("back").onclick = () => goBack(Math.min((state.ago ?? 0) + 10, station.rewind));
$("live").onclick = () => goBack(0);
$("cq").onclick = () => {
  saved.cq = !saved.cq;
  save();
  showDecodes();
};
$("keep").onclick = () => {
  const { frequency, mode } = wish;
  saved.kept = [{ frequency, mode }, ...(saved.kept ?? []).filter((k) => k.frequency !== frequency || k.mode !== mode)].slice(0, 30);
  save();
  showKept();
};
$("link").onclick = async () => {
  changed();
  try {
    await navigator.clipboard.writeText(location.href);
    say(t("The link is copied."), 4);
  } catch {
    // Browsers allow it only on encrypted pages.
    say(`${t("This is the link:")} ${location.href}`, 20);
  }
};
$("language").onchange = () => {
  saved.language = $("language").value;
  save();
  speak();
};

// Fingers and mouse on the waterfall.

const pane = $("pane"), fingers = new Map();
let gesture = null;
const x = (e) => e.clientX - pane.getBoundingClientRect().left;
/** Which edge of the filter is under the mouse. */
function edge(at) {
  const { low, high } = fall.filter, from = fall.place(low), to = fall.place(high);
  if (to - from < 24) return 0;
  const near = (place) => Math.abs(at - place) < 6;
  return near(to) && wish.mode !== "LSB" ? 1 : near(from) && wish.mode !== "USB" ? -1 : 0;
}
pane.addEventListener("pointerdown", (e) => {
  if (e.target === $("begin") || $("begin").contains(e.target)) return;
  pane.setPointerCapture(e.pointerId);
  fingers.set(e.pointerId, x(e));
  gesture = { from: x(e), low: fall.low, high: fall.high, moved: fingers.size > 1, edge: fingers.size > 1 ? 0 : edge(x(e)), apart: apart() };
});
const apart = () => {
  const [a, b] = fingers.values();
  return b === undefined ? 0 : Math.max(Math.abs(a - b), 20);
};
pane.addEventListener("pointermove", (e) => {
  if (!fingers.has(e.pointerId)) {
    pane.style.cursor = edge(x(e)) ? "ew-resize" : "";
    return;
  }
  fingers.set(e.pointerId, x(e));
  const by = x(e) - gesture.from, perPixel = (gesture.high - gesture.low) / pane.clientWidth;
  if (Math.abs(by) > 5) gesture.moved = true;
  if (!gesture.moved) return;
  if (fingers.size === 2) {
    const [a, b] = fingers.values(), factor = gesture.apart / apart(), hz = gesture.low + (a + b) / 2 * perPixel;
    look(hz - (hz - gesture.low) * factor, hz + (gesture.high - hz) * factor);
  } else if (gesture.edge) {
    const [, least, most, by] = MODES[wish.mode].width, away = Math.abs(fall.hz(x(e)) - wish.frequency);
    const both = wish.mode === "USB" || wish.mode === "LSB" ? 1 : 2;
    wish.width = Math.max(least, Math.min(most, Math.round(away * both / by) * by));
    changed();
  } else look(gesture.low - by * perPixel, gesture.high - by * perPixel);
});
for (const end of ["pointerup", "pointercancel"]) {
  pane.addEventListener(end, (e) => {
    if (!fingers.delete(e.pointerId)) return;
    if (end === "pointerup" && !gesture.moved && !fingers.size) {
      const named = fall.named(x(e), e.clientY - pane.getBoundingClientRect().top);
      if (named) return tune(named.frequency, named.mode);
      // As exact as the screen shows it.
      const by = Math.max(+$("step").value, 10), hz = fall.hz(x(e));
      const exact = (fall.high - fall.low) / pane.clientWidth < by ? by : Math.min(1000, by * 10);
      tune(Math.round(hz / exact) * exact);
    }
    for (const at of fingers.values()) gesture = { from: at, low: fall.low, high: fall.high, moved: true, edge: 0 };
  });
}
pane.addEventListener("wheel", (e) => {
  e.preventDefault();
  if (Math.abs(e.deltaX) > Math.abs(e.deltaY)) {
    const by = e.deltaX / pane.clientWidth * (fall.high - fall.low);
    look(fall.low + by, fall.high + by);
  } else closer(fall.hz(x(e)), Math.exp(Math.max(-100, Math.min(e.deltaY, 100)) * 0.003));
}, { passive: false });

document.addEventListener("keydown", (e) => {
  if (e.ctrlKey || e.altKey || e.metaKey || /^(INPUT|SELECT)$/.test(e.target.tagName)) return;
  const isButton = e.target.tagName === "BUTTON";
  const does = {
    ArrowRight: () => step(e.shiftKey ? 10 : 1),
    ArrowLeft: () => step(e.shiftKey ? -10 : -1),
    ArrowUp: () => volume(player.volume + 0.05),
    ArrowDown: () => volume(player.volume - 0.05),
    "+": () => $("in").click(),
    "-": () => $("out").click(),
    " ": isButton ? null : play,
    r: record,
  }[e.key];
  if (!does) return;
  e.preventDefault();
  does();
});

// Whoever does something keeps the place when the station is full.
let shown = 0;
for (const does of ["pointerdown", "keydown"]) {
  document.addEventListener(does, () => {
    if (Date.now() - shown < 60e3 || socket?.readyState !== WebSocket.OPEN) return;
    shown = Date.now();
    socket.send("{}");
  });
}

// Nobody looks: only the sound comes. Without sound too, the place goes to somebody else after a while.
let rest;
function wake() {
  resting = false;
  away = "";
  connect();
}
document.addEventListener("visibilitychange", () => {
  clearTimeout(rest);
  if (!document.hidden && resting && !isWidget) wake();
  send();
  if (document.hidden) {
    rest = setTimeout(() => {
      if (player.on) return;
      resting = true;
      socket?.close();
    }, 60e3);
  }
});
if ("mediaSession" in navigator) {
  navigator.mediaSession.setActionHandler("play", () => player.on || play());
  navigator.mediaSession.setActionHandler("pause", () => player.on && play());
}

// The beginning.

function speak() {
  $("language").value = choose(saved.language);
  pane.setAttribute("aria-label", t("Waterfall. Left and right arrow keys tune."));
  if (station) showStation();
  showSignals();
  showDecodes();
  showMorse();
  showKept();
  show();
}

/** Goes to a band of the station. */
function enter(place, frequency, mode) {
  player.finish();
  band = place;
  signals = [];
  const usual = station.bands[band];
  [wish.frequency, wish.mode, wish.width] = [frequency ?? usual.frequency, mode ?? usual.mode, null];
  fall.clear();
  fall.look(usual.low, usual.high);
  tuned = frequency !== undefined;
  steps();
  speak();
  connect();
  readBefore();
}

/** What is in the link: `#f=7090&m=LSB&w=2400&b=1`. */
function follow() {
  const link = new URLSearchParams(location.hash.slice(1)), frequency = parseFloat(link.get("f")) * 1e3;
  const mode = link.get("m")?.toUpperCase(), place = +(link.get("b") ?? -1);
  if (!(frequency > 0)) return enter(Math.max(station.bands.findIndex((b) => b.first && b.active), station.bands.findIndex((b) => b.active), 0));
  const has = (b) => frequency >= b.low && frequency <= b.high;
  const found = Math.max(station.bands.findIndex((b) => b.active && has(b)), station.bands.findIndex(has));
  enter(station.bands[place] ? place : Math.max(found, 0), frequency, mode in MODES ? mode : undefined);
  const [, least, most] = MODES[wish.mode].width, width = parseFloat(link.get("w"));
  if (width >= least && width <= most) wish.width = width;
  show();
}

async function news() {
  const answer = await fetch("/station.json");
  station = await answer.json();
  try {
    fall.labels = await (await fetch("/labels.json")).json();
  } catch { /* It works without them. */ }
  showHeard().catch(() => {});
  showStation();
}

async function start() {
  try {
    await news();
  } catch {
    say(t("The station does not answer. This page tries again by itself."));
    return setTimeout(start, 5000);
  }
  follow();
  lookAround();
  // The first answer comes before the others are asked.
  for (const wait of [3e3, 14e3]) setTimeout(lookAround, wait);
  setInterval(lookAround, 30e3);
  setInterval(async () => {
    if (document.hidden) return;
    try {
      await news();
      show();
    } catch { /* The line to the station says it too. */ }
  }, 20e3);
}

player.volume = saved.volume ?? 0.7;
$("volume").value = player.volume * 100;
if (isWidget) {
  if (asked.get("lang")) saved.language = asked.get("lang");
  for (const part of ["now", "station"]) document.documentElement.classList.toggle("no-" + part, asked.get(part) === "0");
  addEventListener("load", () => tell(innerHeight));
}
speak();
addEventListener("hashchange", () => station && follow());
start();
