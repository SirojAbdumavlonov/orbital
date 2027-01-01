import { describe, expect, it } from "vitest";
import { groupHidden, hiddenAfterMove, parseHidden, serverHidden, withGroupShown } from "./hiddenServers";

describe("servers hidden from the sidebar", () => {
  it("hides a group with the groups inside it, not one that only looks alike", () => {
    expect(groupHidden("old", ["old"])).toBe(true);
    expect(groupHidden("old/eu", ["old"])).toBe(true);
    expect(groupHidden("older", ["old"])).toBe(false);
    expect(groupHidden("", ["old"])).toBe(false);
  });

  it("hides a server by itself or through its group", () => {
    const h = { groups: ["old"], servers: ["b"] };
    expect(serverHidden({ id: "a", groupName: " old / eu " }, h)).toBe(true);
    expect(serverHidden({ id: "b", groupName: null }, h)).toBe(true);
    expect(serverHidden({ id: "c", groupName: null }, h)).toBe(false);
  });

  it("shows a group again together with the ones it is inside", () => {
    expect(withGroupShown(["a", "a/b", "a/c", "x"], "a/b")).toEqual(["a/c", "x"]);
  });

  it("follows a group that is renamed, moved or deleted", () => {
    expect(hiddenAfterMove(["a", "a/b", "x"], "a", "z")).toEqual(["z", "z/b", "x"]);
    // Deleting a hidden group lets what was in it show; a hidden group inside stays hidden.
    expect(hiddenAfterMove(["a", "a/b"], "a", "", true)).toEqual(["b"]);
  });

  it("reads only what makes sense", () => {
    expect(parseHidden('{"groups":["a",3,""],"servers":null}')).toEqual({ groups: ["a"], servers: [] });
    expect(parseHidden("nonsense")).toEqual({ groups: [], servers: [] });
    expect(parseHidden("null")).toEqual({ groups: [], servers: [] });
    expect(parseHidden(null)).toEqual({ groups: [], servers: [] });
  });
});
