import { useKept } from "../lib/kept";
import { History, RefreshCw, RotateCcw, Search } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { DiffEditor, DiffOnMount } from "../components/CodeEditor";
import { confirm, Skeleton } from "../components/ui";
import { api, asApiError, ConfigFile, ConfigHistory } from "../lib/api";
import { bytes, relativeTime } from "../lib/format";
import { languageFor } from "../lib/language";
import { useRemote } from "../lib/remote";
import { codeFont, useResolvedTheme } from "../lib/settings";
import { SessionState, useStore } from "../store";

/** "20261117093000" (UTC) → a Date. */
export function stampDate(stamp: string): Date | null {
  const m = stamp.match(/^(\d{4})(\d{2})(\d{2})(\d{2})(\d{2})(\d{2})$/);
  return m ? new Date(Date.UTC(+m[1], +m[2] - 1, +m[3], +m[4], +m[5], +m[6])) : null;
}

const baseName = (p: string) => p.split("/").pop() || p;

/**
 * Config history: every file safe save kept earlier versions of, on this
 * server. Pick a file and a version to compare it with what is there now, and
 * put it back through safe save (checked, and the current one is kept too).
 */
export function ConfigHistoryView({ s }: { s: SessionState }) {
  const sid = s.info.id;
  const toast = useStore((x) => x.toast);
  const monacoTheme = useResolvedTheme() === "light" ? "orbital-light" : "orbital-dark";
  const { data, error, loading, reload } = useRemote<ConfigHistory>(() => api.configHistory(sid), [sid]);
  const [q, setQ] = useKept(`${sid}:confighistory:q`, "");
  const [file, setFile] = useKept<string | null>(`${sid}:confighistory:file`, null);
  const [ver, setVer] = useKept<string | null>(`${sid}:confighistory:ver`, null);
  const [then, setThen] = useState<string | null>(null);
  const [now, setNow] = useState<string | null | false>(null);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const diffRef = useRef<Parameters<DiffOnMount>[0] | null>(null);
  useEffect(() => () => {
    const ed = diffRef.current;
    const m = ed?.getModel();
    ed?.setModel(null);
    m?.original.dispose();
    m?.modified.dispose();
  }, []);

  const files = useMemo(() => (data?.files ?? []).filter((f) => f.path.toLowerCase().includes(q.trim().toLowerCase())), [data, q]);
  const current: ConfigFile | undefined = data?.files.find((f) => f.path === file);

  useEffect(() => {
    if (!current) return setVer(null);
    setVer((v) => (v && current.versions.some((x) => x.path === v) ? v : current.versions[0]?.path ?? null));
  }, [file, data]);

  // Backups keep the original's permissions: a root-only one needs sudo to read.
  const [privileged, setPrivileged] = useState(false);
  useEffect(() => {
    if (!current || !ver) return;
    let alive = true;
    setThen(null);
    setNow(null);
    setProblem(null);
    const read = (p: boolean) => api.readBackup(sid, current.path, ver, p);
    read(privileged).catch((e) => (!privileged && s.info.elevation && asApiError(e).kind !== "InvalidInput" ? (setPrivileged(true), read(true)) : Promise.reject(e)))
      .then((t) => alive && setThen(t))
      .catch((e) => alive && setProblem(asApiError(e).message));
    api.readFile(sid, current.path).then((f) => alive && setNow(f.content)).catch(() => alive && setNow(false));
    return () => { alive = false; };
  }, [ver, current?.path, privileged]);

  async function restore() {
    if (!current || !ver) return;
    const v = current.versions.find((x) => x.path === ver);
    const d = v && stampDate(v.stamp);
    const ok = await confirm({
      title: `Restore ${baseName(current.path)} from ${d ? d.toLocaleString() : "this version"}?`,
      body: "It goes through safe save: it's checked first when the file has a checker (nginx -t, sshd -t, …), and the version in place now is kept as a backup, so you can undo this.",
      confirmLabel: "Restore",
    });
    if (!ok) return;
    setBusy(true);
    try {
      const rep = await api.restoreBackup(sid, current.path, ver, privileged);
      toast({ kind: "success", title: `Restored ${baseName(current.path)}`, body: rep.suggestedReload ? `Reload ${rep.suggestedReload} to apply it.` : undefined });
      reload();
    } catch (e) {
      const err = asApiError(e);
      toast({ kind: "error", title: "The version wasn't restored", body: err.data?.output ?? err.message });
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="view">
      <div className="toolbar view-toolbar">
        <span className="faint" style={{ fontSize: 12.5 }}>Earlier versions of config files on {s.profile.name}, kept each time you save with "Review & save".</span>
        <span className="spacer" />
        <button className="icon-btn" aria-label="Refresh" onClick={reload}><RefreshCw size={14} className={loading ? "spin" : ""} /></button>
      </div>
      {error && <div className="alert" style={{ margin: 16 }}>{error.message}</div>}
      {!data && !error && <Skeleton rows={8} />}
      {data && data.files.length === 0 && (
        <div className="empty">
          <div>
            <History size={22} />
            <h3>Nothing has been kept yet</h3>
            <p>When you save a config file with "Review &amp; save", Orbital keeps the version it replaced (the last 5 per file). They appear here.</p>
          </div>
        </div>
      )}
      {data && data.files.length > 0 && (
        <div className="history">
          <div className="history-files">
            <div className="search"><Search size={13} /><input className="input" style={{ width: "100%" }} placeholder="Find a file" value={q} onChange={(e) => setQ(e.target.value)} /></div>
            {data.truncated && <p className="faint" style={{ margin: "4px 2px", fontSize: 12 }}>Only the newest backups are listed.</p>}
            <div className="history-list">
              {files.map((f) => (
                <button key={f.path} className={`nav-item ${file === f.path ? "on" : ""}`} onClick={() => setFile(f.path)} title={f.path}>
                  <History size={13} />
                  <span className="grow"><span className="mono">{baseName(f.path)}</span><small>{f.path.slice(0, f.path.length - baseName(f.path).length) || "/"} · {f.versions.length} {f.versions.length === 1 ? "version" : "versions"}</small></span>
                </button>
              ))}
              {files.length === 0 && <p className="faint" style={{ padding: 8 }}>No file matches.</p>}
            </div>
          </div>
          <div className="history-detail">
            {!current && <p className="muted" style={{ padding: 16 }}>Pick a file to see its earlier versions.</p>}
            {current && (
              <>
                <div className="history-head">
                  <span className="mono grow" title={current.path}>{current.path}</span>
                  <button className="btn primary" disabled={!ver || then === null || busy} onClick={restore}><RotateCcw size={13} /> {busy ? "Restoring…" : "Restore this version"}</button>
                </div>
                <div className="history-versions">
                  {current.versions.map((v) => {
                    const d = stampDate(v.stamp);
                    return (
                      <button key={v.path} className={`chip ${ver === v.path ? "on" : ""}`} onClick={() => setVer(v.path)} title={v.path}>
                        {d ? d.toLocaleString([], { dateStyle: "medium", timeStyle: "short" }) : v.stamp}
                        <small> · {d ? relativeTime(Math.floor(d.getTime() / 1000)) : ""} · {bytes(v.size)}</small>
                      </button>
                    );
                  })}
                </div>
                {problem && <div className="notice bad-text" style={{ margin: 12 }}>{problem}</div>}
                {now === false && <p className="faint" style={{ margin: "8px 12px" }}>The file in place now couldn't be read, so there is nothing to compare with. Restoring still works.</p>}
                <div className="versions-diff history-diff">
                  <div className="versions-labels"><span>That version</span><span>In place now</span></div>
                  {then === null || now === null
                    ? <Skeleton rows={10} />
                    : <DiffEditor theme={monacoTheme} original={then} modified={now === false ? "" : now} language={languageFor(current.path)} keepCurrentOriginalModel keepCurrentModifiedModel
                        onMount={(ed) => (diffRef.current = ed)}
                        options={{ readOnly: true, renderSideBySide: true, useInlineViewWhenSpaceIsLimited: false, minimap: { enabled: false }, fontFamily: codeFont(), fontSize: 12.5, automaticLayout: true, scrollBeyondLastLine: false }} />}
                </div>
              </>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
