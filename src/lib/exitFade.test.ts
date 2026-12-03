import { describe, expect, it } from "vitest";
import { exitTargets } from "./exitFade";

type N = { cls: string; kids?: N[] };
const isLayer = (n: N) => /scrim|modal|cmdk/.test(n.cls);
const contains = (o: N, i: N) => !!o.kids?.includes(i);
const pick = (removed: N[], added: N[] = []) => exitTargets(removed, added, isLayer, contains);

describe("closing animation targets", () => {
  it("picks a removed dialog with its scrim once", () => {
    const modal = { cls: "modal" };
    const scrim = { cls: "scrim", kids: [modal] };
    expect(pick([scrim, modal])).toEqual([scrim]);
  });
  it("picks the command menu's overlay and content", () => {
    const o = { cls: "scrim cmdk-scrim" };
    const c = { cls: "cmdk" };
    expect(pick([o, c])).toEqual([o, c]);
  });
  it("skips one dialog replaced by the next, and anything else", () => {
    expect(pick([{ cls: "scrim" }], [{ cls: "scrim" }])).toEqual([]);
    expect(pick([{ cls: "toast" }])).toEqual([]);
  });
});
