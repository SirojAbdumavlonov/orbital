import { Component, ErrorInfo, ReactNode, useEffect, useState } from "react";
import { createPortal } from "react-dom";
import { AlertTriangle, MessageSquare, RefreshCw, Send, X } from "lucide-react";
import { api, asApiError } from "../lib/api";
import { crashMessage, errorParts } from "../lib/crash";
import { reportCrash } from "../lib/feedbackDraft";
import { viewId } from "../lib/stats";
import { countUse, PART_OF } from "../lib/usageCounts";
import { useStore } from "../store";

interface Props {
  /** The part's name as users know it, a fixed word of ours: it goes into reports. */
  name: string;
  children: ReactNode;
  /** One more thing to know after a crash (what closed, what was kept). */
  note?: ReactNode;
  /** Where the message goes in the layout; a page by default. */
  wrap?: (message: ReactNode) => ReactNode;
  /** A dialog or floating part: the message is a small card in the corner. */
  layer?: boolean;
  /** Closes a dialog for good instead of only hiding the message. */
  onDismiss?: () => void;
}

/**
 * Keeps a crash inside one part of the window: the rest (other tabs, open
 * terminals, unsaved files) carries on. It offers to try again and to report
 * it; the report opens on the Feedback page and is sent only from there.
 * Leaving a page and coming back also tries again.
 */
export class CrashGuard extends Component<Props, { crash: { error: unknown } | null; hidden: boolean }> {
  state = { crash: null as { error: unknown } | null, hidden: false };

  static getDerivedStateFromError(error: unknown) {
    return { crash: { error }, hidden: false };
  }

  componentDidCatch(error: unknown, info: ErrorInfo) {
    console.error(`${this.props.name} crashed`, error, info.componentStack);
    // For the anonymous statistics: which part, never the error.
    countUse("crashes", PART_OF[this.props.name] ?? (this.props.layer ? "dialog" : viewId(useStore.getState())));
  }

  retry = () => this.setState({ crash: null, hidden: false });

  dismiss = () => {
    if (!this.props.onDismiss) return this.setState({ hidden: true });
    this.props.onDismiss();
    this.retry();
  };

  render() {
    const { crash, hidden } = this.state;
    const { name, children, note, wrap, layer } = this.props;
    if (!crash) return children;
    const message = (
      <div className={`crashed ${layer ? "card" : ""}`} role="alert">
        <div className="crashed-head">
          <AlertTriangle size={layer ? 16 : 22} />
          <b>{name} stopped working</b>
          {layer && <button className="icon-btn" aria-label="Close this message" onClick={this.dismiss}><X size={14} /></button>}
        </div>
        <p>The rest of Orbital still works, and your servers stay connected. {note}</p>
        <div className="crashed-actions">
          <button className="btn primary" onClick={this.retry}><RefreshCw size={13} /> Try again</button>
          {name !== "Feedback" && (
            <button className="btn" title="Opens the Feedback page with a short report. You can read and change it; nothing is sent until you click Send." onClick={() => reportCrash(name, crash.error)}>
              <MessageSquare size={13} /> Report it
            </button>
          )}
        </div>
        <SendCrashReport page={name} error={crash.error} />
        <CrashDetails error={crash.error} />
      </div>
    );
    if (layer) return hidden ? null : createPortal(message, document.body);
    return wrap ? wrap(message) : <div className="view">{message}</div>;
  }
}

/** The whole error, for the person at this computer; a report leaves out anything that could be private. */
function CrashDetails({ error }: { error: unknown }) {
  const { name, message, stack } = errorParts(error);
  const text = stack.includes(message) && message ? stack : `${name}: ${message}${stack ? `\n${stack}` : ""}`;
  return (
    <details>
      <summary>Details (stay on this computer)</summary>
      <pre className="output">{text.slice(0, 6000)}</pre>
    </details>
  );
}

/**
 * The last resort, around the whole app: something outside every other guard
 * failed. Starting the interface over in place would open saved servers a
 * second time, so this offers a clean reload and says what that costs.
 */
export class AppCrashGuard extends Component<{ children: ReactNode }, { crash: { error: unknown } | null }> {
  state = { crash: null as { error: unknown } | null };

  static getDerivedStateFromError(error: unknown) {
    return { crash: { error } };
  }

  componentDidCatch(error: unknown, info: ErrorInfo) {
    console.error("Orbital's window crashed", error, info.componentStack);
  }

  render() {
    if (!this.state.crash) return this.props.children;
    return (
      <div className="crashed-app" data-tauri-drag-region>
        <div className="crashed" role="alert">
          <div className="crashed-head"><AlertTriangle size={22} /><b>This window stopped working</b></div>
          <p>Reloading starts it fresh. Terminals open in this window close, and edits you haven't saved are lost. Your saved servers and passwords aren't affected.</p>
          <div className="crashed-actions">
            <button className="btn primary" onClick={() => window.location.reload()}><RefreshCw size={13} /> Reload this window</button>
          </div>
          <SendCrashReport page="Orbital window" error={this.state.crash.error} />
          <CrashDetails error={this.state.crash.error} />
        </div>
      </div>
    );
  }
}

/**
 * Sends the short crash report to the feedback server, only when the user clicks Send and
 * after showing exactly what goes (the report text and the note they type). No contact
 * details, no stack, no message that could carry data: see `crashMessage`.
 */
function SendCrashReport({ page, error }: { page: string; error: unknown }) {
  const [available, setAvailable] = useState(false);
  const [open, setOpen] = useState(false);
  const [note, setNote] = useState("");
  const [state, setState] = useState<"idle" | "sending" | "sent">("idle");
  const [problem, setProblem] = useState<string | null>(null);
  useEffect(() => { api.feedbackAvailable().then(setAvailable).catch(() => setAvailable(false)); }, []);
  if (!available) return null;
  if (state === "sent") return <p className="faint">Report sent. Thank you.</p>;
  if (!open) return <div className="crashed-actions"><button className="btn" onClick={() => setOpen(true)}><Send size={13} /> Send a report</button></div>;
  const message = crashMessage(page, error, note);
  const send = async () => {
    setState("sending");
    setProblem(null);
    try {
      await api.sendFeedback({ kind: "problem", about: `Crash: ${page}`, message, contact: "" });
      setState("sent");
    } catch (e) {
      setProblem(asApiError(e).message);
      setState("idle");
    }
  };
  return (
    <div className="crash-send">
      <label>What were you doing? (optional)
        <textarea className="input" rows={2} maxLength={500} value={note} onChange={(e) => setNote(e.target.value)} />
      </label>
      <p className="faint">This is everything that will be sent, with Orbital's version and your system. No server names, addresses or files.</p>
      <pre className="output">{message}</pre>
      {problem && <p className="error">{problem}</p>}
      <div className="crashed-actions">
        <button className="btn primary" disabled={state === "sending"} onClick={send}><Send size={13} /> {state === "sending" ? "Sending…" : "Send"}</button>
        <button className="btn" onClick={() => setOpen(false)}>Cancel</button>
      </div>
    </div>
  );
}
