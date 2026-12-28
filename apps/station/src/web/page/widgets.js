// SPDX-License-Identifier: MPL-2.0
// Makes the lines that put this station on another website.

import { accent, khz, remember, remembered } from "./shared.js";
import "./more-words.js";
import { choose, t } from "./words.js";

const $ = (id) => document.getElementById(id);
const KINDS = {
  player: ["Player", "One frequency, such as a net, a repeater or a beacon"],
  receiver: ["Receiver", "The whole receiver with waterfall and tuning"],
  card: ["Station card", "Antenna, radio, computer and free places"],
  activity: ["How lively the bands are", "For a home page: which band is worth a visit now"],
  decodes: ["Read messages", "FT8, FT4 and Morse code as they arrive, for a screen at the club"],
  event: ["Next event", "The next net, class or contest with the time until then"],
  map: ["Map", "Whom the station hears right now, for schools and talks"],
  badge: ["Badge", "A small picture for forums and pages that allow nothing else"],
};
const HEIGHTS = { receiver: 640, player: 232, card: 260, activity: 200, decodes: 620, event: 150, map: 330 };
const saved = remembered();
$("accent").value = accent();
let station, kind = "player", waits;

const quoted = (text) => text.replaceAll("&", "&amp;").replaceAll('"', "&quot;").replaceAll("<", "&lt;");

/** The address of the widget with what is chosen. */
function address() {
  const parts = {};
  const tuned = kind === "player" || kind === "receiver";
  if (tuned) {
    parts.f = parseFloat($("frequency").value.replace(",", ".")) || khz(station.bands[$("band").value].frequency);
    parts.m = $("mode").value;
    if (station.bands.length > 1) parts.b = $("band").value;
  }
  const wishes = {};
  if (kind === "player") {
    if ($("name").value.trim()) wishes.name = $("name").value.trim();
    if ($("tune").checked) wishes.tune = 1;
  }
  if (kind === "receiver") {
    for (const part of ["now", "station"]) if (!$(part).checked) wishes[part] = 0;
  } else {
    if ($("theme").value) wishes.theme = $("theme").value;
    if ($("accent").value !== accent()) wishes.accent = $("accent").value.slice(1);
  }
  if ($("lang").value) wishes.lang = $("lang").value;
  // The receiver has its frequency where the page has it too.
  const query = new URLSearchParams(kind === "receiver" ? wishes : { ...parts, ...wishes }).toString();
  return `${location.origin}/widget/${kind}` + (query && "?" + query) + (kind === "receiver" ? "#" + new URLSearchParams(parts) : "");
}

function codes(to) {
  const home = location.origin;
  if (kind === "badge") {
    return [["For most websites", `<a href="${home}/"><img src="${home}/badge.svg" alt="${quoted(station.title)}" height="28"></a>`],
      ["For forums", `[url=${home}/][img]${home}/badge.svg[/img][/url]`], ["Markdown", `[![${station.title}](${home}/badge.svg)](${home}/)`]];
  }
  const name = quoted(kind === "player" ? $("name").value.trim() || `${station.title}, ${$("frequency").value} kHz` : station.title), safe = quoted(to);
  const wide = kind === "receiver" ? "" : ";max-width:460px";
  return [["For most websites", `<a href="${safe}" data-perfect-sdr>${name}</a>\n<script async src="${home}/widget.js"></script>`],
    ["Where scripts are not allowed", `<iframe src="${safe}" title="${name}" loading="lazy" allow="autoplay" style="width:100%${wide};height:${HEIGHTS[kind]}px;border:0"></iframe>`]];
}

function show() {
  $("what").textContent = t(KINDS[kind][1]);
  for (const button of $("kinds").children) button.setAttribute("aria-pressed", button.dataset.kind === kind);
  for (const label of document.querySelectorAll("[data-for]")) label.hidden = !label.dataset.for.split(" ").includes(kind);
  $("asks").hidden = kind !== "player" && kind !== "receiver";
  $("hint").hidden = kind === "badge";
  $("plain").hidden = location.protocol === "https:";
  $("name").placeholder = t("Such as Our net on Sundays");
  const to = address();
  $("codes").replaceChildren(...codes(to).map(([title, code]) => {
    const one = document.createElement("div"), name = document.createElement("b"), copy = document.createElement("button"), text = document.createElement("textarea");
    [name.textContent, copy.textContent, copy.className, copy.type] = [t(title), t("Copy"), "c", "button"];
    [text.value, text.readOnly, text.rows, text.spellcheck] = [code, true, Math.min(code.length / 60 + 1, 5), false];
    text.setAttribute("aria-label", t(title));
    copy.setAttribute("aria-label", `${t("Copy")}: ${t(title)}`);
    copy.onclick = async () => {
      text.select();
      try {
        await navigator.clipboard.writeText(code);
      } catch {
        // Pages without encryption may only do it the old way.
        document.execCommand("copy");
      }
      copy.textContent = t("Copied");
      setTimeout(() => copy.textContent = t("Copy"), 2000);
    };
    one.append(name, copy, text);
    return one;
  }));
  clearTimeout(waits);
  waits = setTimeout(() => preview(to), 400);
}

function preview(to) {
  if ($("preview").dataset.shown === to) return;
  $("preview").dataset.shown = to;
  let view;
  if (kind === "badge") {
    view = document.createElement("img");
    [view.src, view.alt] = ["/badge.svg", station.title];
  } else {
    view = document.createElement("iframe");
    [view.src, view.title, view.allow] = [to, t("Preview"), "autoplay"];
    view.style.height = HEIGHTS[kind] + "px";
    if (kind !== "receiver") view.style.maxWidth = "460px";
  }
  $("preview").replaceChildren(view);
}

addEventListener("message", (e) => {
  const view = $("preview").firstChild;
  if (kind !== "receiver" && e.source === view?.contentWindow && e.data?.perfectSdr > 0) view.style.height = Math.ceil(e.data.perfectSdr) + "px";
});

function useBand() {
  const band = station.bands[$("band").value];
  $("frequency").value = +(band.frequency / 1000).toFixed(3);
  $("mode").value = band.mode;
}

function speak() {
  $("language").value = choose(saved.language);
  for (const button of $("kinds").children) button.textContent = t(KINDS[button.dataset.kind][0]);
  if (station) show();
}

async function start() {
  for (const name of Object.keys(KINDS)) {
    const button = document.createElement("button");
    [button.className, button.type, button.dataset.kind] = ["c", "button", name];
    button.onclick = () => {
      kind = name;
      show();
    };
    $("kinds").append(button);
  }
  $("mode").replaceChildren(...["LSB", "USB", "CW", "AM", "NFM", "WFM"].map((m) => new Option(m, m)));
  speak();
  station = await (await fetch("/station.json")).json();
  $("band").replaceChildren(...station.bands.map((b, i) => new Option(b.name, i)));
  useBand();
  show();
}
$("band").onchange = () => {
  useBand();
  show();
};
$("wishes").oninput = () => show();
$("wishes").onsubmit = (e) => e.preventDefault();
$("language").onchange = () => {
  saved.language = $("language").value;
  remember(saved);
  speak();
};
start();
