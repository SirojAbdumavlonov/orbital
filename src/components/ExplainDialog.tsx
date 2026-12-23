import { Copy, Loader2, Send, ShieldCheck, Square } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { AiSettings, api, asApiError, ExplainAnswer, ExplainPrepared, OnProgress } from "../lib/api";
import { answerBlocks, useExplain } from "../lib/explain";
import { useStore } from "../store";
import { AI_NAMES, AiSetup } from "./AiSetup";
import { Modal, Skeleton } from "./ui";

/**
 * "Explain this": set up once, read (and shorten) exactly what will be sent,
 * then read the answer. Nothing is sent before Send, and nothing in the
 * answer is run.
 */
export function ExplainDialog() {
  const { subject, close } = useExplain();
  const toast = useStore((s) => s.toast);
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
    setPrepared(null); setAnswer(null); setError(null); setText("");
    const fail = (e: unknown) => !gone && setError(asApiError(e).message);
    api.aiSettings().then((s) => !gone && setAi(s)).catch(fail);
    api.explainPreview(subject).then((p) => { if (!gone) { setPrepared(p); setText(p.text); } }).catch(fail);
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

  const copy = (t: string, what: string) => {
    void navigator.clipboard?.writeText(t).then(() => toast({ kind: "success", title: `${what} copied` })).catch(() => {});
  };
  const who = ai ? AI_NAMES[ai.provider] : "";
  const local = ai?.provider === "local";

  if (ai === null) {
    return (
      <Modal title="Set up AI explanations" subtitle="You need to do this once. Nothing about your servers is sent yet." onClose={close} keepOnOutsideClick>
        <AiSetup onSaved={setAi} onCancel={close} />
      </Modal>
    );
  }

  return (
    <Modal
      wide
      keepOnOutsideClick
      title={answer ? "What's going on" : "Explain this"}
      subtitle={<span className="mono">{subject.name}</span>}
      onClose={close}
      footer={answer ? (
        <>
          <button className="btn left" onClick={() => setAnswer(null)}>Back</button>
          <button className="btn" onClick={() => copy(answer.answer, "Answer")}><Copy size={13} /> Copy answer</button>
          <button className="btn primary" onClick={close}>Done</button>
        </>
      ) : (
        <>
          {ai && <span className="faint left">{who} · {ai.model}</span>}
          <button className="btn" onClick={close}>Cancel</button>
          {asking
            ? <button className="btn" onClick={stop}><Square size={12} /> Stop</button>
            : <button className="btn primary" disabled={!ai || !prepared || !text.trim()} onClick={() => void ask()}><Send size={13} /> Send{who && !local ? ` to ${who}` : ""}</button>}
        </>
      )}
    >
      {error && <div className="alert" role="alert">{error}</div>}
      {answer ? (
        <>
          <div className="explain-answer">
            {blocks.map((b, i) => b.kind === "code" ? (
              <div key={i} className="explain-code">
                <pre className="output">{b.text}</pre>
                <button className="icon-btn" aria-label="Copy this command" title="Copy" onClick={() => copy(b.text, "Command")}><Copy size={13} /></button>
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
      ) : !prepared || ai === undefined ? (!error && <Skeleton rows={7} />) : (
        <>
          <div className="explain-safe">
            <ShieldCheck size={16} />
            <p>
              {prepared.hidden ? <><b>{prepared.hidden} private-looking {prepared.hidden === 1 ? "value is" : "values are"} hidden</b>: </> : "Nothing private-looking was found. Orbital looks for "}
              passwords, keys, email addresses and public IP addresses. It can miss some, and names, domains and file paths stay, so <b>read this before you send it</b>. You can delete anything you don't want to share.
            </p>
          </div>
          <label className="field">
            <span>{local ? <>This goes to your own model at {ai?.address}</> : <>This goes to {who}</>}</span>
            <textarea className="input mono explain-text" spellCheck={false} value={text} disabled={asking} onChange={(e) => setText(e.target.value)} />
            <span className="hint">
              {prepared.linesLeftOut > 0 && `${prepared.linesLeftOut.toLocaleString()} older ${prepared.linesLeftOut === 1 ? "line is" : "lines are"} left out. `}
              If you change it, Orbital hides private-looking values again before sending.
            </span>
          </label>
          <details className="explain-sent">
            <summary>The instructions sent with it</summary>
            <pre className="output">{prepared.instructions}</pre>
          </details>
          {asking && <div className="explain-asking" role="status"><Loader2 size={15} className="spin" /> {local ? "Your model is looking at it. The first answer takes longer, while the model loads." : <>{who} is looking at it. This can take up to a minute or so.</>}</div>}
        </>
      )}
    </Modal>
  );
}
