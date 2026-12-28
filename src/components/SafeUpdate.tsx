import { AlertTriangle, CircleArrowUp, Copy, History, Sparkles, Undo2 } from "lucide-react";
import { ReactNode, useEffect, useMemo, useState } from "react";
import { api, asApiError, type SafeUpdate as Update, type UpdateLook, type UpdateNotes } from "../lib/api";
import { askAbout } from "../lib/askAbout";
import { answerBlocks } from "../lib/explain";
import { bytes } from "../lib/format";
import { runJob, useRunningJob } from "../lib/jobs";
import { useRemote } from "../lib/remote";
import { askSubject, canGoBack, copySize, firstSkips, KEEP_DAYS, lastOf, reasonOf, updateOutcome, versionName } from "../lib/safeUpdate";
import { copyText } from "../lib/termClipboard";
import type { SessionState } from "../store";
import { useStore } from "../store";
import { JobProgress } from "./JobProgress";
import { confirm, Modal, Skeleton } from "./ui";

const when = (at: number) => new Date(at * 1000).toLocaleString([], { dateStyle: "medium", timeStyle: "short" });

/** How an update ended, in one line. */
export function UpdateStage({ u }: { u: Update }) {
  switch (u.stage) {
    case "running": return <span>Being updated now</span>;
    case "done": return <span>Updated {when(u.at)}</span>;
    case "undone": return u.events.some((e) => e.phase === "ok") ? <span>The old version is back</span> : <span>The new version failed, so the old one is back</span>;
    case "unchanged": return <span>Nothing was updated, and the app runs again</span>;
    case "interrupted": return <span>The update was cut off halfway</span>;
    default: return <span>The app needs your help: it isn't running as it did before</span>;
  }
}

/** The last update: what happened, and going back while its copies are kept. */
function LastUpdate({ u, busy, onBack, onForget, onAsk }: { u: Update; busy: boolean; onBack(): void; onForget(): void; onAsk(): void }) {
  const why = reasonOf(u);
  const failed = u.stage === "stuck" || u.stage === "interrupted" || (u.stage === "undone" && !u.events.some((e) => e.phase === "ok"));
  return (
    <section className={`upd-last ${failed ? "bad" : ""}`}>
      <div className="upd-head">{failed ? <AlertTriangle size={15} /> : <History size={15} />}<b><UpdateStage u={u} /></b></div>
      {(u.from || u.to) && <div className="faint mono">{u.from ?? "?"} → {u.to ?? "?"}</div>}
      {why && <p>{why}</p>}
      {u.log && <details><summary>The last lines the new version wrote</summary><pre className="output mono">{u.log}</pre></details>}
      {canGoBack(u) && <p className="faint">The old version and {bytes(u.bytes)} of copies are kept for {KEEP_DAYS} days.</p>}
      {u.stage !== "running" && (
        <div className="upd-actions">
          {canGoBack(u) && <button className="btn" disabled={busy} onClick={onBack}><Undo2 size={13} /> Go back…</button>}
          {failed && <button className="btn" onClick={onAsk}><Sparkles size={13} /> Ask AI</button>}
          <button className="btn ghost" disabled={busy} onClick={onForget}>{canGoBack(u) ? "Delete the copies…" : "Clear"}</button>
        </div>
      )}
    </section>
  );
}

function Notes({ notes }: { notes: UpdateNotes }) {
  const toast = useStore((s) => s.toast);
  const all = useMemo(() => notes.notes.map((n) => ({ ...n, blocks: answerBlocks(n.text) })), [notes]);
  return (
    <>
      {notes.major && <div className="upd-warn"><AlertTriangle size={14} /><span>This is a new major version: read what changed before you update.</span></div>}
      {notes.breaking.length > 0 && (
        <div className="upd-warn"><AlertTriangle size={14} /><div><b>May need something from you</b><ul>{notes.breaking.map((b) => <li key={b} translate="no">{b}</li>)}</ul></div></div>
      )}
      {all.length === 0 && <p className="faint">{notes.problem ? <>The release notes couldn't be read: {notes.problem}.</> : "No release notes were found for these versions."}</p>}
      {all.map((n, i) => (
        <details key={n.version} open={i === 0 && all.length === 1}>
          <summary><b translate="no">{n.version}</b>{n.date && <span className="faint"> · {n.date}</span>}</summary>
          <div className="upd-note" translate="no">
            {n.blocks.length === 0 && <p className="faint">Nothing is written for this version.</p>}
            {n.blocks.map((b, j): ReactNode => b.kind === "code" ? <pre key={j} className="output mono">{b.text}</pre> : b.kind === "heading" ? <h4 key={j}>{b.text}</h4> : <p key={j} className={b.kind}>{b.text}</p>)}
          </div>
        </details>
      ))}
      {notes.page && (
        <div className="upd-page">
          <span className="faint">Read more:</span> <span className="mono" translate="no">{notes.page}</span>
          <button className="icon-btn" title="Copy the address" aria-label="Copy the address" onClick={() => void copyText(notes.page!).then((ok) => ok && toast({ kind: "success", title: "Address copied" }))}><Copy size={13} /></button>
        </div>
      )}
    </>
  );
}

/**
 * Docker → Update…: download the new version beside the old one, read what changed, then
 * update with a copy of the data. The server watches the new version and undoes it if it fails.
 */
export function SafeUpdate({ s, project, service, outdated, onPlain, onChange, onClose }: {
  s: SessionState; project: string; service: string;
  /** The registry has a newer image, or this wasn't asked yet. */
  outdated: boolean;
  onPlain(): void; onChange(): void; onClose(): void;
}) {
  const sid = s.info.id;
  const key = `update:${sid}:${project}`;
  const job = useRunningJob(key);
  const { data: look, setData: setLook, error, reload } = useRemote(() => api.safeUpdateLook(sid, project, service), [sid, project, service]);
  const past = useRemote(() => api.safeUpdates(sid), [sid]);
  const last = lastOf(past.data, project);
  const [skip, setSkip] = useState<string[]>([]);
  const [notes, setNotes] = useState<UpdateNotes | null>(null);
  const busy = !!job || last?.stage === "running";

  // Started before the connection dropped, or from another window: follow it by looking.
  useEffect(() => {
    if (last?.stage !== "running" || job) return;
    const t = setInterval(() => void past.reload(), 3000);
    return () => { clearInterval(t); onChange(); };
  }, [last?.stage, !!job]);
  useEffect(() => { if (look) setSkip(firstSkips(look.data)); }, [look?.data.map((d) => d.path).join("\n")]);
  const pair = look?.next ? `${look.now.id} ${look.next.id}` : null;
  useEffect(() => {
    setNotes(null);
    if (!look?.next) return;
    let gone = false;
    api.updateNotes(look.image, look.now, look.next).then(
      (n) => !gone && setNotes(n),
      (e) => !gone && setNotes({ page: null, notes: [], breaking: [], major: false, problem: asApiError(e).message }),
    );
    return () => { gone = true; };
  }, [pair]);

  const denied = error?.kind === "PermissionDenied";
  const size = look ? copySize(look, skip) : null;

  async function download() {
    try {
      const l: UpdateLook = await runJob((p) => api.safeUpdateDownload(sid, project, service, p), {
        key, title: `Downloading ${look?.image ?? ""}`, sid, quietHere: true, done: () => "Downloaded",
      });
      setLook(l);
      if (!l.next) useStore.getState().toast({ kind: "info", title: "It already runs the newest image" });
    } catch { /* The job reports the error. */ }
  }
  async function run(what: "forward" | "back", id?: string) {
    try {
      const u = await runJob((p) => (id ? api.safeUpdateBack(sid, id, p) : api.safeUpdate(sid, project, service, skip, p)), {
        key, title: id ? `Putting the old ${service} back` : `Updating ${service}`, sid, quietHere: false, done: (r) => updateOutcome(r, what),
      });
      past.setData((l) => [u, ...(l ?? []).filter((x) => x.id !== u.id)]);
    } catch { /* The job reports the error. */ }
    void past.reload();
    void reload();
    onChange();
  }
  async function back(u: Update) {
    const ok = await confirm({
      title: `Put the old ${u.service} back?`,
      body: <>The app stops, its data goes back to how it was on {when(u.at)}, and the old version starts. <b>Everything saved since then is lost.</b>{u.skipped.length > 0 && <> These weren't copied and stay as they are: <span className="mono">{u.skipped.join(", ")}</span>.</>}</>,
      confirmLabel: "Go back",
      danger: true,
    });
    if (ok) void run("back", u.id);
  }
  async function forget(u: Update) {
    const ok = !canGoBack(u) || await confirm({
      title: "Delete the copies?",
      body: <>Frees {bytes(u.bytes)} on the server. You can't go back to the old version after that.</>,
      confirmLabel: "Delete the copies",
      danger: true,
    });
    if (!ok) return;
    try {
      await api.safeUpdateForget(sid, u.id);
    } catch (e) {
      useStore.getState().toast({ kind: "error", title: "The copies weren't deleted", body: asApiError(e).message });
    }
    void past.reload();
    onChange();
  }

  const plain = !look?.needsExport && outdated && (
    <button className="btn ghost" disabled={busy} title="Compose recreates the container with the newest image; nothing is copied or watched" onClick={() => { onClose(); onPlain(); }}>Update without a copy…</button>
  );
  const main = !look || look.blocked ? null : look.next ? (
    <button className="btn primary" disabled={busy || !size?.fits} onClick={() => void run("forward")}><CircleArrowUp size={13} /> Update safely</button>
  ) : (
    <button className="btn primary" disabled={busy} onClick={() => void download()}>{outdated ? "Download the new version" : "Look for a new version"}</button>
  );
  return (
    <Modal
      wide
      title={`Update ${service}`}
      subtitle="Your data is copied first. If the new version doesn't work, the server puts the old one back by itself."
      onClose={onClose}
      footer={<>{plain}<span style={{ flex: 1 }} /><button className="btn" onClick={onClose}>Close</button>{main}</>}
    >
      <div className="upd">
        {job && <JobProgress job={job} />}
        {job && <p className="faint">You can close this window, or even Orbital: the server finishes the update by itself.</p>}
        {last && !job && <LastUpdate u={last} busy={busy} onBack={() => void back(last)} onForget={() => void forget(last)} onAsk={() => { onClose(); askAbout(sid, askSubject(last)); }} />}
        {error && <div className="alert">{denied ? "Copying an app's data needs root. Turn on sudo for this server in its settings, or update without a copy." : error.message}</div>}
        {!look && !error && <Skeleton rows={6} />}
        {look && <>
          <div className="upd-versions">
            <span className="mono">{look.image}</span>
            <b translate="no">{versionName(look.now) ?? "?"}</b>
            {look.next && <><span aria-hidden>→</span><b className="new" translate="no">{versionName(look.next) ?? "?"}</b></>}
          </div>
          {look.blocked && <div className="upd-warn"><AlertTriangle size={14} /><span>This app can't be updated here: {look.blocked}.</span></div>}
          {look.warnings.map((w) => <div key={w} className="upd-warn"><AlertTriangle size={14} /><span>{w}</span></div>)}
          {!look.next && !look.blocked && <p className="faint">The app keeps running while the new version is downloaded. After that you see what changed, and nothing is updated until you say so.</p>}
          {look.next && <section><h4>What's new</h4>{notes ? <Notes notes={notes} /> : <Skeleton rows={3} />}</section>}
          {look.next && !look.blocked && (
            <section>
              <h4>Copied before the update</h4>
              {look.data.length === 0 && <p className="faint">This app keeps no data outside its container, so there is nothing to copy.</p>}
              {look.data.map((d) => (
                <label key={d.path} className="upd-data">
                  <input type="checkbox" disabled={!!d.problem || busy} checked={!skip.includes(d.path) && !d.problem} onChange={(e) => setSkip(e.target.checked ? skip.filter((p) => p !== d.path) : [...skip, d.path])} />
                  <span>
                    <span className="mono" title={d.path}>{d.label}</span>
                    {d.problem ? <small>Not copied: {d.problem}.</small>
                      : d.sharedWith.length > 0 ? <small>Also used by {d.sharedWith.join(", ")}. Going back would undo what they saved too.</small>
                      : skip.includes(d.path) ? <small>Not copied: if the new version changes it, going back won't undo that.</small> : null}
                  </span>
                  <span className="faint">{d.bytes === null ? "" : bytes(d.bytes)}</span>
                </label>
              ))}
              {look.data.length > 0 && size && <p className={size.fits ? "faint" : "bad"}>{size.fits ? <>{bytes(size.need)} to copy, {bytes(look.free)} free on the server.</> : <>The copies need {bytes(size.need)} and only {bytes(look.free)} is free: free some space, or leave a folder out.</>}</p>}
            </section>
          )}
          {look.next && !look.blocked && <p className="faint">The whole project stops while its data is copied, then the new version is watched for about a minute.</p>}
          {look.next && !look.blocked && look.services.length > 1 && <p className="faint">Updated together: <span className="mono">{look.services.join(", ")}</span></p>}
        </>}
      </div>
    </Modal>
  );
}
