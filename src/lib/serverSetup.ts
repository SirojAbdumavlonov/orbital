import type { AuthorizedKeys, AutoUpdates, SshdReport, SshProtection, UpdatesReport, UsersReport, WatchStatus } from "./api";
import type { FirewallState } from "./firewall";

// The "Set up server" checklist: what a new server still needs, worked out from
// what the other tabs already read. Pure; tested.

export type StepId = "updates" | "user" | "key" | "firewall" | "fail2ban" | "harden" | "auto" | "alerts";
export type StepState = "done" | "todo" | "waiting" | "unknown";
export interface Step { id: StepId; title: string; why: string; state: StepState; detail: string }

/** `undefined` = still being read, `null` = couldn't be read. */
export interface SetupFacts {
  username: string;
  authMethod: string;
  updates: UpdatesReport | null | undefined;
  users: UsersReport | null | undefined;
  keys: AuthorizedKeys | null | undefined;
  firewall: FirewallState | "absent" | null | undefined;
  fail2banInstalled: boolean;
  protection: SshProtection | null | undefined;
  sshd: SshdReport | null | undefined;
  auto: AutoUpdates | null | undefined;
  watch: WatchStatus | null | undefined;
}

/** A person's account that can use sudo (root itself doesn't count). */
export const adminUsers = (r: UsersReport) => r.users.filter((u) => !u.system && u.admin && u.name !== "root");

const plural = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;

export function setupSteps(f: SetupFacts): Step[] {
  const step = (id: StepId, title: string, why: string, read: unknown, result: () => [StepState, string]): Step => {
    const [state, detail] = read === undefined ? ["unknown" as const, "Looking…"] : read === null ? ["unknown" as const, "Couldn't check this"] : result();
    return { id, title, why, state, detail };
  };
  const keySignIn = f.authMethod !== "password";
  return [
    step("updates", "Install updates", "A new server is often weeks behind on security fixes.", f.updates, () => {
      const n = f.updates!.packages.length;
      if (n > 0) return ["todo", `${plural(n, "update")} waiting`];
      return ["done", f.updates!.rebootRequired ? "Installed; a restart is waiting" : "Everything is up to date"];
    }),
    step("user", "Use an account other than root", "Attackers try root first, and a mistake as root has no safety net.", f.users, () => {
      if (f.username !== "root") return ["done", `You sign in as ${f.username}`];
      const admins = adminUsers(f.users!).map((u) => u.name);
      return admins.length ? ["done", `${admins.join(", ")} can administer this server`] : ["todo", "You sign in as root and there's no other administrator"];
    }),
    step("key", "Sign in with an SSH key", "A key can't be guessed the way a password can.", f.keys, () => {
      if (keySignIn) return ["done", "Orbital signs in with a key"];
      return ["todo", f.keys!.keys.some((k) => k.onThisComputer) ? "A key from this computer is allowed; use it to sign in" : "Orbital signs in with a password"];
    }),
    step("firewall", "Turn on the firewall", "Only the ports you open can be reached from outside.", f.firewall, () => {
      const fw = f.firewall!;
      if (fw === "absent") return ["todo", "No firewall is installed"];
      return fw.active ? ["done", `On, ${plural(fw.rules, "rule")}`] : ["todo", "Installed but off"];
    }),
    step("fail2ban", "Ban password guessing", "Addresses that keep failing to sign in get blocked.", f.fail2banInstalled ? f.protection === null ? 0 : f.protection : 0, () => {
      if (!f.fail2banInstalled) return ["todo", "Fail2ban isn't installed"];
      return f.protection ? ["done", `Bans after ${f.protection.maxRetry} failed sign-ins`] : ["todo", "Installed, SSH protection not set up"];
    }),
    step("harden", "Harden the SSH server", "Turns off sign-in options that attackers use.", f.sshd, () => {
      const weak = f.sshd!.checks.filter((c) => c.level === "bad" || c.level === "warn").length;
      if (!weak) return ["done", "No weak settings found"];
      return keySignIn ? ["todo", `${plural(weak, "setting")} to tighten`] : ["waiting", "Sign in with a key first, or turning passwords off would lock you out"];
    }),
    step("auto", "Install security updates automatically", "Fixes arrive without you having to remember.", f.auto, () =>
      f.auto!.enabled ? ["done", "On"] : ["todo", "Off"]),
    step("alerts", "Get Telegram alerts", "The server tells you when it needs attention, even while Orbital is closed.", f.watch, () =>
      f.watch!.installed ? ["done", "Alerts are set up"] : ["todo", "Not set up"]),
  ];
}

/** Ports to open before the firewall goes on: SSH, and the web's when a web server is there. */
export function portsToAllow(sshPort: number, toolIds: string[]): { port: string; comment: string }[] {
  const web = toolIds.some((t) => ["nginx", "apache", "caddy", "haproxy", "traefik"].includes(t));
  return [{ port: String(sshPort), comment: "SSH" }, ...(web ? [{ port: "80", comment: "Web" }, { port: "443", comment: "Web HTTPS" }] : [])];
}
