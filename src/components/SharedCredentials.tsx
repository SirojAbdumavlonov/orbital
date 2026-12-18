import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { FolderOpen, KeyRound, Pencil, Plus, Trash2 } from "lucide-react";
import { api, asApiError, SharedCredential } from "../lib/api";
import { useStore } from "../store";
import { confirm, Modal } from "./ui";
import { CrashGuard } from "./CrashGuard";

/** Shared sign-ins: one user name and password (or key) that several servers use. Settings → Security. */
export function SharedCredentials() {
  const [list, setList] = useState<SharedCredential[] | null>(null);
  const [editing, setEditing] = useState<SharedCredential | "new" | null>(null);
  const profiles = useStore((s) => s.profiles);
  const toast = useStore((s) => s.toast);

  const reload = () => api.credentials().then(setList).catch(() => setList([]));
  useEffect(() => void reload(), []);

  async function remove(c: SharedCredential) {
    const ok = await confirm({
      title: `Delete ${c.name}?`,
      body: c.servers.length
        ? `${c.servers.length} server${c.servers.length === 1 ? "" : "s"} use it. They keep signing in with what they have now, but a change here no longer reaches them.`
        : "No server uses it.",
      confirmLabel: "Delete",
    });
    if (!ok) return;
    try {
      await api.deleteCredential(c.id);
      await reload();
      await useStore.getState().loadProfiles();
    } catch (e) {
      toast({ kind: "error", title: "Couldn't delete it", body: asApiError(e).message });
    }
  }

  return (
    <div className="shared-creds">
      {list?.length === 0 && <p className="faint" style={{ margin: "0 0 8px" }}>None yet. Make one when several servers sign in the same way.</p>}
      {list?.map((c) => (
        <div key={c.id} className="shared-cred">
          <KeyRound size={14} />
          <div className="shared-cred-main">
            <b>{c.name}</b>
            <span className="faint">
              {c.username} · {c.authMethod === "key" ? "key file" : "password"} ·{" "}
              {c.servers.length ? c.servers.map((id) => profiles.find((p) => p.id === id)?.name ?? "?").join(", ") : "no servers yet"}
            </span>
          </div>
          <button className="btn ghost" title="Edit" aria-label={`Edit ${c.name}`} onClick={() => setEditing(c)}><Pencil size={13} /></button>
          <button className="btn ghost" title="Delete" aria-label={`Delete ${c.name}`} onClick={() => void remove(c)}><Trash2 size={13} /></button>
        </div>
      ))}
      <button className="btn" onClick={() => setEditing("new")}><Plus size={13} /> New shared credential</button>
      {editing && (
        <CrashGuard name="Shared credential" layer onDismiss={() => setEditing(null)}>
          <CredentialDialog
            existing={editing === "new" ? null : editing}
            onClose={() => setEditing(null)}
            onSaved={async () => {
              setEditing(null);
              await reload();
              await useStore.getState().loadProfiles();
            }}
          />
        </CrashGuard>
      )}
    </div>
  );
}

function CredentialDialog({ existing, onClose, onSaved }: { existing: SharedCredential | null; onClose: () => void; onSaved: () => void }) {
  const [name, setName] = useState(existing?.name ?? "");
  const [username, setUsername] = useState(existing?.username ?? "");
  const [method, setMethod] = useState<"password" | "key">(existing?.authMethod ?? "password");
  const [keyPath, setKeyPath] = useState(existing?.keyPath ?? "");
  const [secret, setSecret] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function pickKey() {
    const path = await open({ multiple: false, directory: false, title: "Choose a private key", defaultPath: "~/.ssh" });
    if (typeof path === "string") setKeyPath(path);
  }

  async function save() {
    setBusy(true);
    setError(null);
    try {
      await api.saveCredential({ id: existing?.id, name, username, authMethod: method, keyPath: method === "key" ? keyPath : null, secret: secret || null });
      onSaved();
    } catch (e) {
      setError(asApiError(e).message);
      setBusy(false);
    }
  }

  const n = existing?.servers.length ?? 0;
  return (
    <Modal
      title={existing ? `Edit ${existing.name}` : "New shared credential"}
      subtitle="Servers that use it sign in with this user name and secret. Change it here and every one of them follows."
      onClose={onClose}
      footer={
        <>
          <button className="btn" onClick={onClose}>Cancel</button>
          <button className="btn primary" disabled={busy || !name.trim() || !username.trim() || (method === "key" && !keyPath.trim())} onClick={() => void save()}>
            {busy ? "Saving…" : n ? `Save for ${n} server${n === 1 ? "" : "s"}` : "Save"}
          </button>
        </>
      }
    >
      <label className="field">
        <span>Name</span>
        <input className="input" autoFocus placeholder="Staging deploy account" value={name} onChange={(e) => setName(e.target.value)} />
      </label>
      <label className="field">
        <span>User name</span>
        <input className="input mono" autoComplete="off" value={username} onChange={(e) => setUsername(e.target.value)} />
      </label>
      <div className="field">
        <span>Signs in with</span>
        <div className="segmented">
          <button type="button" className={method === "password" ? "on" : ""} onClick={() => setMethod("password")}>Password</button>
          <button type="button" className={method === "key" ? "on" : ""} onClick={() => setMethod("key")}>Key file</button>
        </div>
      </div>
      {method === "key" && (
        <label className="field">
          <span>Private key</span>
          <div style={{ display: "flex", gap: 6 }}>
            <input className="input mono" placeholder="~/.ssh/id_ed25519" value={keyPath} onChange={(e) => setKeyPath(e.target.value)} />
            <button type="button" className="btn" onClick={() => void pickKey()}><FolderOpen size={14} /> Choose</button>
          </div>
        </label>
      )}
      <label className="field">
        <span>{method === "key" ? "Key passphrase" : "Password"}</span>
        <input className="input mono" type="password" autoComplete="new-password" value={secret} onChange={(e) => setSecret(e.target.value)} />
        <span className="hint">
          {existing?.hasSecret ? "One is saved. Leave this empty to keep it. " : ""}
          Saved encrypted on this computer, behind Touch ID if you turned it on, and never written to the audit log.
        </span>
      </label>
      {error && <div className="alert" role="alert">{error}</div>}
    </Modal>
  );
}
