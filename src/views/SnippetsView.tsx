import { CheckCircle2, Copy, Download, Play, Upload, Plus, Save, Shield, Sparkles, Trash2, XCircle , ShieldCheck } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { freeSnippetName, readSnippetFile, snippetFile } from "../lib/snippetFile";
import { confirm } from "../components/ui";
import { useKept } from "../lib/kept";
import { api, asApiError, Snippet, SnippetInput, SnippetRun } from "../lib/api";
import { isSsh, useStore } from "../store";

const PARAM = /\{\{\s*([A-Za-z_][A-Za-z0-9_]{0,31})\s*\}\}/g;
const paramsOf = (cmd: string) => [...new Set([...cmd.matchAll(PARAM)].map((m) => m[1]))];
const blank: SnippetInput = { name: "", command: "", description: null, sudo: false };

/** Saved commands, run on one or many connected servers at once. */
export function SnippetsView() {
  const toast = useStore((x) => x.toast);
  const [list, setList] = useState<Snippet[] | null>(null);
  const [selId, setSelId] = useKept<string | "new" | null>("snippets:sel", null);
  // Unsaved text per snippet ("new" for one not created yet), kept while Orbital runs.
  const [drafts, setDrafts] = useKept<Record<string, SnippetInput>>("snippets:drafts", {});
  const draft = (id: string, f: SnippetInput | null) =>
    setDrafts((d) => {
      const next = { ...d };
      if (f) next[id] = f;
      else delete next[id];
      return next;
    });
  const load = () => api.snippets().then((l) => { setList(l); return l; }).catch(() => { setList([]); return []; });
  useEffect(() => { load().then((l) => setSelId((cur) => cur ?? l[0]?.id ?? null)); }, []);
  const sel = selId === "new" ? null : list?.find((s) => s.id === selId) ?? null;

  const fileInput = useRef<HTMLInputElement>(null);
  function exportAll() {
    if (!list?.length) return;
    const a = document.createElement("a");
    a.href = URL.createObjectURL(new Blob([snippetFile(list)], { type: "application/json" }));
    a.download = "orbital-snippets.json";
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 1000);
  }
  async function importFile(f: File | undefined) {
    if (!f) return;
    const r = readSnippetFile(await f.text());
    if (!r.ok) return toast({ kind: "error", title: "Couldn't read that file", body: r.why });
    const taken = new Set((list ?? []).map((s) => s.name.toLowerCase()));
    let added = 0;
    const failed: string[] = [];
    for (const s of r.snippets) {
      const name = freeSnippetName(s.name, taken);
      try { await api.saveSnippet(null, { ...s, name }); taken.add(name.toLowerCase()); added++; } catch (e) { failed.push(`${s.name}: ${asApiError(e).message.replace(/^Invalid input: /, "")}`); }
    }
    const l = await load();
    if (added) setSelId(l[l.length - 1]?.id ?? null);
    toast({ kind: failed.length ? "error" : "success", title: `${added} snippet${added === 1 ? "" : "s"} added`, body: failed.length ? `Skipped: ${failed.join("; ")}` : "They are yours to edit. Check the commands before running them on a server." });
  }
  async function examples() {
    try {
      const l = await api.addExampleSnippets();
      setList(l);
      setSelId(l[0]?.id ?? null);
    } catch (e) {
      toast({ kind: "error", title: "Couldn't add the examples", body: asApiError(e).message });
    }
  }

  return (
    <div className="view">
      <div className="domains">
        <nav className="domains-nav">
          <button className="btn domains-add" style={{ marginTop: 0, marginBottom: 8 }} onClick={() => { if (!drafts.new) draft("new", blank); setSelId("new"); }}><Plus size={13} /> New snippet</button>
          <div className="row" style={{ gap: 6, marginBottom: 8 }}>
            <button className="btn" onClick={() => fileInput.current?.click()} title="Add snippets from a file someone shared"><Upload size={13} /> Import</button>
            <button className="btn" disabled={!list?.length} onClick={exportAll} title="Save every snippet to a file to share"><Download size={13} /> Export</button>
            <input ref={fileInput} type="file" accept="application/json,.json" hidden onChange={(e) => { void importFile(e.target.files?.[0]); e.target.value = ""; }} />
          </div>
          {drafts.new && (
            <button className={`nav-item ${selId === "new" ? "on" : ""}`} onClick={() => setSelId("new")} title="Not created yet">
              <Plus size={13} /> <span className="grow">{drafts.new.name.trim() || "New snippet"}</span> <span className="faint">draft</span>
            </button>
          )}
          {list?.map((s) => (
            <button key={s.id} className={`nav-item ${selId === s.id ? "on" : ""}`} onClick={() => setSelId(s.id)} title={s.description ?? s.command}>
              {s.sudo ? <Shield size={13} /> : <Play size={13} />} <span className="grow">{s.name}</span>{drafts[s.id] && <span className="faint">edited</span>}
            </button>
          ))}
          {list && list.length === 0 && (
            <div className="domains-note faint">
              <p style={{ margin: "4px 0 10px" }}>No snippets yet. Save commands you run often, with blanks to fill in, and run them on several servers at once.</p>
              <button className="btn" onClick={examples}><Sparkles size={13} /> Add examples</button>
            </div>
          )}
        </nav>
        {selId ? (
          <SnippetPage
            key={selId}
            snippet={sel}
            draft={drafts[selId]}
            onDraft={(f) => draft(selId, f)}
            onSaved={(s) => { draft(selId, null); load(); setSelId(s.id); }}
            onDeleted={() => { draft(selId, null); load().then((l) => setSelId(l[0]?.id ?? null)); }}
          />
        ) : (
          <div className="empty"><div><h3>Snippets</h3><p>Pick a snippet, or make a new one.</p></div></div>
        )}
      </div>
    </div>
  );
}

function SnippetPage({ snippet, draft, onDraft, onSaved, onDeleted }: { snippet: Snippet | null; draft?: SnippetInput; onDraft: (f: SnippetInput | null) => void; onSaved: (s: Snippet) => void; onDeleted: () => void }) {
  const toast = useStore((x) => x.toast);
  const sessions = useStore((x) => x.sessions);
  const servers = useMemo(() => Object.values(sessions).filter((s) => isSsh(s) && !s.lost), [sessions]);
  const stored = snippet ? { name: snippet.name, command: snippet.command, description: snippet.description, sudo: snippet.sudo } : blank;
  const [f, setForm] = useState<SnippetInput>(() => draft ?? stored);
  const setF = (next: SnippetInput) => {
    setForm(next);
    const same = snippet && JSON.stringify({ ...next, description: next.description || null }) === JSON.stringify({ ...stored, description: stored.description || null });
    onDraft(same ? null : next);
  };
  const [values, setValues] = useState<Record<string, string>>({});
  const [targets, setTargets] = useState<Set<string>>(() => new Set(servers.length === 1 ? [servers[0].info.id] : []));
  const [runs, setRuns] = useState<SnippetRun[] | null>(null);
  const [busy, setBusy] = useState<"save" | "run" | null>(null);
  const [error, setError] = useState<string | null>(null);
  const dirty = !snippet || f.name !== snippet.name || f.command !== snippet.command || (f.description ?? "") !== (snippet.description ?? "") || f.sudo !== snippet.sudo;
  const params = paramsOf(f.command);
  const missing = params.filter((p) => !values[p]?.trim());

  async function save(): Promise<Snippet | null> {
    setBusy("save");
    setError(null);
    try {
      const s = await api.saveSnippet(snippet?.id ?? null, f);
      onSaved(s);
      return s;
    } catch (e) {
      setError(asApiError(e).message);
      return null;
    } finally {
      setBusy(null);
    }
  }

  async function run() {
    // Run what is on screen: unsaved edits are saved first.
    const s = dirty ? await save() : snippet;
    if (!s) return;
    if (s.sudo || targets.size > 1) {
      const names = servers.filter((x) => targets.has(x.info.id)).map((x) => x.profile.name).join(", ");
      const ok = await confirm({
        title: `Run "${s.name}" on ${targets.size === 1 ? names : `${targets.size} servers`}?`,
        body: `${s.sudo ? "As root (sudo). " : ""}${targets.size > 1 ? `On: ${names}.` : ""}`.trim(),
        confirmLabel: "Run",
      });
      if (!ok) return;
    }
    setBusy("run");
    setRuns(null);
    try {
      setRuns(await api.runSnippet(s.id, [...targets], values));
    } catch (e) {
      toast({ kind: "error", title: "Couldn't run the snippet", body: asApiError(e).message });
    } finally {
      setBusy(null);
    }
  }

  async function sudoAgain(sid: string) {
    setBusy("run");
    try {
      if (!snippet) return;
      const [again] = await api.runSnippet(snippet.id, [sid], values, true);
      setRuns((rs) => rs?.map((r) => (r.sessionId === sid && again ? again : r)) ?? null);
    } catch (e) {
      toast({ kind: "error", title: "Couldn't run it with sudo", body: asApiError(e).message });
    } finally {
      setBusy(null);
    }
  }

  async function remove() {
    if (!snippet) return;
    if (!(await confirm({ title: `Delete "${snippet.name}"?`, body: "Only the saved command is deleted; nothing changes on any server.", confirmLabel: "Delete", danger: true }))) return;
    await api.deleteSnippet(snippet.id);
    onDeleted();
  }

  const okCount = runs?.filter((r) => r.output?.exitCode === 0).length ?? 0;
  return (
    <div className="domains-main scroll">
      <div className="settings" style={{ maxWidth: 900 }}>
        <div className="snippet-edit">
          <div className="row-fields">
            <label className="field" style={{ flex: 2 }}><span>Name</span><input className="input" autoFocus={!snippet} value={f.name} onChange={(e) => setF({ ...f, name: e.target.value })} placeholder="Restart a service" /></label>
            <label className="field" style={{ flex: 3 }}><span>Description (optional)</span><input className="input" value={f.description ?? ""} onChange={(e) => setF({ ...f, description: e.target.value })} /></label>
          </div>
          <label className="field"><span>Command</span>
            <textarea className="input mono snippet-command" rows={4} spellCheck={false} value={f.command} onChange={(e) => setF({ ...f, command: e.target.value })} placeholder="systemctl restart {{service}}" />
            <small className="hint">Runs with <span className="mono">sh</span> on the server. Write <span className="mono">{"{{name}}"}</span> for a blank to fill in when you run it; each value is passed as one quoted word, so it can't run anything else.</small>
          </label>
          <div className="snippet-actions">
            <label className="check"><input type="checkbox" checked={f.sudo} onChange={(e) => setF({ ...f, sudo: e.target.checked })} /><span>Run as root (sudo)</span></label>
            <span className="spacer" />
            {snippet && <button className="btn danger" onClick={remove}><Trash2 size={13} /> Delete</button>}
            {!snippet && draft && <button className="btn" onClick={onDeleted}>Discard</button>}
            {snippet && draft && <button className="btn" onClick={() => { setForm(stored); onDraft(null); }}>Undo changes</button>}
            <button className="btn" disabled={!dirty || busy !== null || !f.name.trim() || !f.command.trim()} onClick={save}><Save size={13} /> {snippet ? "Save" : "Create"}</button>
          </div>
          {error && <div className="notice bad-text" style={{ margin: 0 }}>{error}</div>}
        </div>

        <h3 className="settings-title">Run</h3>
        {params.length > 0 && (
          <div className="row-fields snippet-params">
            {params.map((p) => (
              <label key={p} className="field"><span className="mono">{p}</span>
                <input className="input mono" value={values[p] ?? ""} onChange={(e) => setValues({ ...values, [p]: e.target.value })} />
              </label>
            ))}
          </div>
        )}
        {servers.length === 0 ? (
          <p className="muted">Connect to a server (SSH) to run this snippet on it.</p>
        ) : (
          <div className="chips snippet-targets">
            <span className="faint">On:</span>
            {servers.map((s) => (
              <button key={s.info.id} className={`chip ${targets.has(s.info.id) ? "on" : ""}`} onClick={() => setTargets((t) => { const n = new Set(t); if (n.has(s.info.id)) n.delete(s.info.id); else n.add(s.info.id); return n; })}>
                {s.profile.name}
              </button>
            ))}
            {servers.length > 1 && <button className="chip" onClick={() => setTargets(new Set(targets.size === servers.length ? [] : servers.map((s) => s.info.id)))}>{targets.size === servers.length ? "None" : "All"}</button>}
          </div>
        )}
        <div className="snippet-actions">
          <button className="btn primary" disabled={busy !== null || targets.size === 0 || !f.command.trim() || !f.name.trim() || missing.length > 0} onClick={run}>
            <Play size={13} /> {busy === "run" ? "Running…" : `Run${targets.size > 1 ? ` on ${targets.size} servers` : ""}`}
          </button>
          {missing.length > 0 && targets.size > 0 && <span className="faint">Fill in {missing.join(", ")}</span>}
          {runs && <span className="faint">{okCount} of {runs.length} succeeded</span>}
        </div>

        {runs?.map((r) => {
          const ok = r.output?.exitCode === 0;
          const text = r.output ? [r.output.stdout, r.output.stderr].filter((x) => x.trim()).join("\n") : "";
          return (
            <div key={r.sessionId} className={`snippet-result ${ok ? "ok" : "bad"}`}>
              <div className="snippet-result-head">
                {ok ? <CheckCircle2 size={14} className="ok-text" /> : <XCircle size={14} className="bad-text" />}
                <b>{servers.find((s) => s.info.id === r.sessionId)?.profile.name ?? r.server}</b>
                <span className="faint mono">{r.server}</span>
                <span className="spacer" />
                {r.output && <span className="faint">exit {r.output.exitCode} · {(r.output.durationMs / 1000).toFixed(1)} s</span>}
                {text && <button className="icon-btn" aria-label="Copy output" onClick={() => { navigator.clipboard?.writeText(text).catch(() => {}); toast({ kind: "success", title: "Output copied" }); }}><Copy size={13} /></button>}
              </div>
              {r.error && <div className="bad-text" style={{ padding: "0 12px 10px" }}>{r.error}</div>}
              {r.needsSudo && (
                <div className="snippet-sudo">
                  <span>The server refused it as the login user.</span>
                  <button className="btn" disabled={!!busy} onClick={() => sudoAgain(r.sessionId)}><ShieldCheck size={13} /> Run again with sudo</button>
                </div>
              )}
              {r.output && <pre className="output">{text || "(no output)"}</pre>}
            </div>
          );
        })}
        {runs && <p className="footnote">Sent: <span className="mono">{runs[0]?.command}</span>. Every run is in the activity log, per server.</p>}
      </div>
    </div>
  );
}
