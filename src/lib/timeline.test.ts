import { describe, expect, it } from "vitest";
import type { MetricPoint } from "./api";
import { mergeTimeline, spikes } from "./timeline";

const p = (t: number, cpu: number): MetricPoint => ({ t, cpu, mem: 10, disk: 10, load: 0, rx: null, tx: null, uptime: null });

describe("incident timeline", () => {
  it("reports one spike per stretch, bridging a single dip", () => {
    const s = spikes([p(0, 10), p(60, 95), p(120, 50), p(180, 99), p(240, 20), p(300, 20), p(360, 92)], 60);
    expect(s.map((x) => [x.t, x.detail])).toEqual([[60, "for 2 min, peak 99%"], [360, "for 1 min, peak 92%"]]);
  });
  it("ends a stretch at a hole in the history", () => {
    expect(spikes([p(0, 95), p(6000, 95)], 60)).toHaveLength(2);
  });
  it("merges the sources newest first without telling a restart twice", () => {
    const items = mergeTimeline(
      [{ t: 100, kind: "boot", bad: true, title: "The server started (it was restarted)", detail: "" }],
      [{ t: 100, kind: "restart", action: "restart", target: null, ok: true }, { t: 200, kind: "service", action: "service.restart", target: "nginx", ok: false }],
      [], 60,
    );
    expect(items.map((x) => x.title)).toEqual(["Restart nginx (failed)", "The server started (it was restarted)"]);
  });
});
