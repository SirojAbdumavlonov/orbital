import { FolderLock, Trash2 } from "lucide-react";
import { useState } from "react";
import { api, asApiError } from "../lib/api";
import { useRemote } from "../lib/remote";
import { SessionState, useStore } from "../store";
import { LocalKeyPicker } from "./LocalKeyPicker";
import { confirm, Modal } from "./ui";

/** Users → SFTP-only user: an account that can move files in its own folder and nothing else. */
export function SftpUserDialog({ s, onClose }: { s: SessionState; onClose: () => void }) {
  const toast = useStore((x) => x.toast);
  const sid = s.info.id;
  const state = useRemote(() => api.sftpState(sid), [sid]);
  const [name, setName] = useState("");
  const [pw, setPw] = useState("");
  const [pw2, setPw2] = useState("");
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState<string | null>(null);
  const st = state.data;

  const nameOk = /^[a-z_][a-z0-9_-]{0,31}$/.test(name) && name !== "root";
  const pwProblem = pw ? (pw.length < 8 ? "At least 8 characters" : pw !== pw2 ? "The two passwords differ" : null) : null;
  const hasKey = key.trim().length > 0;
  const ready = nameOk && !pwProblem && (!!pw || hasKey) && st?.includesDropins !== false;

  async function create() {
    setBusy(true);
    try {
      await api.createSftpUser(sid, name, pw || null, hasKey ? key.trim() : null);
      setDone(name);
      setPw("");
      setPw2("");
      void state.reload();
    } catch (e) {
      toast({ kind: "error", title: `Couldn't create ${name}`, body: asApiError(e).message });
    } finally {
      setBusy(false);
    }
  }

  async function remove(who: string) {
    const ok = await confirm({
      title: `Remove ${who}?`,
      body: `${who} can no longer sign in. Their files in /srv/sftp/${who} stay on the server.`,
      confirmLabel: "Remove account",
      danger: true,
    });
    if (!ok) return;
    try {
      await api.removeSftpUser(sid, who, false);
      void state.reload();
      toast({ kind: "success", title: `${who} removed`, body: `Files kept in /srv/sftp/${who}` });
    } catch (e) {
      toast({ kind: "error", title: `Couldn't remove ${who}`, body: asApiError(e).message });
    }
  }

  return (
    <Modal title="SFTP-only user" wide subtitle={`A person or program that can upload and download files on ${s.profile.name}, and do nothing else.`} onClose={busy ? undefined : onClose}
      footer={<><button className="btn" disabled={busy} onClick={onClose}>Close</button><button className="btn primary" disabled={!ready || busy} onClick={create}><FolderLock size={13} /> {busy ? "Creating…" : "Create SFTP user"}</button></>}>
      <div className="form">
        {st && !st.includesDropins && <div className="alert">This server's sshd doesn't read /etc/ssh/sshd_config.d, so the SFTP-only rule can't be added here. Nothing will be changed.</div>}
        {st?.passwordLogin === false && pw && <div className="notice">This server doesn't allow password sign-in at all, so a password won't work. Use an SSH key, or allow passwords in the SSH server tab first.</div>}
        <label className="field"><span>User name</span>
          <input className="input mono" autoFocus value={name} onChange={(e) => { setName(e.target.value.toLowerCase()); setDone(null); }} placeholder="uploads" />
          <small className="hint">{name && !nameOk ? <span className="bad-text">Lowercase letters, digits, - and _, starting with a letter</span> : "A new account. It sees only its own folder, /files."}</small>
        </label>
        <div className="row2" style={{ gridTemplateColumns: "1fr 1fr" }}>
          <label className="field"><span>Password (optional)</span><input className="input" type="password" autoComplete="new-password" value={pw} onChange={(e) => setPw(e.target.value)} /></label>
          <label className="field"><span>Repeat password</span><input className="input" type="password" autoComplete="new-password" value={pw2} onChange={(e) => setPw2(e.target.value)} /></label>
        </div>
        {pw && pwProblem && <small className="bad-text">{pwProblem}</small>}
        <div className="field"><span>SSH key (optional)</span>
          <LocalKeyPicker value={key} onChange={setKey} forUser={name} server={s.profile.name} />
          <small className="hint">One public key. Give a password, a key, or both.</small>
        </div>
        {done && (
          <div className="notice">
            <b>{done} is ready.</b> To use it from Orbital, add a server with the SFTP protocol: host {s.profile.host}, port {s.profile.port}, user {done}. It has no shell, so a terminal won't open.
          </div>
        )}
        {st && st.users.length > 0 && (
          <div className="field"><span>SFTP-only accounts on this server</span>
            {st.users.map((u) => (
              <div key={u} style={{ display: "flex", alignItems: "center", gap: 8, marginTop: 4 }}>
                <span className="mono" style={{ flex: 1 }}>{u}</span>
                <button className="icon-btn" aria-label={`Remove ${u}`} title="Remove" onClick={() => void remove(u)}><Trash2 size={13} /></button>
              </div>
            ))}
          </div>
        )}
      </div>
    </Modal>
  );
}
