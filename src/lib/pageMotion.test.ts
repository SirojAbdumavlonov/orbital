import { expect, it } from "vitest";
import { pageMotion } from "./pageMotion";

const files = { sid: "a", tab: "files", cwd: "/" };
const term = { sid: "a", tab: "terminal" };

it("comes from the side you're going to", () => {
  expect(pageMotion(files, term, "back")).toBe("back");
  expect(pageMotion({ global: "settings" }, null, "forward")).toBe("forward");
});

it("keeps the usual fade when something is opened", () => {
  expect(pageMotion(files, term, "pointer")).toBeNull();
  expect(pageMotion(files, { sid: "b", tab: "files" }, "key")).toBeNull();
  expect(pageMotion(files, { global: "activity" }, "key")).toBeNull();
});

it("switches tabs at once from the keyboard", () => {
  expect(pageMotion(files, term, "key")).toBe("instant");
});

it("leaves a page alone when only its folder changes", () => {
  expect(pageMotion(files, { ...files, cwd: "/etc" }, "back")).toBeUndefined();
});
