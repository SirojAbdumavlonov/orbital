// After a build: what every launch loads (the scripts index.html names) must
// stay small and free of the code editor and the terminal. Run by `npm run build`.
import { readFileSync, statSync } from "node:fs";
import { join } from "node:path";

const MAX_MB = 1.2;
const dir = process.argv[2] ?? "dist";
const html = readFileSync(join(dir, "index.html"), "utf8");
const files = [...new Set([...html.matchAll(/(?:src|href)="[./]*(assets\/[^"]+\.js)"/g)].map((m) => m[1]))];
const mb = files.reduce((n, f) => n + statSync(join(dir, f)).size, 0) / 1e6;
const heavy = files.filter((f) => /monaco|editor|xterm/i.test(f) && !/CodeEditor/.test(f));
// The editor and terminal packages themselves, whatever the file is called.
const inside = files.filter((f) => /StandaloneCodeEditor|xterm-helper-textarea|setMonarchTokensProvider/.test(readFileSync(join(dir, f), "utf8")));
console.log(`Startup: ${files.length} scripts, ${mb.toFixed(2)} MB`);
if (!files.length || mb > MAX_MB || heavy.length || inside.length) {
  console.error(
    !files.length ? "No startup scripts found in index.html." :
    mb > MAX_MB ? `Startup is over ${MAX_MB} MB: something heavy is imported at launch. Load it with lazyView (src/lib/lazyView.tsx).` :
    `The code editor or terminal is loaded at launch (${[...new Set([...heavy, ...inside])].join(", ")}). Load it with lazyView.`,
  );
  process.exit(1);
}
