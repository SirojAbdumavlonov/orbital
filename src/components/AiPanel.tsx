import { FitAddon } from "@xterm/addon-fit";
import { WebLinksAddon } from "@xterm/addon-web-links";
import { Terminal } from "@xterm/xterm";
import { Bot, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { tr } from "../i18n/translate";
import { api, asApiError } from "../lib/api";
import { AiRun, useAiPanel } from "../lib/askAi";
import { codeFont, useAccentColor, useResolvedTheme, useSettings, useTermBase } from "../lib/settings";
import { copyText, handleAltArrow, handleClipboardKey } from "../lib/termClipboard";
import { APP_TERM_BG, termColors } from "../lib/termThemes";
import { keySender } from "../lib/typeahead";
import { confirm } from "./ui";

const WIDTH = "orbital.aiPanelWidth";
const fitWidth = (w: number) => Math.round(Math.min(Math.max(w, 340), Math.max(340, window.innerWidth - 740)));
const savedWidth = () => { try { return Number(localStorage.getItem(WIDTH)) || 480; } catch { return 480; } };

/** Claude Code asks about its folder before the first question; said for the first few conversations. */
const FOLDER = "orbital.aiFolderNote";
function folderNote(program: string) {
  if (program !== "claude-code") return false;
  try {
    const shown = Number(localStorage.getItem(FOLDER)) || 0;
    if (shown < 3) localStorage.setItem(FOLDER, String(shown + 1));
    return shown < 3;
  } catch { return true; }
}

/** The user's own AI program in a terminal at the right edge, beside whatever page is open. */
export function AiPanel() {
  const run = useAiPanel((x) => x.run);
  const [width, setWidth] = useState(() => fitWidth(savedWidth()));

  function drag(e: React.PointerEvent<HTMLDivElement>) {
    e.preventDefault();
    const from = e.clientX + width;
    const el = e.currentTarget;
    el.setPointerCapture(e.pointerId);
    document.body.classList.add("resizing");
    const move = (m: PointerEvent) => setWidth(fitWidth(from - m.clientX));
    const up = (m: PointerEvent) => {
      el.removeEventListener("pointermove", move);
      document.body.classList.remove("resizing");
      try { localStorage.setItem(WIDTH, String(fitWidth(from - m.clientX))); } catch { /* not remembered */ }
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("lostpointercapture", (ev) => up(ev as PointerEvent), { once: true });
  }

  if (!run) return null;
  return (
    <aside className="ai-panel" style={{ width }} aria-label="AI program">
      <div className="ai-panel-edge" onPointerDown={drag} />
      <Conversation key={run.id} run={run} />
    </aside>
  );
}

function Conversation({ run }: { run: AiRun }) {
  const host = useRef<HTMLDivElement>(null);
  const term = useRef<Terminal>(undefined);
  const [ended, setEnded] = useState(false);
  const [folder] = useState(() => folderNote(run.program.id));
  const theme = useResolvedTheme();
  const accent = useAccentColor();
  const fontSize = useSettings((x) => x.terminalFontSize);
  const scheme = useSettings((x) => x.terminalTheme);
  const text = useSettings((x) => x.terminalText);
  const background = useSettings((x) => x.terminalBackground);
  const darkStyle = useTermBase();
  const font = useSettings((x) => x.codeFont);
  const colors = () => ({ ...termColors(scheme, theme, text, background === "app" ? APP_TERM_BG[darkStyle] : undefined), cursor: accent, selectionBackground: `${accent}40` });

  useEffect(() => {
    const t = term.current;
    if (!t) return;
    t.options.theme = colors();
    t.options.fontSize = fontSize;
    t.options.fontFamily = codeFont(font);
  }, [theme, accent, fontSize, scheme, text, background, darkStyle, font]);

  useEffect(() => {
    let gone = false;
    let tid: string | undefined;
    const t = new Terminal({ fontFamily: codeFont(), fontSize, lineHeight: 1.2, scrollback: 5000, theme: colors(), macOptionIsMeta: true, allowProposedApi: true });
    const fit = new FitAddon();
    t.loadAddon(fit);
    t.loadAddon(new WebLinksAddon());
    t.open(host.current!);
    term.current = t;
    const refit = () => { if (!gone && host.current?.offsetWidth) try { fit.fit(); } catch { /* hidden */ } };
    refit();
    const send = keySender((d) => (tid ? api.terminalWrite(tid, d) : Promise.resolve()));
    const input = t.onData((d) => send(d));
    t.attachCustomKeyEventHandler((e) => !handleClipboardKey(t, e) && !handleAltArrow(t, e));
    const select = t.onSelectionChange(() => {
      const picked = t.getSelection();
      if (picked && useSettings.getState().terminalCopyOnSelect) void copyText(picked);
    });
    const resize = t.onResize(({ cols, rows }) => { if (tid) void api.terminalResize(tid, cols, rows).catch(() => {}); });
    let timer = 0;
    const ro = new ResizeObserver(() => { clearTimeout(timer); timer = window.setTimeout(refit, 80); });
    ro.observe(host.current!);
    api.openAiProgram(run.program.id, run.question, t.cols, t.rows, (m) => {
      if (gone) return;
      if (m.type === "data") t.write(Uint8Array.from(atob(m.data), (c) => c.charCodeAt(0)));
      else if (m.type === "exit") {
        setEnded(true);
        t.write(`\r\n\x1b[?25l\x1b[2m[${tr("The conversation ended")}]\x1b[0m\r\n`);
      }
    }).then((id) => {
      if (gone) return void api.terminalClose(id).catch(() => {});
      tid = id;
      // The size may have changed while it started.
      void api.terminalResize(id, t.cols, t.rows).catch(() => {});
      t.focus();
    }, (e) => {
      if (gone) return;
      setEnded(true);
      t.write(`\x1b[31m${asApiError(e).message}\x1b[0m\r\n`);
    });
    return () => {
      gone = true;
      clearTimeout(timer);
      ro.disconnect();
      for (const x of [input, select, resize]) x.dispose();
      if (tid) void api.terminalClose(tid).catch(() => {});
      t.dispose();
    };
  }, []);

  async function close() {
    if (!ended && !(await confirm({ title: "End this conversation?", body: `${run.program.name} stops. A change that waits for your approval isn't made.`, confirmLabel: "End it" }))) return;
    useAiPanel.getState().close();
  }

  return (
    <>
      <div className="ai-panel-head">
        <Bot size={15} />
        <div><strong>{run.program.name}</strong>{run.server && <small>{run.server}</small>}</div>
        <button className="icon-btn" aria-label="Close the AI panel" title="Close" onClick={() => void close()}><X size={14} /></button>
      </div>
      {folder && <p className="ai-panel-note top">If it asks whether to trust this folder, choose Yes with the ↓ key and Enter. It is an empty folder that Orbital made for it.</p>}
      <div className="ai-panel-term" ref={host} />
      <p className="ai-panel-note">It reads your server through Orbital. Every change waits for your Approve.</p>
    </>
  );
}
