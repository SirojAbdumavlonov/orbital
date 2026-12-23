import { api, type AuditEvent } from "./api";

// "Put it back": the opposite of a service, container or firewall change in
// the Activity log. Only changes with a clean opposite are offered (a restart
// or a deleted rule has none), and only recent ones: what the server looked
// like a week ago is no longer a safe guide to what it needs now.

export interface Undo {
  /** Button text. */
  label: string;
  /** The dialog's title. */
  title: string;
  /** What will happen, in plain words, before anything is run. */
  body: string;
  run: (sessionId: string) => Promise<unknown>;
}

export const UNDO_DAYS = 7;

/** Units that keep the connection or the server itself alive: never offered. */
const PROTECTED = /^(ssh|sshd|dbus|systemd-logind|systemd-networkd|networking|NetworkManager)(\.service)?$/;

const UNIT = /^[A-Za-z0-9:_.@\\-]{1,200}$/;

/** The opposite of this logged action, or null. Pure; tested. */
export function undoFor(e: Pick<AuditEvent, "action" | "target" | "outcome" | "ts">, now = Date.now()): Undo | null {
  if (e.outcome !== "success" || !e.target) return null;
  const age = now - new Date(e.ts).getTime();
  if (!(age >= 0) || age > UNDO_DAYS * 86_400_000) return null;
  const t = e.target;
  const service = (action: "start" | "stop" | "enable" | "disable", label: string, body: string): Undo | null =>
    UNIT.test(t) && !PROTECTED.test(t) ? { label, title: `${label} ${t}?`, body, run: (sid) => api.serviceAction(sid, t, action) } : null;
  const container = (action: "start" | "stop" | "pause" | "unpause", label: string, body: string): Undo | null =>
    UNIT.test(t) ? { label, title: `${label} ${t}?`, body, run: (sid) => api.containerAction(sid, t, action) } : null;
  switch (e.action) {
    case "service.start": return service("stop", "Stop it again", `Stops ${t}. Whatever depends on it stops working until it is started.`);
    case "service.stop": return service("start", "Start it again", `Starts ${t}, as it was before it was stopped.`);
    case "service.enable": return service("disable", "Turn off start at boot", `${t} stays as it is now, but won't start by itself after a reboot.`);
    case "service.disable": return service("enable", "Turn start at boot back on", `${t} will start by itself after a reboot again.`);
    case "docker.start": return container("stop", "Stop it again", `Stops container ${t}. What it serves goes offline until it is started.`);
    case "docker.stop": return container("start", "Start it again", `Starts container ${t} with the settings it had.`);
    case "docker.pause": return container("unpause", "Resume it", `Resumes container ${t}.`);
    case "docker.unpause": return container("pause", "Pause it again", `Freezes container ${t} until it is resumed.`);
    case "firewall.enable":
      return { label: "Turn the firewall off", title: "Turn the firewall off?", body: "The firewall stops filtering: every port the server listens on becomes reachable from outside.", run: (sid) => t === "firewalld" ? api.firewalldSetEnabled(sid, false) : api.ufwSetEnabled(sid, false) };
    case "firewall.disable":
      return { label: "Turn the firewall back on", title: "Turn the firewall back on?", body: "Its rules apply again. Orbital first checks they leave your SSH connection open, and refuses if they don't.", run: (sid) => t === "firewalld" ? api.firewalldSetEnabled(sid, true) : api.ufwSetEnabled(sid, true) };
    default: return null;
  }
}
