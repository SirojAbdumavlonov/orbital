import { CircleCheckBig, Globe, Plus, Trash2, X } from "lucide-react";
import { useEffect, useState } from "react";
import { confirm, Skeleton } from "../components/ui";
import { api, asApiError, type StatusPage, type StatusSpec } from "../lib/api";
import { SessionState, useStore } from "../store";

const EMPTY: StatusSpec = { title: "Status", checks: [{ name: "Website", url: "" }] };

/** A public "is it working?" page, kept up to date by the server itself. */
export function StatusPageView({ s }: { s: SessionState }) {
  const sid = s.info.id;
  const toast = useStore((x) => x.toast);
  const [page, setPage] = useState<StatusPage | null>(null);
  const [draft, setDraft] = useState<StatusSpec>(EMPTY);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const say = (e: unknown) => asApiError(e).message.replace(/^Invalid input: /, "");
  useEffect(() => {
    let alive = true;
    api.statusPage(sid).then((p) => {
      if (!alive) return;
      setPage(p);
      if (p.spec) setDraft(p.spec);
    }, (e) => { if (alive) { setPage({ spec: null, folder: "" }); setError(say(e)); } });
    return () => { alive = false; };
  }, [sid]);

  const row = (i: number, patch: Partial<{ name: string; url: string }>) =>
    setDraft({ ...draft, checks: draft.checks.map((c, n) => (n === i ? { ...c, ...patch } : c)) });

  async function save() {
    setBusy(true);
    setError(null);
    try {
      const p = await api.statusPageSave(sid, draft);
      setPage(p);
      if (p.spec) setDraft(p.spec);
      toast({ kind: "success", title: "Status page saved", body: "The server checks the addresses every minute." });
    } catch (e) {
      setError(say(e));
    }
    setBusy(false);
  }

  async function remove() {
    if (!(await confirm({ title: "Remove the status page?", body: "The checks stop, and the page and its history are deleted from the server. An nginx site you made for it stays until you remove it in the Nginx tab.", confirmLabel: "Remove", danger: true }))) return;
    setBusy(true);
    setError(null);
    try {
      await api.statusPageRemove(sid);
      setPage({ spec: null, folder: page?.folder ?? "" });
      setDraft(EMPTY);
    } catch (e) {
      setError(say(e));
    }
    setBusy(false);
  }

  if (!page) return <div className="statuspage"><Skeleton /></div>;
  return (
    <div className="statuspage">
      {page.spec ? (
        <div className="statuspage-live">
          <CircleCheckBig size={18} />
          <div>
            <b>The page is being written every minute</b>
            <span className="faint">It is in <span className="mono" data-no-i18n>{page.folder}</span>. Give it an address such as <span className="mono" data-no-i18n>status.example.com</span> so people can open it.</span>
          </div>
          <button className="btn" onClick={() => useStore.getState().setNewWebsite(sid, undefined, page.folder)}><Globe size={13} /> Put it on a domain</button>
        </div>
      ) : (
        <p className="faint">A page your clients can open to see whether your websites are working, with 90 days of history. <span data-no-i18n>{s.profile.name}</span> checks the addresses itself, so it keeps going when Orbital is closed.</p>
      )}
      <label className="statuspage-field"><span>Title of the page</span>
        <input value={draft.title} maxLength={80} onChange={(e) => setDraft({ ...draft, title: e.target.value })} />
      </label>
      <div className="statuspage-field"><span>What to check</span>
        {draft.checks.map((c, i) => (
          <div key={i} className="statuspage-row">
            <input value={c.name} placeholder="Website" aria-label="Name visitors see" maxLength={80} onChange={(e) => row(i, { name: e.target.value })} />
            <input value={c.url} placeholder="https://example.com" aria-label="Address to check" spellCheck={false} onChange={(e) => row(i, { url: e.target.value })} />
            <button className="icon-btn" aria-label="Remove this row" disabled={draft.checks.length < 2} onClick={() => setDraft({ ...draft, checks: draft.checks.filter((_, n) => n !== i) })}><X size={14} /></button>
          </div>
        ))}
        <div><button className="btn" onClick={() => setDraft({ ...draft, checks: [...draft.checks, { name: "", url: "" }] })}><Plus size={13} /> Add another</button></div>
      </div>
      {error && <div className="notice bad-text">{error}</div>}
      <div className="statuspage-actions">
        <button className="btn primary" disabled={busy || draft.checks.some((c) => !c.url.trim())} onClick={save}>{busy ? "Saving…" : page.spec ? "Save changes" : "Create the status page"}</button>
        {page.spec && <button className="btn" disabled={busy} onClick={remove}><Trash2 size={13} /> Remove</button>}
      </div>
      <p className="faint" style={{ fontSize: 12 }}>Visitors see the names you type, never the addresses.</p>
    </div>
  );
}
