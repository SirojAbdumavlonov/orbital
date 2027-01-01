import { expect, it } from "vitest";
import { compareLooks } from "./aiSessions";
import { AiSession, AiState } from "./api";

const at = (state: AiState, pane = "%1"): AiSession => ({ pane, session: "orbital-ai-claude-1", window: 1, program: "claude", name: "Claude Code", ours: true, state, folder: "/srv/shop", title: null, created: 1, screen: [] });

/** Looks one after another, `[seconds, state]`; returns what was said at each. */
function run(...looks: [number, AiState][]) {
  let w: ReturnType<typeof compareLooks>["next"] | undefined;
  return looks.map(([s, state]) => {
    const r = compareLooks(w, [at(state)], s * 1000);
    w = r.next;
    return r.news.map((n) => n.kind).join();
  });
}

it("says when real work finishes, once", () => {
  expect(run([1, "working"], [11, "working"], [21, "ready"], [31, "ready"])).toEqual(["", "", "done", ""]);
  expect(run([1, "working"], [60, "ended"], [70, "ended"])).toEqual(["", "ended", ""]);
});

it("keeps quiet about a few seconds of typing, and about what was done before Orbital looked", () => {
  expect(run([1, "ready"], [11, "working"], [21, "ready"])).toEqual(["", "", ""]);
  expect(run([1, "ready"])).toEqual([""]);
});

it("says at once that an answer is needed, and counts the work before the question", () => {
  expect(run([1, "waiting"], [11, "waiting"])).toEqual(["waiting", ""]);
  expect(run([1, "working"], [20, "waiting"], [30, "working"], [35, "ready"])).toEqual(["", "waiting", "", "done"]);
});

it("does not take a new session for an old one with the same number", () => {
  const first = compareLooks(undefined, [at("working")], 1000);
  const r = compareLooks(first.next, [{ ...at("ready"), session: "orbital-ai-codex-2" }], 60_000);
  expect(r.news).toEqual([]);
  expect(r.next.busySince).toEqual({});
});
