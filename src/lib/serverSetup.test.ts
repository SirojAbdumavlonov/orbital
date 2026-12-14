import { describe, expect, it } from "vitest";
import { portsToAllow, SetupFacts, setupSteps } from "./serverSetup";

const base: SetupFacts = {
  username: "root", authMethod: "password", updates: undefined, users: undefined, keys: undefined,
  ufwInstalled: false, ufw: undefined, fail2banInstalled: false, protection: undefined, sshd: undefined, auto: undefined, watch: null,
};
const state = (f: Partial<SetupFacts>) => Object.fromEntries(setupSteps({ ...base, ...f }).map((s) => [s.id, s.state]));

describe("new server checklist", () => {
  it("shows what isn't read yet as unknown and what's missing as to do", () => {
    const s = state({});
    expect(s.updates).toBe("unknown");
    expect(s.alerts).toBe("unknown");
    expect(s.firewall).toBe("todo");
    expect(s.fail2ban).toBe("todo");
  });
  it("holds SSH hardening back until Orbital signs in with a key", () => {
    const sshd = { checks: [{ id: "password-login", level: "bad" }] } as never;
    expect(state({ sshd }).harden).toBe("waiting");
    expect(state({ sshd, authMethod: "key" }).harden).toBe("todo");
  });
  it("counts root alone as missing an account", () => {
    const users = { users: [{ name: "root", system: false, admin: true }] } as never;
    expect(state({ users }).user).toBe("todo");
    expect(state({ users, username: "anna" }).user).toBe("done");
  });
  it("opens the web ports only when there is a web server", () => {
    expect(portsToAllow(2222, ["docker"]).map((p) => p.port)).toEqual(["2222"]);
    expect(portsToAllow(22, ["nginx"]).map((p) => p.port)).toEqual(["22", "80", "443"]);
  });
});
