import { describe, expect, it } from "vitest";
import { fromContainerDraft, parseMemory, removalProblem, toContainerDraft } from "./ContainerLimitsDialog";

describe("container limits form", () => {
  it("reads sizes in M and G", () => {
    expect(parseMemory("512")).toBe(512);
    expect(parseMemory("512M")).toBe(512);
    expect(parseMemory("1.5g")).toBe(1536);
    expect(parseMemory("2GiB")).toBe(2048);
    expect(parseMemory("")).toBeNull();
    expect(parseMemory("4")).toBeUndefined();
    expect(parseMemory("lots")).toBeUndefined();
  });
  it("turns the form into limits and back", () => {
    expect(fromContainerDraft({ memory: "1G", cpus: "1.5", restart: "on-failure", retries: "5" })).toEqual({ limits: { memoryMb: 1024, cpus: 1.5, restart: "on-failure", maxRetries: 5 } });
    expect(fromContainerDraft({ memory: "", cpus: "", restart: "always", retries: "5" })).toEqual({ limits: { memoryMb: null, cpus: null, restart: "always", maxRetries: null } });
    expect(fromContainerDraft({ memory: "", cpus: "0", restart: "no", retries: "" })).toHaveProperty("error");
    expect(toContainerDraft({ memoryMb: 2048, cpus: 0.5, restart: "unless-stopped", maxRetries: null })).toEqual({ memory: "2G", cpus: "0.5", restart: "unless-stopped", retries: "" });
    expect(toContainerDraft({ memoryMb: 300 })).toMatchObject({ memory: "300M", restart: "no" });
  });
});

describe("limits Docker can't take away", () => {
  it("says so before anything is sent", () => {
    expect(removalProblem({ memoryMb: 512, cpus: null }, { memoryMb: null, cpus: null })).toContain("the memory limit");
    expect(removalProblem({ memoryMb: 512, cpus: 1 }, { memoryMb: null, cpus: null })).toContain("memory and CPU limits");
    expect(removalProblem({ memoryMb: 512 }, { memoryMb: 1024 })).toBeNull();
    expect(removalProblem({}, { memoryMb: 1024 })).toBeNull();
  });
});
