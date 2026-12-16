import { markPending } from "./watchSync";
import { describe, expect, it } from "vitest";
import type { WatchStatus } from "./api";
import { channelsToSkip, deliveryView, keyLabel, watchActivity, watchedChannel } from "./serverWatch";
import type { NotifyChannel } from "./api";

describe("channelsToSkip", () => {
  const tg = (id: string, chatId: string) => ({ id, config: { kind: "telegram", chatId, chatName: "" } }) as unknown as NotifyChannel;
  it("leaves out this computer's channels for the chat the watcher messages", () => {
    expect(channelsToSkip("from-laptop", "42", [tg("here", "42"), tg("other", "7")])).toEqual(["from-laptop", "here"]);
    expect(channelsToSkip("here", "42", [tg("here", "42")])).toEqual(["here"]);
    expect(channelsToSkip("old", undefined, [tg("here", "42")])).toEqual(["old"]);
  });
});

const NOW = 1_800_000_000;
const base: WatchStatus = {
  installed: true, scheduler: "systemd", active: true, lastResult: null, version: "1.0.0", latestVersion: "1.0.0", interval: 1, updateAvailable: false,
  server: "web-1", channel: "Phone", channelId: "c1", checks: null, thresholds: null, ignore: [], daily: null, configError: null,
  delivery: { state: "ok", reason: null, words: null, since: null, nextTry: null },
  outbox: 0, held: 0, dropped: 0, lastRun: NOW - 30, lastSent: null, now: NOW, checkErrors: [], problems: [], recent: [], broken: null,
};

describe("server alerts in words", () => {
  it("says it's watching", () => {
    expect(deliveryView(base)).toMatchObject({ tone: "ok", title: "Watching" });
  });
  it("explains a blocked bot and how to start again", () => {
    const v = deliveryView({ ...base, delivery: { state: "stopped", reason: "blocked", words: "the bot was blocked in Telegram", since: NOW - 60, nextTry: null } });
    expect(v.tone).toBe("bad");
    expect(v.title).toContain("blocked");
    expect(v.fix).toContain("Unblock");
    expect(v.testResumes).toBe(true);
  });
  it("sends a revoked token to Settings", () => {
    const v = deliveryView({ ...base, delivery: { state: "stopped", reason: "token", words: "", since: NOW, nextTry: null } });
    expect(v.fix).toContain("Settings → Notifications");
  });
  it("tells when it retries and what waits", () => {
    const v = deliveryView({ ...base, outbox: 2, delivery: { state: "retrying", reason: "network", words: "this server couldn't reach Telegram", since: NOW - 600, nextTry: NOW + 240 } });
    expect(v.tone).toBe("warn");
    expect(v.title).toContain("for 10 min");
    expect(v.body).toContain("Next try in 4 min");
    expect(v.body).toContain("2 messages waiting");
    expect(v.fix).toContain("port 443");
  });
  it("notices checks that stopped running", () => {
    const v = deliveryView({ ...base, lastRun: NOW - 3600, lastResult: "timeout" });
    expect(v.tone).toBe("bad");
    expect(v.title).toBe("No check for 1 h");
    expect(v.body).toContain("timeout");
  });
  it("paused, broken and unreadable settings", () => {
    expect(deliveryView({ ...base, active: false }).title).toBe("Paused");
    expect(deliveryView({ ...base, broken: "python3 is missing" }).tone).toBe("bad");
    expect(deliveryView({ ...base, configError: "x" }).fix).toContain("Save settings");
  });
  it("turns log lines into words and skips the rest", () => {
    expect(watchActivity('{"time":"2026-12-02T10:01:00","event":"stopped","reason":"blocked","words":"the bot was blocked in Telegram"}')).toEqual({ time: "12-02 10:01", text: "Stopped sending: the bot was blocked in Telegram", tone: "bad" });
    expect(watchActivity('{"time":"2026-12-02T10:01:00","event":"alert","lines":1}')?.text).toBe("Found 1 problem to report");
    expect(watchActivity('{"event":"unknown"}')).toBeNull();
    expect(watchActivity("not json")).toBeNull();
  });
  it("names problems by their keys", () => {
    expect(keyLabel("cert:old.example.com")).toBe("Certificate old.example.com");
    expect(keyLabel("service:nginx.service")).toBe("Service nginx");
    expect(keyLabel("memory")).toBe("Memory");
    expect(keyLabel("disk:/var/lib/docker")).toBe("Disk /var/lib/docker");
  });
  it("leaves a channel out only while the watcher is on", () => {
    expect(watchedChannel(base)).toBe("c1");
    expect(watchedChannel({ ...base, active: false })).toBeNull();
    expect(watchedChannel({ ...base, installed: false })).toBeNull();
    expect(watchedChannel({ ...base, broken: "x" })).toBeNull();
  });
});

describe("sending new limits to watchers", () => {
  it("marks every watched server until it has them", () => {
    expect(markPending({ a: true }, ["b", "a"])).toEqual({ a: true, b: true });
    expect(markPending({}, [])).toEqual({});
  });
});
