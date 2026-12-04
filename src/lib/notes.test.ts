import { expect, it } from "vitest";
import { findNotes, noteName, noteTitle, parseNotes } from "./notes";

it("previews a note by its first line", () => {
  expect(noteTitle("\n\n# Shop API\n- deploy")).toBe("Shop API");
  expect(noteTitle("   ")).toBe("");
  expect(noteTitle("x".repeat(200)).length).toBe(80);
});

it("keeps the single note of earlier versions and reads the list", () => {
  expect(parseNotes('{"text":"# Shop","updated":5}')).toEqual([{ id: "first", title: "", text: "# Shop", updated: 5 }]);
  expect(parseNotes('{"v":2,"notes":[{"id":"a","title":"Deploy","text":"x","updated":1},{"bad":1}]}')).toHaveLength(1);
  expect(parseNotes("nonsense")).toEqual([]);
  expect(parseNotes(null)).toEqual([]);
});

it("names and finds notes", () => {
  const notes = [
    { id: "a", title: "Deploy", text: "run make release", updated: 0 },
    { id: "b", title: "", text: "# On call\nops team", updated: 0 },
  ];
  expect(notes.map(noteName)).toEqual(["Deploy", "On call"]);
  expect(findNotes(notes, "ops call").map((n) => n.id)).toEqual(["b"]);
  expect(findNotes(notes, "")).toHaveLength(2);
});
