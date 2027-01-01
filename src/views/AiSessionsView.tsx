import { Play, RefreshCw, Square, SquareTerminal } from "lucide-react";
import { useEffect, useState } from "react";
import { Animated, confirm, Skeleton } from "../components/ui";
import { ServerAi, AiSession, AiState, api, asApiError } from "../lib/api";
import { openAiSession, tookLook, useAiSessions } from "../lib/aiSessions";
import { relativeTime } from "../lib/format";
import { runJob } from "../lib/jobs";
import { useKept } from "../lib/kept";
import { useVisibleInterval } from "../lib/polling";
import { useRemote } from "../lib/remote";
import { SessionState, useStore } from "../store";

// AI sessions: start Claude Code, Codex or another AI program on the server
// inside tmux, so it goes on after Orbital disconnects, and see which of them
// work, wait for an answer or are done. Orbital holds no key for any of them:
// each program signs in by itself, in its own terminal.

const STATE: Record<AiState, { label: string; tone: string }> = {
  working: { label: "Working", tone: "ok" },
  waiting: { label: "Waiting for your answer", tone: "warn" },
  ready: { label: "Finished, ready for more", tone: "" },
  ended: { label: "Ended", tone: "" },
};
/** Those that need you come first. */
const ORDER: AiState[] = ["waiting", "ready", "working", "ended"];

export function AiSessionsView({ s }: { s: SessionState }) {
  const sid = s.info.id;
  const list = useAiSessions((x) => x.servers[sid]?.list);
  const setup = useRemote(() => api.aiSetup(sid), [sid]);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const look = async () => {
    setLoading(true);
    try {
      tookLook(sid, await api.aiSessions(sid));
      setError(null);
    } catch (e) {
      setError(asApiError(e).message);
    } finally {
      setLoading(false);
    }
  };
  useEffect(() => { void look(); }, [sid]);
  useVisibleInterval(() => void look(), 4000, !!list?.some((a) => a.state !== "ended"), [sid]);
  const sorted = [...(list ?? [])].sort((a, b) => ORDER.indexOf(a.state) - ORDER.indexOf(b.state) || (b.created ?? 0) - (a.created ?? 0));
  const refresh = () => { void look(); void setup.reload(); };

  return (
    <div className="view">
      <div className="toolbar view-toolbar">
        <span className="faint">Runs as {s.profile.username} on {s.profile.name}, in tmux.</span>
        <span className="spacer" />
        <button className="icon-btn" aria-label="Refresh" title="Refresh" onClick={refresh}><RefreshCw size={14} className={loading || setup.loading ? "spin" : ""} /></button>
      </div>
      <div className="scroll">
        <div className="ai-sessions">
          {(error ?? setup.error) && <div className="alert">{error ?? setup.error?.message}</div>}
          {!setup.data && !setup.error && <Skeleton rows={3} />}
          {setup.data && !setup.data.tmux && <NeedsTmux s={s} done={refresh} />}
          {setup.data?.tmux && <StartForm s={s} programs={setup.data.programs} folders={setup.data.folders} />}
          {list && sorted.length === 0 && setup.data?.tmux && <p className="faint">Nothing is running yet. What you start here, or in any tmux session of {s.profile.username}, shows up in this list.</p>}
          <Animated className="ai-session-list">
            {sorted.map((a) => <SessionCard key={`${a.session}${a.pane}`} sid={sid} a={a} />)}
          </Animated>
        </div>
      </div>
    </div>
  );
}

function NeedsTmux({ s, done }: { s: SessionState; done: () => void }) {
  const [busy, setBusy] = useState(false);
  const install = async () => {
    setBusy(true);
    try {
      await runJob((p) => api.installSoftware(s.info.id, "tmux", false, p), { key: `install:${s.info.id}:tmux`, title: "Installing tmux", sid: s.info.id, done: () => `tmux is installed on ${s.profile.name}` });
      void useStore.getState().detectTools(s.info.id);
      done();
    } catch { /* The job reports the error. */ } finally {
      setBusy(false);
    }
  };
  return (
    <section className="panel">
      <h4>tmux is needed first</h4>
      <p className="faint">tmux is a small program that keeps a terminal running on the server after you disconnect. It comes from the server's own package repositories.</p>
      <button className="btn primary" disabled={busy} onClick={() => void install()}>Install tmux</button>
    </section>
  );
}

function StartForm({ s, programs, folders }: { s: SessionState; programs: ServerAi[]; folders: string[] }) {
  const sid = s.info.id;
  const toast = useStore((x) => x.toast);
  const ready = programs.filter((p) => p.installed);
  const missing = programs.filter((p) => !p.installed);
  const [picked, setPicked] = useKept(`${sid}:ai:program`, "");
  const [folder, setFolder] = useKept(`${sid}:ai:folder`, folders[0] ?? "~");
  const [task, setTask] = useKept(`${sid}:ai:task`, "");
  const [busy, setBusy] = useState(false);
  const program = ready.find((p) => p.id === picked) ?? ready[0];

  const start = async () => {
    if (!program || busy) return;
    setBusy(true);
    try {
      const a = await api.startAiSession(sid, program.id, folder, program.takesTask ? task : "");
      setTask("");
      tookLook(sid, [...(useAiSessions.getState().servers[sid]?.list ?? []), a]);
      openAiSession(sid, a);
    } catch (e) {
      toast({ kind: "error", title: `Couldn't start ${program.name}`, body: asApiError(e).message });
    } finally {
      setBusy(false);
    }
  };
  const install = async (p: ServerAi) => {
    const ok = await confirm({
      title: `Install ${p.name} on ${s.profile.name}?`,
      body: <>This opens a terminal and runs the maker's own install command as {s.profile.username}:<pre className="output">{p.install}</pre>When it's done, come back here and press Refresh. {p.name} signs in with your own account the first time it starts.</>,
      confirmLabel: "Open and run",
    });
    if (ok) useStore.getState().openTerminal(sid, null, false, { kind: "shell" }, p.install);
  };
  const more = missing.length > 0 && (
    <div className="ai-missing">
      <span className="faint">{ready.length ? "Also available:" : "None of these is installed here yet. Pick one:"}</span>
      {missing.map((p) => <button key={p.id} type="button" className="btn" onClick={() => void install(p)}>Install {p.name}</button>)}
    </div>
  );
  if (!program) return <section className="panel"><h4>Start an AI session</h4>{more}</section>;
  return (
    <section className="panel">
      <h4>Start an AI session</h4>
      <form className="ai-start" onSubmit={(e) => { e.preventDefault(); void start(); }}>
        <div className="segmented" role="group" aria-label="Which program">
          {ready.map((p) => <button key={p.id} type="button" className={p.id === program.id ? "on" : ""} aria-pressed={p.id === program.id} onClick={() => setPicked(p.id)}>{p.name}</button>)}
        </div>
        <label className="field">
          <span>Folder it works in</span>
          <input className="input mono" list={`ai-folders-${sid}`} value={folder} onChange={(e) => setFolder(e.target.value)} placeholder="~" spellCheck={false} />
          <datalist id={`ai-folders-${sid}`}>{folders.map((f) => <option key={f} value={f} />)}</datalist>
        </label>
        {program.takesTask && (
          <label className="field">
            <span>First task (optional)</span>
            <textarea className="input" rows={3} value={task} maxLength={8000} onChange={(e) => setTask(e.target.value)} placeholder="Find out why the tests fail and fix it" onKeyDown={(e) => { if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) { e.preventDefault(); void start(); } }} />
          </label>
        )}
        <div className="ai-start-foot">
          <button className="btn primary" disabled={busy}><Play size={13} /> Start {program.name}</button>
          <span className="faint">It runs as {s.profile.username} and can do what that user can. It asks before risky steps, as you set it up.</span>
        </div>
      </form>
      {more}
    </section>
  );
}

function SessionCard({ sid, a }: { sid: string; a: AiSession }) {
  const toast = useStore((x) => x.toast);
  const state = STATE[a.state];
  const stop = async () => {
    const live = a.state !== "ended";
    if (live && !(await confirm({ title: `Stop ${a.name}?`, body: <>It works in <span className="mono">{a.folder}</span>. Files it has already changed stay as they are; what it was doing now is cut off.</>, confirmLabel: "Stop", danger: true }))) return;
    try {
      tookLook(sid, await api.stopAiSession(sid, a.pane, a.session));
    } catch (e) {
      toast({ kind: "error", title: `Couldn't stop ${a.name}`, body: asApiError(e).message });
    }
  };
  return (
    <section className="panel ai-session">
      <div className="ai-session-head">
        <b data-no-i18n>{a.name}</b>
        <span className={`badge ${state.tone}`}>{state.label}</span>
        <span className="spacer" />
        <button className="btn" onClick={() => openAiSession(sid, a)}><SquareTerminal size={13} /> Open terminal</button>
        <button className="btn ghost" onClick={() => void stop()}><Square size={12} /> {a.state === "ended" ? "Close" : "Stop"}</button>
      </div>
      {a.title && <div className="ai-session-title" data-no-i18n>{a.title}</div>}
      <div className="faint"><span className="mono" data-no-i18n>{a.folder}</span>{a.created ? <> · <span>started {relativeTime(a.created)}</span></> : null}{!a.ours && <> · <span>started outside this tab</span></>}</div>
      {a.screen.length > 0 && <pre className="output" data-no-i18n aria-label="Last lines on its screen">{a.screen.slice(-6).join("\n")}</pre>}
    </section>
  );
}
