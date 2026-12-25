// Собирает assets/ipv4-country.bin и ui/world.js из открытых наборов данных.
//   npm i world-atlas topojson-client d3-geo i18n-iso-countries @ip-location-db/geo-whois-asn-country
//   node build-geo.mjs <папка с node_modules> <папка multivpn>
import fs from "fs";
import path from "path";
import { createRequire } from "module";
const [, , deps, out] = process.argv;
const require = createRequire(path.resolve(deps, "x.js"));
const { feature } = require("topojson-client");
const d3 = require("d3-geo");
const iso = require("i18n-iso-countries");

// Адреса: отсортированные записи по 6 байт, начало диапазона (u32 LE) и код страны. "--" это дырка.
const rows = fs.readFileSync(path.join(deps, "node_modules/@ip-location-db/geo-whois-asn-country/geo-whois-asn-country-ipv4-num.csv"), "utf8").trim().split("\n");
const recs = [];
let next = 0;
const add = (start, cc) => { if (recs.at(-1)?.[1] !== cc) recs.push([start, cc]); };
for (const r of rows) {
  const [a, b, cc] = r.trim().split(",");
  if (+a > next) add(next, "--");
  add(+a, cc);
  next = +b + 1;
}
if (next < 2 ** 32) add(next, "--");
const buf = Buffer.alloc(recs.length * 6);
recs.forEach(([s, cc], i) => { buf.writeUInt32LE(s, i * 6); buf.write(cc, i * 6 + 4, "latin1"); });
fs.writeFileSync(path.join(out, "assets/ipv4-country.bin"), buf);

// Глобус: точки равномерно по сфере, оставляем попавшие на сушу, группируем по странам.
const load = (n) => { const t = require(`world-atlas/countries-${n}.json`); return feature(t, t.objects.countries).features; };
const N = 11000, dots = {}, centers = {};
const shapes = load("110m").map((f) => ({ f, cc: iso.numericToAlpha2(f.id) ?? "--", box: d3.geoBounds(f) }));
const inBox = ([[w, s], [e, n]], [x, y]) => y >= s && y <= n && (w <= e ? x >= w && x <= e : x >= w || x <= e);
for (let i = 0; i < N; i++) {
  const lat = (Math.asin(1 - (2 * (i + 0.5)) / N) * 180) / Math.PI;
  const lon = ((((i * 137.50776405) % 360) + 540) % 360) - 180;
  const hit = shapes.find((s) => inBox(s.box, [lon, lat]) && d3.geoContains(s.f, [lon, lat]));
  if (hit) (dots[hit.cc] ??= []).push(+lon.toFixed(1), +lat.toFixed(1));
}
// Центр берём по самому большому куску страны, иначе у Франции или США он уезжает в океан.
for (const f of load("50m")) {
  const cc = iso.numericToAlpha2(f.id);
  if (!cc) continue;
  const polys = f.geometry.type === "Polygon" ? [f.geometry.coordinates] : f.geometry.coordinates;
  const main = polys.map((c) => ({ type: "Polygon", coordinates: c })).sort((a, b) => d3.geoArea(b) - d3.geoArea(a))[0];
  centers[cc] = d3.geoCentroid(main).map((v) => +v.toFixed(1));
}
fs.writeFileSync(path.join(out, "ui/world.js"), `// Создан tools/build-geo.mjs\nconst WORLD = ${JSON.stringify({ dots, centers })};\n`);
console.log({ ranges: recs.length, bin: buf.length, land: Object.values(dots).flat().length / 2, countries: Object.keys(centers).length, DE: centers.DE, UA: centers.UA, FR: centers.FR });
