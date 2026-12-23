import { expect, it } from "vitest";
import type { ImageUpdate } from "./api";
import { isOutdated, updateOf, updateSummary } from "./imageUpdates";

const u = (container: string, state: ImageUpdate["state"], image = "nginx:1"): ImageUpdate => ({ container, image, state, detail: null });

it("matches a container by its short id, and only for the image that was checked", () => {
  const list = [u("abc123def", "newer")];
  expect(updateOf({ id: "abc123", image: "nginx:1" }, list)?.state).toBe("newer");
  expect(updateOf({ id: "abc123", image: "nginx:2" }, list)).toBeNull();
  expect(updateOf({ id: "zzz", image: "nginx:1" }, list)).toBeNull();
  expect(updateOf({ id: "abc123", image: "nginx:1" }, null)).toBeNull();
});

it("says what is behind and what is unknown", () => {
  expect(isOutdated(u("a", "downloaded"))).toBe(true);
  expect(isOutdated(null)).toBe(false);
  expect(updateSummary([u("a", "current"), u("b", "local")])).toBe("No newer images found");
  expect(updateSummary([u("a", "newer")])).toBe("1 container has a newer image");
  expect(updateSummary([u("a", "newer"), u("b", "downloaded"), u("c", "unknown")])).toBe("2 containers have a newer image; 1 couldn't be checked");
});
