import { jobsToSave, restoreJobs } from "./jobs";
import { describe, expect, it, vi } from "vitest";
vi.mock("./api", () => ({ api: {} }));
vi.mock("../store", () => ({ useStore: { getState: () => ({}) }, goTo: () => {} }));
const { reportsElsewhere } = await import("./jobs");

it("only long jobs that finished or failed go to the alert channels", () => {
  expect(reportsElsewhere({ status: "done", started: 0, ended: 180_000 })).toBe(true);
  expect(reportsElsewhere({ status: "failed", started: 0, ended: 120_000 })).toBe(true);
  expect(reportsElsewhere({ status: "done", started: 0, ended: 60_000 })).toBe(false);
  expect(reportsElsewhere({ status: "stopped", started: 0, ended: 600_000 })).toBe(false);
  expect(reportsElsewhere({ status: "running", started: 0 })).toBe(false);
});

describe("saved jobs", () => {
  const day = 86_400_000;
  const job = (id: string, started: number, status = "done") => ({ id, key: "k", title: "Renewing", loc: null, status, started, lines: ["secret output"] });
  it("keeps recent ones, drops old ones and marks interrupted ones", () => {
    const now = 10 * day;
    const raw = JSON.stringify([job("a", now - day), job("b", now - 8 * day), job("c", now - 1000, "running")]);
    const back = restoreJobs(raw, now, 7);
    expect(back.map((j) => [j.id, j.status])).toEqual([["a", "done"], ["c", "stopped"]]);
    expect(restoreJobs("{", now, 7)).toEqual([]);
  });
  it("never writes command output", () => {
    expect(JSON.stringify(jobsToSave([job("a", 1) as never]))).not.toContain("secret output");
  });
});
