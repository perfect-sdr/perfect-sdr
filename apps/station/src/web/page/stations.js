// SPDX-License-Identifier: MPL-2.0
// Several stations at once: where they are, who hears a frequency best, and which callsigns each of them reads.

import { accent, khz, remember, remembered, strength, utc } from "./shared.js";
import { Player } from "./sound.js";
import { choose, t } from "./words.js";

const $ = (id) => document.getElementById(id);
const make = (name, text, more) => Object.assign(document.createElement(name), { textContent: text ?? "" }, more);
const MODES = ["LSB", "USB", "CW", "AM", "NFM", "WFM"];
/** Not drawn closer than so many degrees, or the coast would be only lines. */
const CLOSEST = 14;
const saved = remembered(), player = new Player();
const link = new URLSearchParams(location.hash.slice(1));
const wish = { frequency: parseFloat(link.get("f")) * 1e3 || 0, mode: MODES.includes(link.get("m")) ? link.get("m") : "" };
let own, stations = [], heard = null, socket = null, land = [], spots = [], onlyShared = false, tries = 0, again;

/** The middle of a grid locator: `[longitude, latitude]`. */
function place(grid) {
  if (!/^[A-R]{2}\d\d([A-X]{2})?/i.test(grid ?? "")) return null;
  const g = grid.toUpperCase(), n = (i, from) => g.charCodeAt(i) - from;
  const fine = g.length >= 6;
  return [n(0, 65) * 20 + n(2, 48) * 2 - 180 + (fine ? (n(4, 65) + 0.5) / 12 : 1), n(1, 65) * 10 + n(3, 48) - 90 + (fine ? (n(5, 65) + 0.5) / 24 : 0.5)];
}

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

function hear(i) {
  const s = stations[i], band = s ? bandOf(s) : -1;
  if (band < 0) return say(t("{} does not have this frequency now.", s?.name ?? ""));
  if (heard === i) return stop();
  say("");
  player.start();
  heard = i;
  tries = 0;
  connect(band);
  show();
}

function stop() {
  heard = null;
  clearTimeout(again);
  socket?.close();
  socket = null;
  player.stop();
  show();
}

function connect(band) {
  clearTimeout(again);
  socket?.close();
  const s = stations[heard], base = new URL(s.link, location.href);
  const site = heard ? `&site=${encodeURIComponent(location.hostname)}` : "";
  const refuse = () => {
    stop();
    say(t("{} can only be heard on its own page.", s.name));
  };
  // A browser lets no page with encryption listen to one without.
  if (location.protocol === "https:" && base.protocol === "http:") return refuse();
  const mine = socket = new WebSocket(`${base.protocol === "https:" ? "wss" : "ws"}://${base.host}${base.pathname}listen?band=${band}${site}`);
  mine.binaryType = "arraybuffer";
  let opened = false;
  mine.onopen = () => {
    opened = true;
    send();
  };
  mine.onmessage = ({ data }) => {
    if (mine !== socket) return;
    if (typeof data !== "string") {
      const view = new DataView(data);
      if (view.getUint8(0) !== 1) return;
      tries = 0;
      player.take(view);
      const level = document.querySelector("#all .on output");
      if (level) level.textContent = strength(view.getInt16(2, true) / 10, wish.frequency, s.bands[band].is_measured);
      return;
    }
    const message = JSON.parse(data);
    if (message.type === "moved") return connect(message.band);
    if (message.type !== "away") return;
    stop();
    say(message.why === "full" || message.why === "kept" ? t("{} is full.", s.name) : t("{} can only be heard on its own page.", s.name));
  };
  mine.onclose = () => {
    if (mine !== socket) return;
    if (!opened && tries++ > 1 || tries > 4) return refuse();
    again = setTimeout(() => connect(Math.max(bandOf(s), 0)), 700);
  };
}

function send() {
  if (socket?.readyState === WebSocket.OPEN) {
    socket.send(JSON.stringify({ frequency: wish.frequency, mode: wish.mode, sound: true, agc: "medium", look: null }));
  }
}

function tune(frequency, mode) {
  if (!(frequency > 0)) return show();
  [wish.frequency, wish.mode] = [frequency, mode ?? wish.mode];
  history.replaceState(null, "", "#" + new URLSearchParams({ f: +khz(frequency, 3), m: wish.mode }));
  if (heard !== null) {
    const band = bandOf(stations[heard]);
    if (band < 0) stop();
    else if (stations[heard].bands.length > 1) connect(band);
    else send();
  }
  show();
}

// What is on the page.

function show() {
  if (document.activeElement !== $("frequency")) $("frequency").value = khz(wish.frequency, 3).replace(/\.?0+$/, "");
  $("mode").value = wish.mode;
  $("stop").hidden = heard === null;
  const focused = $("all").contains(document.activeElement) ? [...$("all").querySelectorAll("button")].indexOf(document.activeElement) : -1;
  // They keep their places, so that the keys always mean the same.
  const best = Math.max(0, ...stations.map(above));
  $("all").replaceChildren(...stations.map((s, i) => {
    const line = make("div"), button = make("button"), has = bandOf(s) >= 0, signal = has ? above(s) : 0;
    const old = document.querySelectorAll("#all div")[i]?.querySelector("output")?.textContent;
    line.className = heard === i ? "on" : "";
    button.setAttribute("aria-pressed", heard === i);
    button.disabled = !has;
    button.append(make("kbd", i < 9 ? i + 1 : ""), make("b", s.name));
    if (signal) {
      button.append(make("small", signal === best && best > 0 && stations.length > 1 ? t("Best signal here") : `+${Math.round(signal)} dB`));
      const bar = make("i");
      bar.style.width = Math.min(signal, 60) + "px";
      button.append(bar);
    } else button.append(make("small", !s.is_there ? t("Not known whether it is on") : has ? t("Has this frequency") : s.bands.filter((b) => b.active).map((b) => b.name).join(", ")));
    if (heard === i) button.append(make("output", old));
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

/** Where the sun is above, for the night: `[longitude, latitude]`. Good to half a degree. */
function sun(date) {
  const day = (date - Date.UTC(date.getUTCFullYear(), 0, 0)) / 864e5, turn = 2 * Math.PI * (day - 81) / 365.25;
  const late = 9.87 * Math.sin(2 * turn) - 7.53 * Math.cos(turn) - 1.5 * Math.sin(turn);
  return [180 - ((date.getUTCHours() * 60 + date.getUTCMinutes() + late) / 4), 23.44 * Math.sin(turn)];
}

function draw() {
  const canvas = $("map"), ratio = devicePixelRatio || 1, wide = canvas.clientWidth, high = canvas.clientHeight;
  if (!wide || !land.length) return;
  [canvas.width, canvas.height] = [Math.round(wide * ratio), Math.round(high * ratio)];
  const context = canvas.getContext("2d");
  context.scale(ratio, ratio);
  const calls = gather().map((c) => ({ ...c, at: c.at, point: place(c.grid) })).filter((c) => c.point).slice(0, 200);
  const points = stations.map((s) => place(s.locator));
  const seen = [...points.filter(Boolean), ...calls.map((c) => c.point)];
  // Everything has to be on it, with some land around.
  const ends = (i, most) => {
    const all = seen.map((p) => p[i]);
    const [from, to] = all.length ? [Math.min(...all), Math.max(...all)] : [-most, most];
    return [(from + to) / 2, Math.max(to - from, CLOSEST) * 1.25];
  };
  const [east, spanEast] = ends(0, 180), [north, spanNorth] = ends(1, 80);
  const flat = Math.max(Math.cos(north * Math.PI / 180), 0.35);
  const scale = Math.max(Math.min(wide / (spanEast * flat), high / spanNorth), wide / (360 * flat));
  const x = (lon) => wide / 2 + (lon - east) * flat * scale, y = (lat) => high / 2 - (lat - north) * scale;
  context.fillStyle = "#101418";
  context.fillRect(0, 0, wide, high);
  context.fillStyle = "#2f3336";
  // The world goes on behind its edge.
  for (const shift of [-360, 0, 360]) {
    context.beginPath();
    for (const ring of land) {
      ring.forEach(([lon, lat], i) => context[i ? "lineTo" : "moveTo"](x(lon + shift), y(lat)));
      context.closePath();
    }
    context.fill();
  }
  const [noon, tilt] = sun(new Date()), step = 6, r = Math.PI / 180;
  for (let i = 0; i < wide; i += step) {
    for (let j = 0; j < high; j += step) {
      const lon = (i + step / 2 - wide / 2) / flat / scale + east, lat = north - (j + step / 2 - high / 2) / scale;
      if (Math.abs(lat) > 90) continue;
      const height = Math.sin(lat * r) * Math.sin(tilt * r) + Math.cos(lat * r) * Math.cos(tilt * r) * Math.cos((lon - noon) * r);
      // Dark below 12 degrees, and between that and the horizon less and less.
      const night = Math.max(0, Math.min(1, -height / 0.208));
      if (night) {
        context.fillStyle = `rgba(0, 0, 0, ${(night * 0.45).toFixed(2)})`;
        context.fillRect(i, j, step, step);
      }
    }
  }
  const color = accent();
  const shown = heard === null ? null : heard;
  for (const c of calls) {
    const [cx, cy] = [x(c.point[0]), y(c.point[1])];
    c.at.forEach((a, i) => {
      if (!a || !points[i] || shown !== null && shown !== i) return;
      context.strokeStyle = color;
      context.globalAlpha = 0.28;
      context.beginPath();
      context.moveTo(x(points[i][0]), y(points[i][1]));
      context.lineTo(cx, cy);
      context.stroke();
    });
    context.globalAlpha = 1;
    context.fillStyle = "#cfcfcf";
    context.beginPath();
    context.arc(cx, cy, 2, 0, 7);
    context.fill();
  }
  spots = [];
  const taken = [];
  context.font = "600 13px Roboto, system-ui, sans-serif";
  stations.forEach((s, i) => {
    if (!points[i]) return;
    const [px, py] = [x(points[i][0]), y(points[i][1])];
    context.fillStyle = s.is_there ? color : "#777";
    context.strokeStyle = "#000";
    context.beginPath();
    context.arc(px, py, heard === i ? 9 : 6, 0, 7);
    context.fill();
    context.stroke();
    spots.push({ i, x: px, y: py });
    const long = context.measureText(s.name).width, left = px + 12 + long > wide ? px - 12 - long : px + 12;
    let top = py + 5;
    while (taken.some((b) => Math.abs(b.top - top) < 15 && left < b.to && left + long > b.from)) top += 15;
    taken.push({ top, from: left, to: left + long });
    context.lineWidth = 3;
    context.strokeText(s.name, left, top);
    context.lineWidth = 1;
    context.fillStyle = "#fff";
    context.fillText(s.name, left, top);
  });
  const without = stations.filter((_, i) => !points[i]).map((s) => s.name);
  canvas.setAttribute("aria-label", t("Map with {} stations and {} callsigns", spots.length, calls.length));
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
$("frequency").onchange = () => tune(parseFloat($("frequency").value.replace(",", ".")) * 1e3);
$("mode").append(...MODES.map((m) => make("option", m, { value: m })));
$("mode").onchange = () => tune(wish.frequency, $("mode").value);
player.volume = saved.volume ?? 0.7;
$("volume").value = player.volume * 100;
$("volume").oninput = () => {
  player.setVolume($("volume").value / 100);
  saved.volume = player.volume;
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
    // From the date line to the east and from the north pole to the south, in tenths of a degree.
    const text = await (await fetch("/land.txt")).text();
    land = text.trim().split("\n").map((ring) => ring.split(" ").map((p) => p.split(",")).map(([x, y]) => [x / 10 - 180, 90 - y / 10]));
  } catch { /* The list works without the map. */ }
  await look();
  // The others are asked only now, and their radios may have to begin first.
  for (const wait of [3e3, 14e3]) setTimeout(look, wait);
  setInterval(look, 20e3);
})();
