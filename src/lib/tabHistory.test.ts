import { describe, expect, it } from "vitest";
import { tabAfterClose } from "./tabHistory";

const open = ["files", "monitor", "terminal", "services", "activity", "tool:docker", "tool:nginx", "tool:alerts"];

describe("the tab after closing one", () => {
  it("goes back to the tab you were on before", () => {
    expect(tabAfterClose(open, ["files", "tool:docker", "monitor", "tool:alerts"], "tool:alerts")).toBe("monitor");
  });
  it("skips tabs that were closed meanwhile", () => {
    expect(tabAfterClose(open.filter((t) => t !== "tool:docker"), ["tool:docker", "tool:nginx"], "tool:nginx")).toBe("activity");
  });
  it("falls back to the tab on the left", () => {
    expect(tabAfterClose(open, [], "tool:nginx")).toBe("tool:docker");
    expect(tabAfterClose(open, ["tool:alerts"], "tool:alerts")).toBe("tool:nginx");
    expect(tabAfterClose(["tool:x"], [], "tool:x")).toBe("files");
  });
});
