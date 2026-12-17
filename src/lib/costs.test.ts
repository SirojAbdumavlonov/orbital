import { describe, expect, it } from "vitest";
import { money, summarize, totals, verdict } from "./costs";

const days = (n: number, cpu: number, mem: number) =>
  Array.from({ length: n }, (_, i) => ({ t: i * 86400, cpu, mem }));

describe("costs", () => {
  it("says nothing before a few days of measurements", () => {
    expect(verdict(summarize([]))).toBe("unknown");
    expect(verdict(summarize(days(2, 1, 10)))).toBe("unknown");
  });
  it("tells idle, roomy, fine and busy apart", () => {
    expect(verdict(summarize(days(5, 3, 20)))).toBe("idle");
    expect(verdict(summarize(days(5, 15, 40)))).toBe("roomy");
    expect(verdict(summarize(days(5, 45, 60)))).toBe("fine");
    expect(verdict(summarize(days(5, 10, 95)))).toBe("busy");
  });
  it("doesn't call a server idle when it has real peaks", () => {
    expect(verdict(summarize([...days(20, 1, 20), { t: 0, cpu: 60, mem: 20 }]))).not.toBe("idle");
  });
  it("adds up per currency", () => {
    expect(totals([{ amount: 5, currency: "$" }, { amount: 7, currency: "$" }, { amount: 4, currency: "EUR" }]))
      .toEqual([{ amount: 12, currency: "$" }, { amount: 4, currency: "EUR" }]);
    expect(money({ amount: 12, currency: "$" })).toBe("$12");
    expect(money({ amount: 4, currency: "EUR" })).toBe("4 EUR");
  });
});
