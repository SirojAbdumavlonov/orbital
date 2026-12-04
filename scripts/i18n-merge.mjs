// Adds translations to src/i18n/ru.json and uz.json from lines of
// `index|Russian|Uzbek`, where the index points into a catalogue written by
// i18n-extract.mjs:  node scripts/i18n-merge.mjs catalog.json file…
import { readFileSync, writeFileSync } from "node:fs";

const [catalog, ...files] = process.argv.slice(2);
const keys = JSON.parse(readFileSync(catalog, "utf8")).map(([k]) => k);
const out = { ru: JSON.parse(readFileSync("src/i18n/ru.json", "utf8")), uz: JSON.parse(readFileSync("src/i18n/uz.json", "utf8")) };
const holes = (s) => [...s.matchAll(/\{\d\}/g)].map((m) => m[0]).sort().join("");
let bad = 0;
for (const f of files) {
  for (const line of readFileSync(f, "utf8").split("\n")) {
    if (!line.trim()) continue;
    const [i, ru, uz, extra] = line.split("|");
    const key = keys[Number(i)];
    if (key === undefined || !uz || extra !== undefined || holes(ru) !== holes(key) || holes(uz) !== holes(key)) {
      console.log("skipped:", line.slice(0, 80), "←", key?.slice(0, 80));
      bad++;
      continue;
    }
    out.ru[key] = ru;
    out.uz[key] = uz;
  }
}
for (const [l, d] of Object.entries(out)) writeFileSync(`src/i18n/${l}.json`, JSON.stringify(d, null, 1) + "\n");
console.log(`added; ${bad} line(s) skipped`);
