import { Check, CircleDashed, Lock, RefreshCw } from "lucide-react";
import { useState } from "react";
import { LocalKeyPicker } from "../components/LocalKeyPicker";
import { confirm, Modal, Skeleton } from "../components/ui";
import { api, asApiError, LocalKey, SshProtection } from "../lib/api";
import { readFirewall } from "../lib/firewall";
import { runJob } from "../lib/jobs";
import { useRemote, withSafetyOverride } from "../lib/remote";
import { portsToAllow, SetupFacts, setupSteps, Step, StepId } from "../lib/serverSetup";
import { SessionState, useStore, useStoreKeys } from "../store";
import { offerKeyLogin } from "./SshKeysView";

const PROTECTION: SshProtection = {
  maxRetry: 5, findTimeMins: 10, banTimeMins: 60, increment: true, ignoreSelf: true, recidive: true, ignore: [],
  slow: true, slowMaxRetry: 40, slowFindTimeMins: 720, slowBanTimeMins: 1440,
};

/** A read that failed is `null` (shown as "couldn't check"), not a broken page. */
const or = <T,>(p: Promise<T>): Promise<T | null> => p.catch(() => null);

export function SetupView({ s }: { s: SessionState }) {
  const sid = s.info.id;
  const { toast, openTool, detectTools } = useStoreKeys("toast", "openTool", "detectTools");
  const has = (id: string) => !!s.tools?.some((t) => t.id === id && t.onHost !== false);
  const firewallTools = has("ufw") || has("firewalld");
  const fail2banInstalled = has("fail2ban");
  const [busy, setBusy] = useState<StepId | null>(null);
  const [form, setForm] = useState<"user" | "key" | null>(null);
  const { data, loading, reload } = useRemote(async () => {
    const [updates, users, keys, firewall, protection, sshd, auto, watch] = await Promise.all([
      or(api.updates(sid)),
      or(api.listUsers(sid)),
      or(api.authorizedKeys(sid)),
      or(readFirewall(sid, has)),
      // No saved protection is an answer (null), a failed read is not.
      fail2banInstalled ? api.fail2banProtection(sid).catch(() => undefined) : Promise.resolve(null),
      or(api.sshdReport(sid)),
      or(api.autoUpdates(sid)),
      or(api.watchStatus(sid)),
    ]);
    return { updates, users, keys, firewall, protection, sshd, auto, watch };
  }, [sid, firewallTools, fail2banInstalled]);

  if (!data || !s.tools) return <Skeleton />;
  const facts: SetupFacts = { username: s.profile.username, authMethod: s.profile.authMethod, fail2banInstalled, ...data };
  const steps = setupSteps(facts);
  const done = steps.filter((x) => x.state === "done").length;
  const next = steps.find((x) => x.state === "todo")?.id;

  async function act(id: StepId, f: () => Promise<unknown>) {
    setBusy(id);
    try {
      await f();
    } catch (e) {
      toast({ kind: "error", title: "That didn't work", body: asApiError(e).message });
    } finally {
      setBusy(null);
      reload();
    }
  }

  const install = async (tool: "ufw" | "firewalld" | "fail2ban", name: string) => {
    await runJob((p) => api.installSoftware(sid, tool, false, p), { key: `install:${sid}:${tool}`, title: `Installing ${name}`, sid, done: () => `${name} is installed` });
    await detectTools(sid);
  };

  async function installUpdates() {
    const n = data!.updates!.packages.length;
    if (!(await confirm({ title: `Install ${n} update${n === 1 ? "" : "s"}?`, body: "Services being updated may restart for a moment. This can take several minutes.", confirmLabel: "Install" }))) return;
    await act("updates", () => runJob((p) => api.installUpdates(sid, null, p), { key: `updates:${sid}`, title: "Installing updates", sid, done: (x) => (x.exitCode === 0 ? "Updates installed" : { failed: "The package manager reported an error" }) }));
  }

  async function firewall() {
    const fw = data!.firewall;
    // Red Hat's family has firewalld in its own repositories, not ufw.
    const own = data!.updates?.manager === "dnf" || data!.updates?.manager === "yum" ? "firewalld" : "ufw";
    if (!fw || fw === "absent") return act("firewall", () => install(own, own));
    const ports = portsToAllow(s.profile.port, (s.tools ?? []).map((t) => t.id));
    const list = ports.map((p) => `${p.port} (${p.comment})`).join(", ");
    if (!(await confirm({ title: "Turn on the firewall?", body: `Allowed from outside: ${list}. Every other port will be closed to the outside; check Open ports if this server offers something else.`, confirmLabel: "Turn on" }))) return;
    await act("firewall", async () => {
      if (fw.tool === "firewalld") {
        const zone = (await api.firewalldStatus(sid)).outsideZone;
        for (const p of ports) await api.firewalldAdd(sid, { zone, action: "allow", service: null, port: p.port, protocol: "tcp", address: null });
        await withSafetyOverride((force) => api.firewalldSetEnabled(sid, true, force), "turning the firewall on");
        return;
      }
      for (const p of ports) await api.ufwAdd(sid, { action: "allow", direction: "in", port: p.port, protocol: "tcp", address: null, app: null, comment: p.comment });
      await withSafetyOverride((force) => api.ufwSetEnabled(sid, true, force), "turning the firewall on");
    });
  }

  const protect = () =>
    act("fail2ban", async () => {
      if (!fail2banInstalled) await install("fail2ban", "Fail2ban");
      await withSafetyOverride((force) => runJob((p) => api.fail2banProtect(sid, PROTECTION, force, p), { key: `f2b-protect:${sid}`, title: "Protecting SSH with Fail2ban", sid, done: () => "SSH protection is on" }), "this could lock you out");
    });

  const automatic = () => act("auto", () => api.setAutoUpdates(sid, { enabled: true, reboot: false, rebootTime: data.auto?.rebootTime || "03:00" }));

  const action = (step: Step): { label: string; run: () => void } | null => {
    if (step.state !== "todo") return null;
    switch (step.id) {
      case "updates": return { label: "Install", run: () => void installUpdates() };
      case "user": return { label: "Create a user", run: () => setForm("user") };
      case "key": return { label: "Set up a key", run: () => setForm("key") };
      case "firewall": return { label: data.firewall && data.firewall !== "absent" ? "Turn on" : "Install", run: () => void firewall() };
      case "fail2ban": return { label: fail2banInstalled ? "Protect SSH" : "Install and protect", run: () => void protect() };
      case "harden": return { label: "Review", run: () => openTool(sid, "sshd") };
      case "auto": return { label: "Turn on", run: () => void automatic() };
      case "alerts": return { label: "Set up", run: () => openTool(sid, "alerts") };
    }
  };

  return (
    <div className="setup">
      <div className="setup-head">
        <div>
          <b>{done === steps.length ? `${s.profile.name} is set up` : `${done} of ${steps.length} done`}</b>
          <p className="faint">Go from top to bottom: the order keeps you from locking yourself out.</p>
        </div>
        <button className="icon-btn" aria-label="Check again" title="Check again" onClick={() => reload()}><RefreshCw size={14} className={loading ? "spin" : ""} /></button>
      </div>
      <progress className="setup-bar" value={done} max={steps.length} />
      <ol className="setup-steps">
        {steps.map((step) => {
          const a = action(step);
          return (
            <li key={step.id} className={`setup-step ${step.state}`}>
              <span className="setup-mark">{step.state === "done" ? <Check size={14} /> : step.state === "waiting" ? <Lock size={13} /> : <CircleDashed size={14} />}</span>
              <div className="setup-text">
                <b>{step.title}</b>
                <span className="faint">{step.why}</span>
                <span className="setup-detail">{step.detail}</span>
              </div>
              {a && <button className={`btn ${step.id === next ? "primary" : ""}`} disabled={!!busy} onClick={a.run}>{busy === step.id ? "Working…" : a.label}</button>}
            </li>
          );
        })}
      </ol>
      {form === "user" && <UserDialog s={s} group={data.users?.adminGroup ?? "sudo"} taken={data.users ? data.users.users.map((u) => u.name) : []} onClose={() => setForm(null)} onDone={() => { setForm(null); reload(); }} />}
      {form === "key" && <KeyDialog s={s} onClose={() => setForm(null)} onDone={() => { setForm(null); reload(); }} />}
    </div>
  );
}

function UserDialog({ s, group, taken, onClose, onDone }: { s: SessionState; group: string; taken: string[]; onClose: () => void; onDone: () => void }) {
  const toast = useStore((x) => x.toast);
  const [name, setName] = useState("");
  const [password, setPassword] = useState("");
  const [keys, setKeys] = useState("");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const clash = taken.includes(name.trim());
  async function create() {
    setBusy(true);
    setProblem(null);
    try {
      await api.createUser(s.info.id, {
        name: name.trim(), fullName: null, shell: "/bin/bash", createHome: true, home: null, primaryGroup: null, groups: [group], uid: null, expires: null,
        system: false, sshKeys: keys.split("\n").map((l) => l.trim()).filter(Boolean), mustChangePassword: false,
      }, password);
      toast({ kind: "success", title: `${name.trim()} can administer ${s.profile.name}`, body: "To sign in as this account, edit the server and change the username." });
      onDone();
    } catch (e) {
      setProblem(asApiError(e).message);
    } finally {
      setBusy(false);
    }
  }
  return (
    <Modal title="Create an administrator" subtitle="An account for you, with sudo, so root isn't needed day to day." keepOnOutsideClick onClose={onClose}
      footer={<><button className="btn" onClick={onClose}>Cancel</button><button className="btn primary" disabled={busy || !name.trim() || clash || password.length < 8 || !keys.trim()} onClick={() => void create()}>{busy ? "Creating…" : "Create"}</button></>}>
      <div className="form">
        {problem && <div className="alert">{problem}</div>}
        <label className="field"><span>Username</span><input className="input mono" value={name} autoFocus onChange={(e) => setName(e.target.value)} />{clash && <small className="bad-text">That account already exists.</small>}</label>
        <label className="field"><span>Password</span><input className="input" type="password" value={password} onChange={(e) => setPassword(e.target.value)} /><small className="hint">At least 8 characters. sudo asks for it.</small></label>
        <label className="field"><span>Public key</span><textarea className="input mono" rows={2} value={keys} onChange={(e) => setKeys(e.target.value)} /></label>
        <LocalKeyPicker value={keys} onChange={setKeys} forUser={name} server={s.profile.name} />
      </div>
    </Modal>
  );
}

function KeyDialog({ s, onClose, onDone }: { s: SessionState; onClose: () => void; onDone: () => void }) {
  const toast = useStore((x) => x.toast);
  const [lines, setLines] = useState("");
  const [busy, setBusy] = useState(false);
  async function allow() {
    setBusy(true);
    try {
      let local: LocalKey | undefined;
      const all = await api.localSshKeys();
      for (const line of lines.split("\n").map((l) => l.trim()).filter(Boolean)) {
        await api.addAuthorizedKey(s.info.id, line);
        local ??= all.find((k) => k.publicLine.split(" ")[1] === line.split(" ")[1]);
      }
      if (local) await offerKeyLogin(s, local);
      onDone();
    } catch (e) {
      toast({ kind: "error", title: "The key wasn't added", body: asApiError(e).message });
    } finally {
      setBusy(false);
    }
  }
  return (
    <Modal title="Sign in with a key" subtitle={<>The key is allowed for <span className="mono">{s.profile.username}</span>; then Orbital offers to sign in with it.</>} keepOnOutsideClick onClose={onClose}
      footer={<><button className="btn" onClick={onClose}>Cancel</button><button className="btn primary" disabled={busy || !lines.trim()} onClick={() => void allow()}>{busy ? "Adding…" : "Allow this key"}</button></>}>
      <div className="form">
        <label className="field"><span>Public key</span><textarea className="input mono" rows={3} value={lines} onChange={(e) => setLines(e.target.value)} placeholder="Pick one below, or paste a line starting with ssh-ed25519" /></label>
        <LocalKeyPicker value={lines} onChange={setLines} forUser={s.profile.username} server={s.profile.name} />
      </div>
    </Modal>
  );
}
