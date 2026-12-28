// SPDX-License-Identifier: MPL-2.0
// What the page and the widgets have in common.

/** 10:15:30 in UTC, as everybody writes it down. */
export const utc = (seconds) => new Date(seconds * 1000).toISOString().slice(11, 19);

/** The color of the station, for what is drawn. */
export const accent = () => getComputedStyle(document.documentElement).getPropertyValue("--accent").trim() || "#e6c63c";

/** What the station knows about a message that it has read. */
export const facts = (d, language) => [utc(d.time), `${d.snr} dB`, d.country,
  d.km === null ? "" : `${d.rough ? "≈ " : ""}${d.km.toLocaleString(language)} km`].filter(Boolean).join(" · ");

export const khz = (hz, digits = 2) => (hz / 1000).toLocaleString("en", { minimumFractionDigits: digits, maximumFractionDigits: digits, useGrouping: false });

/** In dB of the radio, or if the owner has measured it in dBm and in S, whose steps are 6 dB below -73 dBm, on VHF below -93 dBm. */
export function strength(db, hz, isMeasured) {
  if (!isMeasured) return db.toFixed(0) + " dB";
  const nine = hz < 30e6 ? -73 : -93, over = Math.round((db - nine) / 10) * 10;
  const s = over > 0 ? `S9+${over}` : "S" + Math.max(0, Math.min(9, Math.round(9 + (db - nine) / 6)));
  return `${s} · ${db.toFixed(0)} dBm`;
}

/** The website around this page, or nothing if there is none or it says nothing. */
export function embedded() {
  if (self === top || !document.referrer) return "";
  const { hostname, host } = new URL(document.referrer);
  return host === location.host ? "" : hostname;
}

/** Tells the website around it how high this is. */
export const tell = (height) => self !== top && parent.postMessage({ perfectSdr: height }, "*");

/** Levels of a picture that was asked for, as the station sends them otherwise. */
export const stepsOf = (levels) => Uint8Array.from(levels, (db) => db === null ? 0 : Math.max(1, Math.min(127, Math.round((db + 170) / 1.5))));

/** Of all widgets of a station on one website only one is heard. `quiet` runs when another one begins. */
export function onlyOne(quiet) {
  const me = Math.random();
  try {
    const all = new BroadcastChannel("perfect-sdr");
    all.onmessage = ({ data }) => data !== me && quiet();
    return { mine: () => all.postMessage(me) };
  } catch {
    // Some browsers do not let a widget speak to others.
    return { mine() {} };
  }
}

/** What the visitor has chosen here before. Inside of other websites browsers may forbid it. */
export function remembered() {
  try {
    return JSON.parse(localStorage.getItem("perfect-sdr") ?? "{}");
  } catch {
    return {};
  }
}

export function remember(what) {
  try {
    localStorage.setItem("perfect-sdr", JSON.stringify(what));
  } catch { /* Then it counts only now. */ }
}
