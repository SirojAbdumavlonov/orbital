import { describe, expect, it } from "vitest";
import { areaOfCategory, suggestTools, TOOL_AREA } from "./toolAreas";
import { ALWAYS_TOOLS } from "../store";

const calm = { open: [], found: [], diskPct: 40, memPct: 30, load: 0.2, failedServices: 0 };

describe("suggested tabs", () => {
  it("starts a quiet server with Checkup and Updates", () => {
    expect(suggestTools(calm).map((s) => s.id)).toEqual(["checkup", "updates"]);
  });
  it("puts problems first, with the reason", () => {
    const s = suggestTools({ ...calm, failedServices: 2, diskPct: 92, found: ["docker", "nginx"] });
    expect(s[0]).toEqual({ id: "checkup", why: "2 services failed" });
    expect(s[1]).toEqual({ id: "cleanup", why: "disk 92% full" });
    expect(s.map((x) => x.id)).toEqual(["checkup", "cleanup", "docker", "nginx"]);
  });
  it("suggests Processes when the server is busy", () => {
    expect(suggestTools({ ...calm, memPct: 95 })[0]).toEqual({ id: "processes", why: "memory 95% used" });
    expect(suggestTools({ ...calm, load: 2 })[0].id).toBe("processes");
  });
  it("leaves out tabs already open", () => {
    expect(suggestTools({ ...calm, open: ["checkup", "updates"] })).toEqual([]);
  });
  it("gives every always-available tool an area", () => {
    expect(ALWAYS_TOOLS.filter((id) => !TOOL_AREA[id])).toEqual([]);
    expect(areaOfCategory("Web server")).toBe("web");
    expect(areaOfCategory("Database")).toBe("data");
    expect(areaOfCategory("Access")).toBe("security");
    expect(areaOfCategory("Certificates")).toBe("security");
    expect(areaOfCategory("Load balancer")).toBe("web");
    expect(areaOfCategory("Scheduling")).toBe("system");
  });
});
