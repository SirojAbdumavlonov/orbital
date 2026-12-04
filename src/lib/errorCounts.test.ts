import { expect, it } from "vitest";
import { addCount } from "./errorCounts";

it("counts only command names and error kinds", () => {
  let c = addCount({}, "connect", "AuthFailed");
  c = addCount(c, "connect", "AuthFailed");
  expect(c).toEqual({ "connect:AuthFailed": 2 });
  expect(addCount(c, "connect", "could not reach db.internal")).toBe(c);
  expect(addCount(c, "plugin:dialog|open", "Other")).toBe(c);
  expect(addCount(c, "connect", "Cancelled")).toBe(c);
  expect(addCount(c, "connect", undefined)).toBe(c);
});
