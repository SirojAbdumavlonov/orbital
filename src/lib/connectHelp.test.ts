import { describe, expect, it } from "vitest";
import { AuthDetail, canRetryPassword, ConnectCause, ConnectTarget, explainConnect, isPrivateAddress, parseAddress } from "./connectHelp";

const server: ConnectTarget = { host: "web.example.com", port: 22, username: "deploy", authMethod: "key", protocol: "sftp", keyPath: "~/.ssh/id_ed25519", os: "mac" };
const refused = (d: Partial<AuthDetail>) => ({ kind: "AuthFailed" as const, message: "Authentication failed", data: { detail: { accepts: [], partial: false, keysTried: 0, cutOff: false, ...d } } });
const failed = (cause: ConnectCause) => ({ kind: "ConnectFailed" as const, message: "Couldn't connect", data: { cause, detail: "os error 61" } });
const all = (h: { title: string; what: string; tries: string[] }) => [h.title, h.what, ...h.tries].join("\n");

describe("a refused sign-in", () => {
  it("says when the server only takes keys, and doesn't ask for the password again", () => {
    const e = refused({ accepts: ["publickey"] });
    const h = explainConnect(e, { ...server, authMethod: "password" });
    expect(h.title).toBe("This server doesn't accept passwords");
    expect(h.tries[0]).toContain("Private key");
    expect(canRetryPassword("password", "sftp", e.data.detail)).toBe(false);
  });
  it("asks for the password again only when another one could work", () => {
    const d = (x: Partial<AuthDetail>) => refused(x).data.detail;
    expect(canRetryPassword("password", "sftp", d({ accepts: ["publickey", "password"] }))).toBe(true);
    expect(canRetryPassword("password", "sftp", d({ accepts: ["keyboard-interactive"] }))).toBe(true);
    expect(canRetryPassword("password", "sftp", d({}))).toBe(true);
    expect(canRetryPassword("password", "sftp", d({ accepts: ["keyboard-interactive"], partial: true }))).toBe(false);
    expect(canRetryPassword("key", "sftp", d({ accepts: ["password"] }))).toBe(false);
    expect(canRetryPassword("password", "ftp")).toBe(true);
  });
  it("never blames the passphrase for a key the server doesn't know", () => {
    const h = explainConnect(refused({ accepts: ["publickey", "password"], keysTried: 1 }), server);
    expect(all(h)).not.toMatch(/passphrase/i);
    expect(all(h)).toContain("authorized_keys");
    expect(all(h)).toContain("“deploy”");
    expect(h.tries[h.tries.length - 1]).toContain("also accepts passwords");
    expect(all(explainConnect(refused({ accepts: ["publickey"] }), server))).not.toContain("also accepts passwords");
  });
  it("explains an agent with too many keys, and a second step", () => {
    expect(explainConnect(refused({ keysTried: 5, cutOff: true }), { ...server, authMethod: "agent" }).what).toContain("after 5 keys");
    expect(explainConnect(refused({ keysTried: 1, cutOff: true }), { ...server, authMethod: "agent" }).what).toContain("after 1 key ");
    expect(explainConnect(refused({ partial: true }), server).title).toContain("second step");
  });
});

describe("a server that can't be reached", () => {
  it("has a title, an explanation and something to try for every cause", () => {
    const causes: ConnectCause[] = ["nameNotFound", "refused", "timedOut", "unreachable", "dropped", "silent", "notSsh", "noCommonAlgorithm", "jumpForbidden", "jumpCantReach", "keyMissing", "keyUnreadable", "keyIsPublic", "keyInvalid", "agentMissing", "agentEmpty", "securityKeyMissing", "securityKeyOther", "securityKeyNotTouched", "securityKeyPinBlocked", "securityKeyUnsupported", "securityKeyFailed"];
    const titles = causes.map((c) => {
      const h = explainConnect(failed(c), server);
      expect(h.what.length, c).toBeGreaterThan(20);
      expect(h.tries.length, c).toBeGreaterThan(0);
      expect(all(h), c).not.toMatch(/undefined|null|\[object/);
      return h.title;
    });
    expect(new Set(titles).size).toBe(causes.length);
  });
  it("mentions the port only when it's unusual, VPNs only for private addresses", () => {
    expect(all(explainConnect(failed("refused"), server))).not.toContain("not 22");
    expect(all(explainConnect(failed("refused"), { ...server, port: 2022 }))).toContain("not 2022");
    expect(all(explainConnect(failed("timedOut"), server))).not.toContain("VPN");
    expect(all(explainConnect(failed("timedOut"), { ...server, host: "10.0.0.5" }))).toContain("VPN");
  });
  it("points to macOS's Local Network switch only on a Mac and a private address", () => {
    const lan = { ...server, host: "192.168.1.20" };
    expect(all(explainConnect(failed("unreachable"), lan))).toContain("Local Network");
    expect(all(explainConnect(failed("unreachable"), { ...lan, os: "windows" }))).not.toContain("Local Network");
    expect(all(explainConnect(failed("unreachable"), server))).not.toContain("Local Network");
  });
  it("names the jump host that's in the way", () => {
    expect(explainConnect(failed("jumpForbidden"), { ...server, jump: "bastion" }).what).toContain("bastion");
  });
  it("falls back to the error's own words", () => {
    expect(explainConnect({ kind: "Other", message: "the bucket is gone", data: null }, { ...server, protocol: "s3" }).what).toBe("the bucket is gone");
  });
  it("knows private addresses", () => {
    for (const h of ["10.1.2.3", "192.168.0.4", "172.16.0.1", "172.31.9.9", "100.64.0.1", "169.254.1.1", "nas.local", "fd00::1", "[fe80::1]"]) expect(isPrivateAddress(h), h).toBe(true);
    for (const h of ["203.0.113.7", "172.32.0.1", "100.128.0.1", "example.com", "fdic.example.com", "2001:db8::1"]) expect(isPrivateAddress(h), h).toBe(false);
  });
});

describe("pasted addresses", () => {
  it("take apart user, host and port", () => {
    expect(parseAddress("deploy@web.example.com:2222")).toMatchObject({ username: "deploy", host: "web.example.com", port: 2222 });
    expect(parseAddress("ssh://deploy@203.0.113.7:2222/")).toMatchObject({ username: "deploy", host: "203.0.113.7", port: 2222 });
    expect(parseAddress("root@203.0.113.7")).toEqual({ username: "root", host: "203.0.113.7", port: undefined, ignored: [] });
    expect(parseAddress("[2001:db8::1]:2222")).toMatchObject({ host: "2001:db8::1", port: 2222 });
  });
  it("drop a password in the address", () => {
    expect(JSON.stringify(parseAddress("ssh://deploy:hunter2@web.example.com"))).not.toContain("hunter2");
  });
  it("read a whole ssh command, and name what they leave out", () => {
    expect(parseAddress("ssh -p 2222 -i ~/.ssh/work deploy@203.0.113.7")).toEqual({ host: "203.0.113.7", username: "deploy", port: 2222, keyPath: "~/.ssh/work", ignored: [] });
    expect(parseAddress("ssh deploy@203.0.113.7 -p2222 -v")).toMatchObject({ port: 2222, ignored: [] });
    expect(parseAddress('ssh -i "/Users/me/My Keys/k.pem" -l ubuntu host.example.com uptime')).toMatchObject({ username: "ubuntu", keyPath: "/Users/me/My Keys/k.pem", host: "host.example.com" });
    expect(parseAddress("ssh -J bastion -o StrictHostKeyChecking=no a@b.example.com")).toMatchObject({ host: "b.example.com", ignored: ["-J", "-o"] });
  });
  it("leave plain names, IPv6 addresses and anything odd as typed", () => {
    for (const t of ["web.example.com", "203.0.113.7", "2001:db8::1", "", "my server", "host:99999", "ssh", "ssh -p abc host", "a;b@host:22", "$(id)@host"]) expect(parseAddress(t), t).toBeNull();
  });
});
