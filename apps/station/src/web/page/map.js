// SPDX-License-Identifier: MPL-2.0
// A map with stations and those whom they hear, and where it is night.

/** Not drawn closer than so many degrees, or the coast would be only lines. */
const CLOSEST = 14;
let land = [];

export async function loadLand() {
  // From the date line to the east and from the north pole to the south, in tenths of a degree.
  const text = await (await fetch("/land.txt")).text();
  land = text.trim().split("\n").map((ring) => ring.split(" ").map((p) => p.split(",")).map(([x, y]) => [x / 10 - 180, 90 - y / 10]));
}

/** The middle of a grid locator: `[longitude, latitude]`. */
export function place(grid) {
  if (!/^[A-R]{2}\d\d([A-X]{2})?/i.test(grid ?? "")) return null;
  const g = grid.toUpperCase(), n = (i, from) => g.charCodeAt(i) - from;
  const fine = g.length >= 6;
  return [n(0, 65) * 20 + n(2, 48) * 2 - 180 + (fine ? (n(4, 65) + 0.5) / 12 : 1), n(1, 65) * 10 + n(3, 48) - 90 + (fine ? (n(5, 65) + 0.5) / 24 : 0.5)];
}

/** Where the sun is above, for the night: `[longitude, latitude]`. Good to half a degree. */
function sun(date) {
  const day = (date - Date.UTC(date.getUTCFullYear(), 0, 0)) / 864e5, turn = 2 * Math.PI * (day - 81) / 365.25;
  const late = 9.87 * Math.sin(2 * turn) - 7.53 * Math.cos(turn) - 1.5 * Math.sin(turn);
  return [180 - ((date.getUTCHours() * 60 + date.getUTCMinutes() + late) / 4), 23.44 * Math.sin(turn)];
}

/** Draws `stations`, each with `name`, `point` and `is_there`, and `calls`, each with `point` and `at`, which says for each station whether it
 *  hears them. `heard` are the numbers of the stations whose lines are shown, none is all. Gives back where on the canvas the stations are. */
export function drawMap(canvas, stations, calls, color, heard = []) {
  const ratio = devicePixelRatio || 1, wide = canvas.clientWidth, high = canvas.clientHeight;
  if (!wide || !land.length) return [];
  [canvas.width, canvas.height] = [Math.round(wide * ratio), Math.round(high * ratio)];
  const context = canvas.getContext("2d");
  context.scale(ratio, ratio);
  const points = stations.map((s) => s.point);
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
  for (const c of calls) {
    const [cx, cy] = [x(c.point[0]), y(c.point[1])];
    c.at.forEach((a, i) => {
      if (!a || !points[i] || heard.length && !heard.includes(i)) return;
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
  const spots = [], taken = [];
  context.font = "600 13px Roboto, system-ui, sans-serif";
  stations.forEach((s, i) => {
    if (!points[i]) return;
    const [px, py] = [x(points[i][0]), y(points[i][1])];
    context.fillStyle = s.is_there ? color : "#777";
    context.strokeStyle = "#000";
    context.beginPath();
    context.arc(px, py, heard.includes(i) ? 9 : 6, 0, 7);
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
  return spots;
}
