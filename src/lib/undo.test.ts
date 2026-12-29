import { describe, expect, it } from "vitest";
import { undoFor } from "./undo";

const now = Date.parse("2026-12-13T12:00:00Z");
const ev = (action: string, target: string, over: Record<string, unknown> = {}) =>
  ({ action, target, outcome: "success" as const, ts: "2026-12-12T12:00:00Z", ...over });

describe("undo", () => {
  it("offers the opposite of a service, container or firewall change", () => {
    expect(undoFor(ev("service.stop", "nginx.service"), now)?.label).toBe("Start it again");
    expect(undoFor(ev("service.start", "nginx.service"), now)?.label).toBe("Stop it again");
    expect(undoFor(ev("service.enable", "nginx"), now)?.label).toBe("Turn off start at boot");
    expect(undoFor(ev("service.disable", "nginx"), now)?.label).toBe("Turn start at boot back on");
    expect(undoFor(ev("docker.stop", "web-1"), now)?.label).toBe("Start it again");
    expect(undoFor(ev("docker.pause", "web-1"), now)?.label).toBe("Resume it");
    expect(undoFor(ev("firewall.disable", "ufw"), now)?.label).toBe("Turn the firewall back on");
    expect(undoFor(ev("firewall.enable", "ufw"), now)?.label).toBe("Turn the firewall off");
  });

  it("has no opposite for a restart, a delete or a failure", () => {
    expect(undoFor(ev("service.restart", "nginx"), now)).toBeNull();
    expect(undoFor(ev("docker.remove", "web-1"), now)).toBeNull();
    expect(undoFor(ev("firewall.rule_delete", "x"), now)).toBeNull();
    expect(undoFor(ev("service.stop", "nginx", { outcome: "failure" }), now)).toBeNull();
    expect(undoFor(ev("service.stop", "nginx", { outcome: "denied" }), now)).toBeNull();
  });

  it("never touches what keeps the connection alive, or odd names", () => {
    expect(undoFor(ev("service.start", "sshd.service"), now)).toBeNull();
    expect(undoFor(ev("service.start", "ssh"), now)).toBeNull();
    expect(undoFor(ev("service.stop", "a; rm -rf /"), now)).toBeNull();
    expect(undoFor(ev("service.stop", ""), now)).toBeNull();
  });

  it("puts a saved config back from its backup, and only from one", () => {
    const e = (details: object | null) => undoFor({ action: "config.write", target: "/etc/nginx/a.conf", outcome: "success", ts: new Date().toISOString(), details } as never);
    expect(e({ backup: "/etc/nginx/a.conf.orbital-bak-1", sha256: "x" })?.label).toBe("Put the earlier version back");
    expect(e({ backup: null })).toBeNull();
    expect(e(null)).toBeNull();
  });
  it("moves a renamed file back", () => {
    const e = (target: string) => undoFor({ action: "file.rename", target, outcome: "success", ts: new Date().toISOString() });
    expect(e("/srv/a → /srv/b")?.body).toBe("/srv/b becomes /srv/a again.");
    expect(e("/srv/a → b → /srv/c")).toBeNull();
  });
  it("puts back what went to the trash", () => {
    const e = (details: unknown) => undoFor(ev("file.trash", "/srv/a", { details }), now);
    expect(e({ trash: "1700000000-5", root: true })?.label).toBe("Put it back");
    expect(e({})).toBeNull();
  });
  it("only offers recent changes", () => {
    expect(undoFor(ev("service.stop", "nginx", { ts: "2026-12-01T12:00:00Z" }), now)).toBeNull();
    expect(undoFor(ev("service.stop", "nginx", { ts: "2026-12-20T12:00:00Z" }), now)).toBeNull();
  });
});
