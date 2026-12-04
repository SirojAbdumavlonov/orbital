import { RefreshCw, ShieldAlert, Trash2 } from "lucide-react";
import { useState } from "react";
import { confirm, Rows, Skeleton } from "../components/ui";
import { api, asApiError, UserKey } from "../lib/api";
import { useRemote, withSafetyOverride } from "../lib/remote";
import { SessionState, useStore } from "../store";

/** Every account's authorized_keys, with weak and shared keys marked. */
export function KeyAuditList({ s }: { s: SessionState }) {
  const sid = s.info.id;
  const toast = useStore((x) => x.toast);
  const { data, setData, error, loading, reload } = useRemote(() => api.keyAudit(sid), [sid]);
  const [onlyMarked, setOnlyMarked] = useState(false);
  const marked = (k: UserKey) => !!k.weak || k.also.length > 0;
  const shown = (data?.keys ?? []).filter((k) => !onlyMarked || marked(k));
  const flagged = (data?.keys ?? []).filter(marked).length;

  async function remove(k: UserKey) {
    const ok = await confirm({
      title: `Stop this key from signing in as ${k.user}?`,
      body: "Whoever holds the key can no longer sign in to that account. Sessions already open stay open.",
      confirmLabel: "Remove key",
      danger: true,
    });
    if (!ok) return;
    try {
      const r = await withSafetyOverride((force) => api.removeUserKey(sid, k.user, k.line, force), "removing this key");
      if (r) setData(r);
    } catch (e) {
      toast({ kind: "error", title: "Couldn't remove the key", body: asApiError(e).message });
    }
  }

  return (
    <div className="scroll">
      <div className="toolbar view-toolbar">
        <label className="check"><input type="checkbox" checked={onlyMarked} onChange={(e) => setOnlyMarked(e.target.checked)} /><span>Only weak or shared keys ({flagged})</span></label>
        <span className="spacer" />
        <button className="icon-btn" aria-label="Refresh" onClick={reload}><RefreshCw size={14} className={loading ? "spin" : ""} /></button>
      </div>
      {error && <div className="notice bad-text">{error.message}</div>}
      {!data && !error && <Skeleton rows={4} />}
      {data && !data.complete && <div className="notice">Without root, only the files your account can read are listed. Turn on sudo in this server's settings to see everyone's.</div>}
      {data && shown.length === 0 && <p className="footnote">{onlyMarked ? "No weak or shared keys." : "No account has an SSH key."}</p>}
      {data && shown.length > 0 && (
        <table className="table">
          <thead><tr><th>Account</th><th>Key</th><th>Fingerprint</th><th /></tr></thead>
          <Rows>
            {shown.map((k) => (
              <tr key={`${k.user}\n${k.line}`}>
                <td className="mono nowrap"><b>{k.user}</b></td>
                <td>
                  <div className="key-name">
                    <span>{k.comment || <span className="faint">no comment</span>}</span>
                    {k.weak && <span className="badge warn" title={k.weak}><ShieldAlert size={11} /> Weak</span>}
                    {k.also.length > 0 && <span className="badge" title={`The same key signs in as ${k.also.join(", ")}`}>Shared with {k.also.length}</span>}
                    {k.options && <span className="badge" title={k.options}>Restricted</span>}
                  </div>
                </td>
                <td className="mono faint" title={k.fingerprint ?? ""}>{k.fingerprint ? `${k.fingerprint.slice(0, 19)}…` : "can't be read"}</td>
                <td style={{ textAlign: "right" }}><button className="icon-btn" aria-label={`Remove a key of ${k.user}`} title="Remove this key" onClick={() => void remove(k)}><Trash2 size={14} /></button></td>
              </tr>
            ))}
          </Rows>
        </table>
      )}
      <p className="footnote">Weak means DSA, or RSA under 2048 bits. A shared key can sign in to more than one account. Removing a key is recorded in the activity log.</p>
    </div>
  );
}
