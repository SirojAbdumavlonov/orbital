import { api, type AuditEvent } from "./api";
import { baseName } from "./format";

// "Put it back": the opposite of a service, container, firewall or file change in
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
  /** Looked at just before asking: what undoing would also lose, or null. */
  warn?: (sessionId: string) => Promise<string | null>;
}

const sha256 = async (t: string) => [...new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(t)))].map((b) => b.toString(16).padStart(2, "0")).join("");

/** A saved config back to the copy safe save made; what's there now becomes a backup itself. */
function savedFile(path: string, d: Record<string, unknown> | null | undefined): Undo | null {
  const backup = d?.backup;
  if (typeof backup !== "string" || !backup.startsWith("/") || !path.startsWith("/")) return null;
  return {
    label: "Put the earlier version back",
    title: `Undo the change to ${baseName(path)}?`,
    body: "The version from before this save goes back, after the same check as any save. What is there now is kept as a backup. A service using the file needs a reload.",
    run: (sid) => api.restoreBackup(sid, path, backup, d?.privileged === true),
    warn: async (sid) => {
      const now = await api.readFile(sid, path).then((f) => sha256(f.content), () => null);
      return now !== null && now !== d?.sha256 ? "The file was changed again after this save. Those later changes go away too." : null;
    },
  };
}

/** A rename or move, the other way. Nothing is replaced if something new has the old name. */
function movedBack(target: string): Undo | null {
  const ends = target.split(" → ");
  if (ends.length !== 2 || !ends.every((p) => p.startsWith("/"))) return null;
  const [from, to] = ends;
  return { label: "Move it back", title: `Move ${baseName(to)} back?`, body: `${to} becomes ${from} again.`, run: (sid) => api.moveWithin(sid, to, from) };
}

/** Something deleted to the trash, back to where it was. */
function untrash(path: string, d: Record<string, unknown> | null | undefined): Undo | null {
  const id = d?.trash;
  if (typeof id !== "string" || !path.startsWith("/")) return null;
  return { label: "Put it back", title: `Put ${baseName(path)} back?`, body: `${path} comes back from the trash. Nothing is replaced if something new has its name.`, run: (sid) => api.trashRestore(sid, { id, root: d?.root === true }, path) };
}

export const UNDO_DAYS = 7;

/** Units that keep the connection or the server itself alive: never offered. */
const PROTECTED = /^(ssh|sshd|dbus|systemd-logind|systemd-networkd|networking|NetworkManager)(\.service)?$/;

const UNIT = /^[A-Za-z0-9:_.@\\-]{1,200}$/;

/** The opposite of this logged action, or null. Pure; tested. */
export function undoFor(e: Pick<AuditEvent, "action" | "target" | "outcome" | "ts"> & Partial<Pick<AuditEvent, "details">>, now = Date.now()): Undo | null {
  if (e.outcome !== "success" || !e.target) return null;
  const age = now - new Date(e.ts).getTime();
  if (!(age >= 0) || age > UNDO_DAYS * 86_400_000) return null;
  const t = e.target;
  const service = (action: "start" | "stop" | "enable" | "disable", label: string, body: string): Undo | null =>
    UNIT.test(t) && !PROTECTED.test(t) ? { label, title: `${label} ${t}?`, body, run: (sid) => api.serviceAction(sid, t, action) } : null;
  const container = (action: "start" | "stop" | "pause" | "unpause", label: string, body: string): Undo | null =>
    UNIT.test(t) ? { label, title: `${label} ${t}?`, body, run: (sid) => api.containerAction(sid, t, action) } : null;
  switch (e.action) {
    case "config.write": return savedFile(t, e.details as Record<string, unknown> | null);
    case "file.trash": return untrash(t, e.details as Record<string, unknown> | null);
    case "file.rename": case "file.move": return movedBack(t);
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
