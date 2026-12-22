import { expect, it } from "vitest";
import { addTerm, parseWorkspaces, profilesOf, removeTerm, renameTerm, type Workspace, type WsTerm } from "./workspaces";
import { keysOf } from "./termLayout";

const term = (key: string, profileId: string, extra: Partial<WsTerm> = {}): WsTerm => ({ key, profileId, title: key, cwd: null, root: false, ...extra });
const empty: Workspace = { id: "w", name: "Prod", terms: [], layout: null, active: null };

it("the first terminal is alone, the second goes beside it, later ones below", () => {
  const one = addTerm(empty, term("a", "p1"));
  expect(one).toMatchObject({ layout: null, active: "a" });
  const two = addTerm(one, term("b", "p2"));
  expect(keysOf(two.layout)).toEqual(["a", "b"]);
  expect(two.layout).toMatchObject({ k: "split", dir: "row" });
  expect(two.active).toBe("a"); // the one you are in stays
  const three = addTerm(two, term("c", "p1"));
  expect(keysOf(three.layout).sort()).toEqual(["a", "b", "c"]);
  expect(three.layout).toMatchObject({ k: "split", dir: "row", a: { k: "split", dir: "column" } });
});

it("closing a terminal gives its place to the rest, and one left means no layout", () => {
  const ws = addTerm(addTerm(addTerm(empty, term("a", "p1")), term("b", "p2")), term("c", "p3"));
  const two = removeTerm(ws, "b");
  expect(keysOf(two.layout).sort()).toEqual(["a", "c"]);
  const one = removeTerm(two, "a");
  expect(one.layout).toBeNull();
  expect(one.active).toBe("c");
  expect(removeTerm(one, "c")).toMatchObject({ terms: [], active: null });
});

it("lists each server once and renames only to a real name", () => {
  const ws = addTerm(addTerm(addTerm(empty, term("a", "p1")), term("b", "p2")), term("c", "p1"));
  expect(profilesOf(ws)).toEqual(["p1", "p2"]);
  expect(renameTerm(ws, "a", "  logs ").terms[0].title).toBe("logs");
  expect(renameTerm(ws, "a", "   ").terms[0].title).toBe("a");
});

it("reads saved workspaces and drops anything damaged", () => {
  const good = { id: "1", name: "Prod", active: "a", terms: [{ key: "a", profileId: "p1", title: "shell", cwd: "/srv", root: true, launch: { kind: "tmux", session: "main" }, startCmd: "tail -f x\n" }, { key: "b", profileId: "p2", title: "db", cwd: null, root: false }], layout: { k: "split", dir: "row", ratio: 0.4, a: { k: "pane", key: "a" }, b: { k: "pane", key: "b" } } };
  const [w] = parseWorkspaces([good, null, { id: 2 }, "x", { id: "3", name: "n", terms: "no" }]);
  expect(parseWorkspaces([good, null, { id: 2 }, "x"])).toHaveLength(1);
  expect(w.terms[0]).toMatchObject({ launch: { kind: "tmux", session: "main" }, startCmd: "tail -f x" });
  expect(keysOf(w.layout)).toEqual(["a", "b"]);
  expect(parseWorkspaces("nope")).toEqual([]);
});

it("refuses a layout naming terminals that are not there, a bad launch and a repeated key", () => {
  const bad = { id: "1", name: "x", terms: [term("a", "p1", { launch: { kind: "tmux", session: "a;rm -rf /" } as never }), term("a", "p1")], layout: { k: "split", dir: "row", ratio: 0.5, a: { k: "pane", key: "a" }, b: { k: "pane", key: "ghost" } }, active: "ghost" };
  const [w] = parseWorkspaces([bad]);
  expect(w.terms).toHaveLength(1);
  expect(w.terms[0].launch).toBeUndefined();
  expect(w.layout).toBeNull();
  expect(w.active).toBe("a");
});
