import { describe, expect, it } from "vitest";
import { filePart, lineDiff } from "./lineDiff";

describe("a change as lines", () => {
  it("shows what goes and what comes, with a little around it", () => {
    expect(lineDiff("1\n2\n3\n4\n5\n6\n7\n8", "1\n2\n3\n4\nfive\n6\n7\n8")).toBe(" 2\n 3\n 4\n-5\n+five\n 6\n 7\n 8");
    expect(lineDiff("a\nb", "a\nb")).toBe("");
    expect(lineDiff("", "x")).toBe("-\n+x");
  });
  it("cuts long unchanged stretches", () => {
    const same = Array.from({ length: 50 }, (_, i) => `s${i}`).join("\n");
    const d = lineDiff(`a\n${same}\nb`, `A\n${same}\nB`);
    expect(d).toContain("\n…\n");
    expect(d.split("\n").length).toBeLessThan(15);
  });
  it("stays quick on big rewrites", () => {
    const t = (c: string) => Array.from({ length: 20_000 }, (_, i) => `${c}${i}`).join("\n");
    const at = performance.now();
    lineDiff(t("a"), t("b"));
    expect(performance.now() - at).toBeLessThan(2000);
  });
});

describe("the part of a file that is asked about", () => {
  const big = Array.from({ length: 400 }, (_, i) => `l${i + 1}`).join("\n");
  it("prefers what is selected, then everything, then what is around the cursor", () => {
    expect(filePart(big, "l5\nl6", 5)).toEqual({ text: "l5\nl6", lines: "the selected part" });
    expect(filePart("a\nb", "", 1)).toEqual({ text: "a\nb", lines: null });
    expect(filePart(big, "", 200).text.split("\n")).toContain("l200");
    expect(filePart(big, "", 1).lines).toBe("lines 1 to 150 of 400");
    expect(filePart(big, "", 400).text.endsWith("l400")).toBe(true);
  });
});
