import { describe, expect, it } from "vitest";
import type { TrafficConnection, TrafficRequest } from "./api";
import { asCurl, filterConnections, filterRequests, NO_FILTER, tally, UNKNOWN_HOST } from "./requestFilter";

const r = (o: Partial<TrafficRequest>): TrafficRequest => ({ time: "", ts: 1000, ip: "203.0.113.9", user: "", host: "a.example.com", method: "GET", path: "/", protocol: "HTTP/1.1", status: 200, bytes: 1, referer: "", agent: "", durationMs: null, upstream: "", upstreamStatus: "", source: "f", raw: "", ...o });
const list = [r({}), r({ ip: "198.51.100.2", host: "", status: 502, path: "/boaform/x" }), r({ host: "b.example.com", method: "POST", status: 404, ts: 10 })];

describe("request filters", () => {
  it("filters by site, address prefix, status class, method and text", () => {
    expect(filterRequests(list, { ...NO_FILTER, host: "a.example.com" })).toHaveLength(1);
    expect(filterRequests(list, { ...NO_FILTER, host: UNKNOWN_HOST })).toHaveLength(1);
    expect(filterRequests(list, { ...NO_FILTER, ip: "203.0.113." })).toHaveLength(2);
    expect(filterRequests(list, { ...NO_FILTER, classes: ["4xx", "5xx"] })).toHaveLength(2);
    expect(filterRequests(list, { ...NO_FILTER, method: "POST" })).toHaveLength(1);
    expect(filterRequests(list, { ...NO_FILTER, text: "BOAFORM" })).toHaveLength(1);
  });
  it("keeps only recent requests when asked", () => {
    expect(filterRequests(list, { ...NO_FILTER, withinSecs: 100 }, 1050)).toHaveLength(2);
  });
  it("counts values most first", () => {
    expect(tally(list, (x) => x.ip)[0]).toEqual({ key: "203.0.113.9", count: 2 });
  });
  it("filters connections and writes a curl line", () => {
    const c: TrafficConnection = { local: "a", localPort: 443, remote: "198.51.100.4", remotePort: 5, direction: "in", process: "nginx", name: "x.example.org", loopback: false };
    expect(filterConnections([c, { ...c, loopback: true, direction: "out" }], { direction: "in", text: "", hideLocal: true })).toHaveLength(1);
    expect(filterConnections([c], { direction: "", text: "X.EXAMPLE", hideLocal: false })).toHaveLength(1);
    expect(asCurl(r({ method: "POST", path: "/a'b" }))).toBe("curl -i -X POST 'https://a.example.com/a'\\''b'");
  });
});
