import { AlertTriangle, Clock, KeyRound, Plus, RefreshCw } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { api, asApiError, type LocalKey, type TeamItem, type TeamMember, type TeamSshKey } from "../lib/api";
import { accessServers, fromAccess, hasKey, inBatches, onServer, removalPlan, whyNot, type RowState } from "../lib/teamAccess";
import { useStore } from "../store";
import { NewKeyDialog } from "../views/SshKeysView";
import { confirm, Modal } from "./ui";

/** An open connection to the profile, if there is one. */
function openSession(profileId: string): string | null {
  const s = Object.values(useStore.getState().sessions).find((x) => x.profile.id === profileId && !x.lost);
  return s?.info.id ?? null;
}

export type AccessSubject =
  | { mode: "manage" | "remove"; member: TeamMember }
  | { mode: "former"; member: { id: string; name: string } };

/**
 * Which of your servers one teammate can sign in to. In `remove` mode it is the last step
 * before they leave the team; in `former` mode they have left already.
 */
export function AccessDialog({ teamId, subject, items, onRemove, onClose }: {
  teamId: string;
  subject: AccessSubject;
  items: TeamItem[];
  /** Takes the person out of the team (`remove` mode). */
  onRemove: () => Promise<void>;
  onClose: () => void;
}) {
  const toast = useStore((x) => x.toast);
  const profiles = useStore((x) => x.profiles);
  const [servers] = useState(() => accessServers(profiles));
  const [states, setStates] = useState<Record<string, RowState>>({});
  const [busy, setBusy] = useState(false);
  const [hours, setHours] = useState(0);
  const alive = useRef(true);
  const { id: member, name } = subject.member;
  const key: TeamSshKey | null = "sshKey" in subject.member ? subject.member.sshKey : null;
  const set = (id: string, s: RowState) => { if (alive.current) setStates((all) => ({ ...all, [id]: s })); };

  const check = useCallback(async (id: string) => {
    set(id, { kind: "checking" });
    try {
      set(id, fromAccess(await onServer(id, () => openSession(id), (sid) => api.teamAccessCheck(teamId, member, sid))));
    } catch (e) {
      set(id, { kind: "error", message: whyNot(e) });
    }
  }, [teamId, member]);
  const scan = useCallback(() => inBatches(servers.map((p) => p.id), 3, check), [servers, check]);
  useEffect(() => {
    alive.current = true;
    void scan();
    return () => { alive.current = false; };
  }, [scan]);

  async function give(id: string, serverName: string) {
    if (!key) return;
    set(id, { kind: "working" });
    try {
      await onServer(id, () => openSession(id), (sid) => api.teamAccessGive(teamId, member, key.fingerprint, hours || null, sid));
    } catch (e) {
      toast({ kind: "error", title: `Couldn't give ${name} access to ${serverName}`, body: whyNot(e) });
      return check(id);
    }
    // They need the address too.
    if (!items.some((i) => i.kind === "server" && i.localId === id && i.status !== "removed")) {
      try { await api.teamShare(teamId, "server", id); } catch (e) {
        toast({ kind: "error", title: `${name} has access, but ${serverName} couldn't be added to the team's list`, body: asApiError(e).message });
      }
    }
    toast({ kind: "success", title: `${name} can sign in to ${serverName}` });
    await check(id);
  }

  async function take(id: string, serverName: string): Promise<boolean> {
    set(id, { kind: "working" });
    try {
      await onServer(id, () => openSession(id), (sid) => api.teamAccessTake(teamId, member, sid));
    } catch (e) {
      set(id, { kind: "error", message: whyNot(e) });
      toast({ kind: "error", title: `Couldn't take ${name}'s access to ${serverName} away`, body: whyNot(e) });
      return false;
    }
    await check(id);
    return true;
  }

  async function takeOne(id: string, serverName: string) {
    if (!(await confirm({ title: `Take ${name}'s access to ${serverName} away?`, body: "Their SSH key is removed from the server. A terminal they already have open stays open until it is closed.", confirmLabel: "Take away", danger: true }))) return;
    if (await take(id, serverName)) toast({ kind: "success", title: `${name} can no longer sign in to ${serverName} with their key` });
  }

  const plan = removalPlan(servers.map((p) => p.id), states);
  const names = (ids: string[]) => servers.filter((p) => ids.includes(p.id)).map((p) => p.name).join(", ");

  async function takeAll() {
    setBusy(true);
    const failed: string[] = [];
    await inBatches(servers.filter((p) => plan.take.includes(p.id)), 3, async (p) => {
      if (!(await take(p.id, p.name))) failed.push(p.name);
    });
    if (!failed.length) {
      if (subject.mode === "remove") await onRemove();
      else toast({ kind: "success", title: `${name}'s key was taken off ${plan.take.length === 1 ? "the server" : `${plan.take.length} servers`}` });
      onClose();
    }
    if (alive.current) setBusy(false);
  }
  async function removeOnly() {
    setBusy(true);
    await onRemove();
    onClose();
  }

  const n = plan.take.length;
  const footer = subject.mode === "manage"
    ? <button className="btn" onClick={onClose}>Done</button>
    : <>
        <button className="btn" onClick={onClose} disabled={busy}>Cancel</button>
        {subject.mode === "remove" && (n > 0 || plan.checking) && <button className="btn" onClick={removeOnly} disabled={busy}>Remove, leave the servers as they are</button>}
        {n > 0 || plan.checking
          ? <button className="btn danger" onClick={takeAll} disabled={busy || plan.checking}>
              {plan.checking ? "Checking your servers…" : busy ? "Taking access away…" : subject.mode === "remove" ? `Take access away and remove ${name}` : "Take access away"}
            </button>
          : subject.mode === "remove" && <button className="btn danger" onClick={removeOnly} disabled={busy}>Remove {name}</button>}
      </>;

  return (
    <Modal
      title={subject.mode === "manage" ? `${name}'s access` : subject.mode === "remove" ? `Remove ${name} from the team` : `${name} left the team`}
      subtitle={subject.mode === "manage"
        ? `Giving access adds ${name}'s public SSH key to the server, for the user you connect as. The server also appears in the team's list, so ${name} gets its address.`
        : `These are your servers, checked just now for ${name}'s SSH key.`}
      onClose={onClose} keepOnOutsideClick wide footer={footer}>
      {subject.mode === "manage" && key && (
        <div className="team-key-line"><KeyRound size={13} /> <span>Their key</span><span className="mono faint" data-no-i18n>{key.fingerprint}</span></div>
      )}
      {subject.mode === "manage" && key && (
        <label className="team-key-line">
          <Clock size={13} /> <span>Give access for</span>
          <select value={hours} onChange={(e) => setHours(Number(e.target.value))}>
            <option value={0}>Until I take it away</option>
            <option value={1}>1 hour</option>
            <option value={24}>24 hours</option>
            <option value={168}>7 days</option>
            <option value={720}>30 days</option>
          </select>
          {hours > 0 && <span className="faint">The server ends it by itself, even if Orbital is closed.</span>}
        </label>
      )}
      {servers.length === 0 && <p className="faint">You have no SSH servers saved.</p>}
      <ul className="team-list">{servers.map((p) => {
        const s = states[p.id] ?? { kind: "checking" };
        return (
          <li key={p.id} className="team-row">
            <div className="team-row-main">
              <div className="team-row-title"><span data-no-i18n>{p.name}</span>
                {s.kind === "current" && !s.until && <span className="badge ok">can sign in</span>}
                {s.kind === "current" && s.until && <span className="badge ok">can sign in until <span data-no-i18n>{s.until}</span></span>}
                {s.kind === "expired" && <span className="badge">access ended <span data-no-i18n>{s.until}</span></span>}
                {s.kind === "old" && <span className="badge warn">can sign in with an old key</span>}
                {s.kind === "none" && <span className="badge">no access</span>}
                {s.kind === "checking" && <span className="faint">checking…</span>}
                {s.kind === "working" && <span className="faint">working…</span>}
              </div>
              <div className="team-row-detail mono faint" data-no-i18n>{p.username}@{p.host}</div>
              {s.kind === "error" && <div className="team-row-problem">{s.message}</div>}
            </div>
            <div className="team-row-actions">
              {s.kind === "error" && <button className="btn" onClick={() => void check(p.id)} disabled={busy}><RefreshCw size={13} /> Check again</button>}
              {subject.mode === "manage" && key && (s.kind === "none" || s.kind === "expired") && <button className="btn primary" onClick={() => void give(p.id, p.name)}>Give access</button>}
              {subject.mode === "manage" && key && s.kind === "old" && <button className="btn primary" onClick={() => void give(p.id, p.name)}>Switch to their new key</button>}
              {subject.mode === "manage" && key && s.kind === "current" && s.until && <button className="btn" onClick={() => void give(p.id, p.name)}>{hours ? "Set new end" : "Make it permanent"}</button>}
              {subject.mode === "manage" && hasKey(s) && <button className="btn" onClick={() => void takeOne(p.id, p.name)}>Take away</button>}
            </div>
          </li>
        );
      })}</ul>
      {subject.mode !== "manage" && !plan.checking && (
        <div className="team-offboard">
          {plan.unknown.length > 0 && <p className="team-offboard-warn"><AlertTriangle size={14} /> <span>Not checked: <span data-no-i18n>{names(plan.unknown)}</span>. {name} may still be able to sign in there.</span></p>}
          {n === 0 && plan.unknown.length === 0 && servers.length > 0 && <p className="faint">None of them lets {name}'s key in.</p>}
          <p className="faint">This covers SSH keys {name} shared through the team, for the user you connect as. If they know a password, or added another key themselves, change that on the server too.</p>
        </div>
      )}
    </Modal>
  );
}

/** Choosing which of this computer's SSH keys teammates give access to. */
export function MyKeyDialog({ teamId, current, onClose, onDone }: { teamId: string; current: TeamSshKey | null; onClose: () => void; onDone: () => void }) {
  const toast = useStore((x) => x.toast);
  const [keys, setKeys] = useState<LocalKey[] | null>(null);
  const [picked, setPicked] = useState<string | null>(null);
  const [making, setMaking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    api.localSshKeys().then((l) => {
      setKeys(l);
      setPicked(l.find((k) => k.fingerprint === current?.fingerprint)?.fingerprint ?? l.find((k) => k.algorithm === "ssh-ed25519")?.fingerprint ?? l[0]?.fingerprint ?? null);
    }).catch(() => setKeys([]));
  }, [current?.fingerprint]);
  const chosen = keys?.find((k) => k.fingerprint === picked) ?? null;
  async function use() {
    if (!chosen || busy) return;
    setBusy(true);
    setError(null);
    try {
      await api.teamPublishKey(teamId, chosen.publicLine);
      await useStore.getState().loadProfiles();
      toast({ kind: "success", title: "Your key is shared with the team" });
      onDone();
    } catch (e) {
      setError(asApiError(e).message.replace(/^Invalid input: /, ""));
      setBusy(false);
    }
  }
  if (making) return (
    <NewKeyDialog existing={(keys ?? []).map((k) => k.name)} defaultComment="" onClose={() => setMaking(false)}
      onMade={(k) => { setKeys((l) => [...(l ?? []), k]); setPicked(k.fingerprint); setMaking(false); }} />
  );
  return (
    <Modal title="Your SSH key for this team" subtitle="Teammates add this key to a server to let you in. Only the public half is shared; the private key stays on this computer." onClose={onClose} keepOnOutsideClick
      footer={<><button className="btn" onClick={onClose}>Cancel</button><button className="btn primary" disabled={!chosen || busy} onClick={use}>{busy ? "Sharing…" : "Use this key"}</button></>}>
      {keys?.length === 0 && <p className="faint">There are no SSH keys on this computer yet. Make one to continue.</p>}
      <ul className="team-pick">{keys?.map((k) => (
        <li key={k.fingerprint}><label>
          <input type="radio" name="team-key" checked={picked === k.fingerprint} onChange={() => setPicked(k.fingerprint)} />
          <span className="mono" data-no-i18n>{k.path}</span><span className="faint mono" data-no-i18n>{k.fingerprint}</span>
        </label></li>
      ))}</ul>
      {keys && <button className="btn" style={{ marginTop: 8 }} onClick={() => setMaking(true)}><Plus size={13} /> Make a new key</button>}
      {error && <div className="notice bad-text" style={{ margin: "12px 0 0" }}>{error}</div>}
    </Modal>
  );
}
