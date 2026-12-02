import { describe, expect, it } from "vitest";
import { importableCount } from "./sshImportable";

const c = (x: object) => ({ key: "k", name: "n", aliases: [], importable: true, existingId: null, jumpOnly: false, ...x }) as any;

describe("offering Import from ~/.ssh/config", () => {
  it("counts hosts that can be added now", () => {
    expect(importableCount({ path: "~/.ssh/config", found: true, notes: [], candidates: [c({}), c({ existingId: "p1" }), c({ importable: false }), c({ jumpOnly: true })] })).toBe(1);
  });
  it("offers nothing for a missing or empty file", () => {
    expect(importableCount({ path: "~/.ssh/config", found: false, notes: [], candidates: [] })).toBe(0);
    expect(importableCount({ path: "~/.ssh/config", found: true, notes: [], candidates: [] })).toBe(0);
    expect(importableCount(null)).toBe(0);
  });
});
