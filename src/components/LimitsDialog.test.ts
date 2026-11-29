import { describe, expect, it } from "vitest";
import { emptyDraft, fromDraft, shownValue, toDraft } from "./LimitsDialog";

describe("service limits form", () => {
  it("turns fields into limits, empty meaning none", () => {
    const r = fromDraft({ ...emptyDraft, restart: "on-failure", restartSec: "5", memoryMax: "512m", cpuQuota: "50", nofile: "65536" });
    expect(r).toEqual({ limits: { restart: "on-failure", restartSec: 5, memoryMax: "512M", cpuQuota: "50%", tasksMax: null, nofile: 65536, nice: null } });
    expect(fromDraft(emptyDraft)).toEqual({ limits: { restart: null, restartSec: null, memoryMax: null, cpuQuota: null, tasksMax: null, nofile: null, nice: null } });
  });
  it("names the first wrong field", () => {
    expect(fromDraft({ ...emptyDraft, memoryMax: "lots" })).toHaveProperty("error");
    expect(fromDraft({ ...emptyDraft, memoryMax: "8M" })).toHaveProperty("error");
    expect(fromDraft({ ...emptyDraft, cpuQuota: "0.5" })).toHaveProperty("error");
    expect(fromDraft({ ...emptyDraft, nice: "30" })).toHaveProperty("error");
    expect(fromDraft({ ...emptyDraft, tasksMax: "2" })).toHaveProperty("error");
    expect(fromDraft({ ...emptyDraft, restartSec: "1.5" })).toHaveProperty("error");
  });
  it("reads saved limits back into the form", () => {
    expect(toDraft({ memoryMax: "1G", nice: -5 })).toEqual({ ...emptyDraft, memoryMax: "1G", nice: "-5" });
  });
  it("shows systemd's values in the form's units", () => {
    expect(shownValue("MemoryMax", "infinity")).toBe("none");
    expect(shownValue("MemoryMax", String(512 * 1024 * 1024))).toBe("512M");
    expect(shownValue("MemoryMax", String(2 * 1024 ** 3))).toBe("2G");
    expect(shownValue("CPUQuotaPerSecUSec", "500ms")).toBe("50%");
    expect(shownValue("CPUQuotaPerSecUSec", "2s")).toBe("200%");
    expect(shownValue("Nice", "5")).toBe("5");
  });
});
