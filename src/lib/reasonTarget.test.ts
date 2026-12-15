import { describe, expect, it } from "vitest";
import { reasonTarget } from "./health";

describe("reasonTarget", () => {
  it("sends each kind of problem to where it is looked into", () => {
    expect(reasonTarget("Disk /var/lib/docker 91%")).toEqual({ tab: "monitor" });
    expect(reasonTarget("Memory 93% used")).toEqual({ tab: "monitor" });
    expect(reasonTarget("shop-worker failed")).toEqual({ tab: "services" });
    expect(reasonTarget("3 services failed (a, b, c)")).toEqual({ tab: "services" });
    expect(reasonTarget("Container api keeps restarting")).toEqual({ tool: "docker" });
    expect(reasonTarget("2 more containers in trouble")).toEqual({ tool: "docker" });
  });
});
