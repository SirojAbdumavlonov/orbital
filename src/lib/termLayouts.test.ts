import { expect, it } from "vitest";
import { capture, cleanRun, instantiate, parseSaved } from "./termLayouts";
import { keysOf, type Layout } from "./termLayout";

const tabs = [
  { key: "t1", title: "logs", cwd: "/var/log", root: true },
  { key: "t2", title: "shell", cwd: null, root: false },
  { key: "t3", title: "app", cwd: "/srv/app", root: false },
];
const layout: Layout = { k: "split", dir: "row", ratio: 0.4, a: { k: "pane", key: "t2" }, b: { k: "split", dir: "column", ratio: 0.5, a: { k: "pane", key: "t1" }, b: { k: "pane", key: "t3" } } };

it("saves the arrangement with each terminal's folder, root and start command", () => {
  const c = capture(layout, tabs, { t1: "tail -f syslog\n", t3: "" })!;
  expect(c.slots.map((s) => s.title)).toEqual(["shell", "logs", "app"]);
  expect(c.slots[1]).toEqual({ title: "logs", cwd: "/var/log", root: true, run: "tail -f syslog" });
  expect(capture(null, tabs)).toBeNull();
});

it("opens again as the same arrangement over the new terminals", () => {
  const c = capture(layout, tabs)!;
  const back = instantiate(c.tree, ["n7", "n8", "n9"]);
  expect(keysOf(back)).toEqual(["n7", "n8", "n9"]);
  expect(back).toMatchObject({ k: "split", dir: "row", ratio: 0.4 });
});

it("keeps start commands to one plain line", () => {
  expect(cleanRun("ls\nrm -rf /\r")).toBe("ls rm -rf /");
  expect(cleanRun("x".repeat(999)).length).toBe(300);
});

it("ignores damaged saved layouts", () => {
  const good = { id: "a", name: "ok", slots: [{ title: "a", cwd: null, root: false, run: "" }, { title: "b", cwd: null, root: false, run: "" }], tree: { k: "split", dir: "row", ratio: 0.5, a: { k: "pane", slot: 0 }, b: { k: "pane", slot: 1 } } };
  expect(parseSaved([good, { ...good, id: "b", tree: { k: "pane", slot: 5 } }, "x", null, { ...good, id: "c", slots: [] }]).map((l) => l.id)).toEqual(["a"]);
  expect(parseSaved({})).toEqual([]);
});
