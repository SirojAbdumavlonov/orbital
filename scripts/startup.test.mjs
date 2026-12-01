import { readFileSync, existsSync, statSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const SRC = fileURLToPath(new URL("../src", import.meta.url));

/** Every file and package reached from `entry` through ordinary (not on-demand, not type-only) imports. */
function loadedAtStart(entry) {
  const files = new Set();
  const packages = new Set();
  const visit = (file) => {
    if (files.has(file)) return;
    files.add(file);
    if (!/\.tsx?$/.test(file)) return;
    const code = readFileSync(file, "utf8");
    for (const m of code.matchAll(/^(?:import|export)\s+(?!type\b)(?:[^"';]*?\sfrom\s+)?"([^"]+)"/gm)) {
      const spec = m[1];
      if (!spec.startsWith(".")) {
        packages.add(spec);
        continue;
      }
      const base = resolve(dirname(file), spec.replace(/\?.*$/, ""));
      const hit = [base, `${base}.ts`, `${base}.tsx`].find((f) => existsSync(f) && statSync(f).isFile());
      if (hit) visit(hit);
    }
  };
  visit(entry);
  return { files, packages };
}

describe("what every launch loads", () => {
  const { files, packages } = loadedAtStart(join(SRC, "main.tsx"));
  const names = [...files].map((f) => relative(SRC, f).replace(/\\/g, "/"));

  it("follows the app's own imports", () => {
    expect(names).toContain("App.tsx");
    expect(names).toContain("components/Sidebar.tsx");
    expect(packages).toContain("react");
  });
  it("has no page but Files: the others load when first shown", () => {
    expect(names.filter((n) => n.startsWith("views/"))).toEqual(["views/FilesView.tsx"]);
  });
  it("has neither the code editor nor the terminal", () => {
    expect([...packages].filter((p) => /monaco|xterm/.test(p))).toEqual([]);
    expect(names).not.toContain("lib/monaco.ts");
  });
});
