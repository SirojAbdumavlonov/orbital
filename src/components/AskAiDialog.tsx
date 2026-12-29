import { Copy, Loader2, Send, ShieldCheck, Square, SquareTerminal } from "lucide-react";
import { ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { AgentAccessState, AgentLevel, AiProgram, AiSettings, api, asApiError, ExplainAnswer, ExplainPrepared, OnProgress } from "../lib/api";
import { LEVEL_TEXT } from "../lib/agentAccess";
import { ABOUT_SERVER, chatText, firstQuestion, keepWay, lastWay, pickWay, READY, READY_ALL, sentQuestion, useAiPanel, useAskAi, Way, waysFor } from "../lib/askAi";
import { answerBlocks } from "../lib/explain";
import { serverSummary } from "../lib/serverSummary";
import { useSettings } from "../lib/settings";
import { countUse } from "../lib/usageCounts";
import { useStore } from "../store";
import { AI_NAMES, AiSetup } from "./AiSetup";
import { Modal, Skeleton } from "./ui";

function OwnQuestion(p: { question: string; onChange(q: string): void; hint: ReactNode }) {
  return (
    <label className="field">
      <span>Your question</span>
      <textarea className="input ask-question" autoFocus maxLength={3500} value={p.question} placeholder="Why is this server slow today?" onChange={(e) => p.onChange(e.target.value)} />
      <span className="hint">{p.hint}</span>
    </label>
  );
}

const WAYS: [Way, string][] = [["program", "Your AI program"], ["chat", "Any chat"], ["key", "API key or own model"]];

/**
 * "Ask AI", three ways: open the AI program the user already has beside the page,
 * copy a cleaned text for any chat, or send it with an API key (or to a model of
 * their own). Nothing leaves before the button is pressed, and nothing in an
 * answer is run.
 */
export function AskAiDialog() {
  const { subject, close } = useAskAi();
  const toast = useStore((s) => s.toast);
  const language = useSettings((s) => s.language);
  const running = useAiPanel((s) => s.run);
  const [way, setWay] = useState<Way | null>(null);
  const [programs, setPrograms] = useState<AiProgram[]>([]);
  const [program, setProgram] = useState<AiProgram | null>(null);
  const [access, setAccess] = useState<AgentAccessState | null>(null);
  const [level, setLevel] = useState<Exclude<AgentLevel, "off">>("look");
  const [question, setQuestion] = useState("");
  const [opening, setOpening] = useState(false);
  const [ai, setAi] = useState<AiSettings | null | undefined>(undefined);
  const [prepared, setPrepared] = useState<ExplainPrepared | null>(null);
  const [text, setText] = useState("");
  const [answer, setAnswer] = useState<ExplainAnswer | null>(null);
  const [asking, setAsking] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const listener = useRef<(OnProgress & { jobId?: number }) | null>(null);

  useEffect(() => {
    if (!subject) return;
    let gone = false;
    setWay(null); setPrepared(null); setAnswer(null); setError(null); setText("");
    setQuestion(firstQuestion(subject, language));
    const fail = (e: unknown) => !gone && setError(asApiError(e).message);
    api.agentAccessState().then((s) => !gone && setAccess(s)).catch(() => {});
    api.aiPrograms().catch(() => [] as AiProgram[]).then((found) => {
      if (gone) return;
      setPrograms(found);
      setProgram(found[0] ?? null);
      setWay(pickWay(lastWay(), { program: found.length > 0 && (!!subject.server || !subject.explain) && waysFor(subject).includes("program"), chat: waysFor(subject).includes("chat") }));
    });
    if (subject.explain) {
      api.aiSettings().then((s) => !gone && setAi(s)).catch(fail);
      api.explainPreview(subject.explain).then((p) => { if (!gone) { setPrepared(p); setText(p.text); } }).catch(fail);
    }
    // A question of your own: a chat can't look at the server, so it gets a summary.
    const own = !subject.explain && subject.server;
    const s = own ? Object.values(useStore.getState().sessions).find((x) => x.profile.id === own.profileId && !x.lost) : undefined;
    if (own && !s) setError("Connect to this server first, so that Orbital can describe it for a chat.");
    if (own && s) {
      serverSummary(s.info.id, { systemd: s.info.hasSystemd, docker: !!s.info.dockerVersion })
        .then((log) => api.explainPreview({ kind: "server", name: own.name, facts: [], log }))
        .then((p) => { if (!gone) { setPrepared({ ...p, instructions: ABOUT_SERVER }); setText(p.text); } }).catch(fail);
    }
    // Closing the window stops a question that's still waiting for its answer.
    return () => { gone = true; stop(); };
  }, [subject]);
  const blocks = useMemo(() => (answer ? answerBlocks(answer.answer) : []), [answer]);
  if (!subject) return null;

  function stop() {
    const id = listener.current?.jobId;
    listener.current = null;
    if (id !== undefined) void api.cancelJob(id).catch(() => {});
    setAsking(false);
  }

  function choose(w: Way) {
    setWay(w);
    keepWay(w);
    setError(null);
  }

  const server = subject.server;
  const profiles = useStore.getState().profiles;
  /** Servers opened to agents earlier, which turning the access back on opens again. */
  const again = server && access && !access.enabled
    ? profiles.filter((p) => p.id !== server.profileId && (access.levels[p.id] ?? "off") !== "off").map((p) => p.name) : [];
  /** Asking about all of them: the ones open to agents. */
  const all = !server && !subject.explain;
  const open = all && access ? profiles.filter((p) => (access.levels[p.id] ?? "off") !== "off").map((p) => p.name) : [];
  const canAsk = !!server || open.length > 0;
  const allowed = server && access?.enabled ? access.levels[server.profileId] ?? "off" : "off";

  async function openProgram() {
    if (!program || !canAsk || opening) return;
    setOpening(true);
    setError(null);
    try {
      if (server && allowed === "off") {
        // Pressing the button is the yes: the text above it says what it lets the program do.
        await api.setAgentLevel(server.profileId, level);
      }
      const st = await api.agentAccessState();
      if (!st.enabled || !st.running) {
        const now = await api.setAgentAccess(true);
        if (!now.running) throw new Error(now.error ?? "Orbital couldn't open its connection for AI agents.");
      }
      keepWay("program");
      useAiPanel.getState().start({ program, server: server?.name ?? "All servers", question: sentQuestion(subject!, question) });
      close();
    } catch (e) {
      setError(e instanceof Error ? e.message : asApiError(e).message);
    } finally {
      setOpening(false);
    }
  }

  async function ask() {
    const mine: OnProgress & { jobId?: number } = () => {};
    listener.current = mine;
    setAsking(true);
    setError(null);
    try {
      const a = await api.explain(text, mine);
      if (listener.current === mine) setAnswer(a);
    } catch (e) {
      if (listener.current === mine) setError(asApiError(e).message);
    } finally {
      if (listener.current === mine) {
        listener.current = null;
        setAsking(false);
      }
    }
  }

  const copy = (t: string, what: string) =>
    navigator.clipboard.writeText(t).then(
      () => { toast({ kind: "success", title: `${what} copied` }); return true; },
      () => { setError("Orbital couldn't use the clipboard. Select the text and copy it yourself."); return false; },
    );
  async function copyForChat() {
    if (!prepared || !(await copy(chatText(subject!.explain ? prepared.instructions : `${question.trim()}\n\n${prepared.instructions}`, text), "Text"))) return;
    countUse("features", "ai_copy");
    keepWay("chat");
    close();
  }
  const who = ai ? AI_NAMES[ai.provider] : "";
  const local = ai?.provider === "local";
  const setup = way === "key" && ai === null;

  const review = !prepared ? (!error && <Skeleton rows={7} />) : (
    <>
      <div className="explain-safe">
        <ShieldCheck size={16} />
        <p>
          {prepared.hidden ? <><b>{prepared.hidden} private-looking {prepared.hidden === 1 ? "value is" : "values are"} hidden</b>: </> : "Nothing private-looking was found. Orbital looks for "}
          passwords, keys, email addresses and public IP addresses. It can miss some, and names, domains and file paths stay, so <b>read this before you send it</b>. You can delete anything you don't want to share.
        </p>
      </div>
      <label className="field">
        <span>{way === "chat" ? <>Paste this in ChatGPT, Claude, Gemini or any other chat</> : local ? <>This goes to your own model at {ai?.address}</> : <>This goes to {who}</>}</span>
        <textarea className="input mono explain-text" spellCheck={false} value={text} disabled={asking} onChange={(e) => setText(e.target.value)} />
        <span className="hint">
          {prepared.linesLeftOut > 0 && `${prepared.linesLeftOut.toLocaleString()} older ${prepared.linesLeftOut === 1 ? "line is" : "lines are"} left out. `}
          {way === "key" && "If you change it, Orbital hides private-looking values again before sending."}
        </span>
      </label>
      <details className="explain-sent">
        <summary>{way === "chat" ? "The instructions copied with it" : "The instructions sent with it"}</summary>
        <pre className="output">{prepared.instructions}</pre>
      </details>
      {asking && <div className="explain-asking" role="status"><Loader2 size={15} className="spin" /> {local ? "Your model is looking at it. The first answer takes longer, while the model loads." : <>{who} is looking at it. This can take up to a minute or so.</>}</div>}
    </>
  );

  return (
    <Modal
      wide
      keepOnOutsideClick
      title={answer ? "What's going on" : "Ask AI"}
      subtitle={<span className="mono">{subject.explain?.name ?? server?.name ?? "All servers"}</span>}
      onClose={close}
      footer={answer ? (
        <>
          <button className="btn left" onClick={() => setAnswer(null)}>Back</button>
          <button className="btn" onClick={() => void copy(answer.answer, "Answer")}><Copy size={13} /> Copy answer</button>
          <button className="btn primary" onClick={close}>Done</button>
        </>
      ) : setup ? undefined : (
        <>
          {way === "key" && ai && <span className="faint left">{who} · {ai.model}</span>}
          <button className="btn" onClick={close}>Cancel</button>
          {way === "program" && <button className="btn primary" disabled={!program || !canAsk || !access || !question.trim() || opening} onClick={() => void openProgram()}><SquareTerminal size={13} /> {program ? `Open ${program.name}` : "Open"}</button>}
          {way === "chat" && <button className="btn primary" disabled={!prepared || !text.trim() || (!subject.explain && !question.trim())} onClick={() => void copyForChat()}><Copy size={13} /> Copy for AI</button>}
          {way === "key" && (asking
            ? <button className="btn" onClick={stop}><Square size={12} /> Stop</button>
            : <button className="btn primary" disabled={!ai || !prepared || !text.trim()} onClick={() => void ask()}><Send size={13} /> Send{who && !local ? ` to ${who}` : ""}</button>)}
        </>
      )}
    >
      {!answer && waysFor(subject).length > 1 && way && (
        <div className="segmented ask-ways" role="group" aria-label="How to ask">
          {WAYS.filter(([id]) => waysFor(subject).includes(id)).map(([id, label]) => <button key={id} className={way === id ? "on" : ""} aria-pressed={way === id} disabled={asking || opening} onClick={() => choose(id)}>{label}</button>)}
        </div>
      )}
      {error && <div className="alert" role="alert">{error}</div>}
      {answer ? (
        <>
          <div className="explain-answer">
            {blocks.map((b, i) => b.kind === "code" ? (
              <div key={i} className="explain-code">
                <pre className="output">{b.text}</pre>
                <button className="icon-btn" aria-label="Copy this command" title="Copy" onClick={() => void copy(b.text, "Command")}><Copy size={13} /></button>
              </div>
            ) : b.kind === "heading" ? <h4 key={i}>{b.text}</h4> : <p key={i} className={b.kind === "item" ? "item" : ""}>{b.text}</p>)}
          </div>
          {answer.cutShort && <p className="note">The answer stopped before it was finished. Send fewer lines for a shorter one.</p>}
          <p className="note">This is AI-generated and can be wrong. Orbital doesn't run anything in it: check each command before you run it yourself.</p>
          <details className="explain-sent">
            <summary>{local ? "What your model got" : <>What was sent to {who}</>} ({answer.model})</summary>
            <pre className="output">{answer.sent}</pre>
          </details>
        </>
      ) : !way ? <Skeleton rows={7} />
        : way === "chat" ? <>{!subject.explain && <OwnQuestion question={question} onChange={setQuestion} hint="Copied together with the summary below." />}{review}</>
        : way === "key" ? (ai === undefined ? (!error && <Skeleton rows={7} />) : ai === null ? <AiSetup onSaved={setAi} onCancel={close} /> : review)
        : !server && !all ? <p className="note">An AI program can only look at a server that is open over SSH. Use Any chat for this one.</p>
        : !program ? (
          <div className="ask-none">
            <p>Orbital can open Claude Code, Codex or Gemini CLI beside the page, already connected to Orbital. It uses the account you signed in to there, so Orbital needs no API key.</p>
            <p>None of them was found on this computer. Install one, sign in to it once in a terminal, then come back here.</p>
          </div>
        ) : all && access && !open.length ? (
          <div className="ask-none">
            <p>None of your servers is open to AI programs yet.</p>
            <p>Open a server and use Ask AI there, or choose the servers in Settings, AI agents. Then come back here to ask about all of them at once.</p>
          </div>
        ) : (
          <>
            {programs.length > 1 && (
              <div className="segmented ask-programs" role="group" aria-label="AI program">
                {programs.map((p) => <button key={p.id} className={program.id === p.id ? "on" : ""} aria-pressed={program.id === p.id} onClick={() => setProgram(p)}>{p.name}</button>)}
              </div>
            )}
            {!subject.explain && (
              <div className="ask-ready" role="group" aria-label="Ready questions">
                {(all ? READY_ALL : READY).map((r) => <button key={r.label} className={`chip ${question === r.text ? "on" : ""}`} onClick={() => setQuestion(r.text)}>{r.label}</button>)}
              </div>
            )}
            <OwnQuestion question={question} onChange={setQuestion} hint={<>{program.name} opens on the right with this question, using your own account there. No API key.</>} />
            {all && <p className="note">{program.name} can look at the servers that are open to it: <b>{open.join(", ")}</b>. It connects to them through Orbital when it needs to.{!access?.enabled && " This turns AI agent access back on."}</p>}
            {server && access && (allowed === "off" ? (
              <div className="ask-allow">
                <p><b>{program.name} can't use {server.name} yet.</b> Opening it lets AI programs connected to Orbital read this server's state, logs and web server configs. What they read goes to the company behind the program. Likely secrets are hidden first, but Orbital can miss some.</p>
                <div className="segmented" role="group" aria-label="What it may do">
                  {(["look", "propose"] as const).map((l) => <button key={l} className={level === l ? "on" : ""} aria-pressed={level === l} onClick={() => setLevel(l)}>{LEVEL_TEXT[l]}</button>)}
                </div>
                {again.length > 0 && <p>This turns AI agent access back on, also for servers you opened to it before: <b>{again.join(", ")}</b>.</p>}
                <p className="faint">Each change it proposes waits for your Approve. You can take this back in Settings, AI agents.</p>
              </div>
            ) : <p className="note">{allowed === "propose" ? "It may look at this server and propose changes. Each one waits for your Approve." : "It may only look at this server. You can change that in Settings, AI agents."}</p>)}
            {running && <p className="note">This ends the conversation that is open on the right.</p>}
          </>
        )}
    </Modal>
  );
}
