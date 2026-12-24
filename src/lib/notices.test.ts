import { describe, expect, it } from "vitest";
import { addNotice, leave, missed, MOST_NOTICES, Notice } from "./notices";

const say = (list: Notice[], id: number, title: string, kind: Notice["kind"] = "error") => addNotice(list, { id, kind, title, at: id });

describe("notices", () => {
  it("lists the newest first", () => {
    expect(say(say([], 1, "a"), 2, "b").map((n) => n.title)).toEqual(["b", "a"]);
  });
  it("counts the same words instead of repeating them", () => {
    const l = say(say(say([], 1, "a"), 2, "b"), 3, "a");
    expect(l.map((n) => [n.title, n.times, n.id])).toEqual([["a", 2, 3], ["b", 1, 2]]);
  });
  it("counts one as missed once it left the screen by itself", () => {
    const l = say([], 1, "a");
    expect(missed(l)).toBe(0);
    expect(missed(leave(l, 1))).toBe(1);
  });
  it("doesn't miss one already seen, until it is said again", () => {
    const l = say([], 1, "a").map((n): Notice => ({ ...n, state: "seen" }));
    expect(missed(leave(l, 1))).toBe(0);
    expect(missed(leave(say(l, 2, "a"), 2))).toBe(1);
  });
  it("doesn't call confirmations missed", () => {
    expect(missed(leave(leave(say(say([], 1, "saved", "success"), 2, "note", "info"), 1), 2))).toBe(1);
  });
  it("keeps the last ones only", () => {
    let l: Notice[] = [];
    for (let i = 0; i < MOST_NOTICES + 5; i++) l = say(l, i, `n${i}`);
    expect(l.length).toBe(MOST_NOTICES);
    expect(l[0].title).toBe(`n${MOST_NOTICES + 4}`);
  });
});
