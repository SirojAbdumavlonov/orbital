import { tr } from "../i18n/translate";
import { openContextMenu } from "../components/ContextMenu";
import { openServerWindow } from "../lib/windows";
import { TermLayoutsMenu } from "../components/TermLayoutsMenu";
import { copySelection, copyText, handleAltArrow, handleClipboardKey, pasteInto, termOs } from "../lib/termClipboard";
import { FitAddon } from "@xterm/addon-fit";
import { WebglAddon } from "@xterm/addon-webgl";
import { WebLinksAddon } from "@xterm/addon-web-links";
import { Terminal } from "@xterm/xterm";
import { AppWindow, Columns2, History, CornerDownLeft, Layers, Maximize2, Minimize2, Plus, Radio, Rows2, ShieldAlert, Sparkles, Square, SquareTerminal, User, Video, X } from "lucide-react";
import { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { confirm } from "../components/ui";
import { runJob } from "../lib/jobs";
import { api, asApiError, TmuxSession, TmuxWindow } from "../lib/api";
import { relativeTime } from "../lib/format";
import { RecentRecordings } from "../components/RecentRecordings";
import { useRemote } from "../lib/remote";
import { searchableTerminal } from "../lib/termFind";
import { APP_TERM_BG, termColors } from "../lib/termThemes";
import { InputHighlighter } from "../lib/inputHighlight";
import { codeFont, useAccentColor, useResolvedTheme, useSettings, useTermBase } from "../lib/settings";
import { SessionState, TermTab, useStore, useStoreKeys } from "../store";
import { LineTracker, suggest } from "../lib/suggest";
import { keySender, Typeahead } from "../lib/typeahead";
import { copiedPreview, parseOsc52 } from "../lib/osc52";
import { complete, pathQuery, type Completion } from "../lib/complete";
import { TermCompletions, type CompletionMenu } from "../components/TermCompletions";
import { OutputHighlighter, type OutColors } from "../lib/outputHighlight";
import { useTerminalScheme } from "../lib/profileScheme";
import { okToCloseTab } from "../lib/closeGuard";
import { dock, Edge, edgeAt, keysOf, Layout, place, previewRect, prune, Rect, setRatio } from "../lib/termLayout";
import { useTermFull } from "../lib/termFull";
import { isShortcut } from "../lib/keymap";
import { KEYS } from "../lib/platform";
import { askAbout } from "../lib/askAbout";
import { openPath, pathLinks } from "../lib/termPaths";
import { CommandMarks, programOf, took, type Ran } from "../lib/commandMarks";
import { TermCommands } from "../components/TermCommands";
import { broadcastFrom, registerTerminal, unregisterTerminal, useBroadcast, useLiveTerminals } from "../lib/broadcast";

/** Until the server's own number is read (`terminal::DEFAULT_TERMINALS`). */
const DEFAULT_TERMINALS = 7;
const fullHint = (limit: number) => `${limit} terminals are open, the most this server's MaxSessions allows here. Close one first.`;

export function TerminalView({ s }: { s: SessionState }) {
  const { openTerminal, closeTerminal, patch, renameTerminal } = useStoreKeys("openTerminal", "closeTerminal", "patch", "renameTerminal");
  const sid = s.info.id;
  const [renaming, setRenaming] = useState<string | null>(null);
  const asRoot = useSettings((x) => x.terminalAsRoot);
  const canRoot = s.info.elevation;
  const user = s.profile.username;
  // Terminals on screen together: the layout (dragged into place), or only the active one.
  const layout = prune(s.termLayout, s.terminals.map((t) => t.key));
  const shown = layout ? keysOf(layout) : s.activeTerminal ? [s.activeTerminal] : [];
  const focus = s.activeTerminal && shown.includes(s.activeTerminal) ? s.activeTerminal : shown[0] ?? null;
  const layoutKey = layout ? JSON.stringify(layout) : "";
  // eslint-disable-next-line react-hooks/exhaustive-deps
  const rects = useMemo(() => place(layout), [layoutKey]);
  const setLayout = (l: Layout | null, active?: string) => patch(sid, { termLayout: l, ...(active ? { activeTerminal: active } : {}) });
  const splitWith = (dir: "row" | "column") => {
    if (!focus) return;
    const edge: Edge = dir === "row" ? "right" : "bottom";
    const other = s.terminals.find((t) => !shown.includes(t.key));
    if (other) return setLayout(dock(layout, other.key, focus, edge), focus);
    // Every terminal is already on screen, or there is only one: open another beside it.
    openTerminal(sid, null);
    const now = useStore.getState().sessions[sid];
    const added = now?.terminals[now.terminals.length - 1];
    if (added) patch(sid, { activeTerminal: focus, termLayout: dock(layout, added.key, focus, edge) });
  };
  const hostRef = useRef<HTMLDivElement>(null);
  const { drag, over, ghostRef, startDrag, justDragged, resizeFrom } = useDockDrag(hostRef, rects, focus, layout, (l, k) => setLayout(l, k));
  // Stable for the panes (they are memoised: a drag re-renders this view, not every terminal).
  const startRef = useRef(startDrag);
  startRef.current = startDrag;
  const headDown = useCallback((e: React.PointerEvent, key: string, title: string) => startRef.current(e, key, title), []);
  const focusPane = useCallback((key: string) => {
    const cur = useStore.getState().sessions[sid];
    if (cur && key !== cur.activeTerminal) useStore.getState().patch(sid, { activeTerminal: key });
  }, [sid]);
  const full = useTermFull((x) => x.on);
  const setFull = useTermFull((x) => x.set);
  const limit = useRemote(() => api.terminalLimit(sid), [sid]).data ?? DEFAULT_TERMINALS;
  // Mosh terminals run beside the connection, so they take none of its places.
  const taken = s.terminals.filter((t) => t.launch?.kind !== "mosh").length;
  const atLimit = taken >= limit;
  const fullTitle = fullHint(limit);
  if (s.terminals.length === 0) {
    return (
      <div className="empty">
        <div>
          <SquareTerminal size={28} />
          <h3>Open a shell on {s.profile.name}</h3>
          <p>Runs over the connection you already have — no extra app or login. Use “Open terminal here” in Files to start in a specific folder.</p>
          <div style={{ display: "flex", gap: 8, justifyContent: "center" }}>
            {canRoot ? (
              <>
                <button className="btn primary" onClick={() => openTerminal(sid, null, asRoot)}><Plus size={14} /> New terminal as {asRoot ? "root" : user}</button>
                <button className="btn" onClick={() => openTerminal(sid, null, !asRoot)}>{asRoot ? <User size={14} /> : <ShieldAlert size={14} />} As {asRoot ? user : "root"}</button>
              </>
            ) : (
              <button className="btn primary" onClick={() => openTerminal(sid, null)}><Plus size={14} /> New terminal</button>
            )}
          </div>
          <div style={{ display: "flex", justifyContent: "center", marginTop: 10 }}><TmuxMenu s={s} label free={limit} /></div>
          {canRoot && <p className="faint" style={{ marginTop: 12, fontSize: 12 }}>This server's settings allow sudo, so terminals can open as root. Change the default in Settings.</p>}
          <RecentRecordings server={s.info.label} />
        </div>
      </div>
    );
  }
  return (
    <div className="term-wrap">
      <div className="term-tabs" data-tauri-drag-region>
        <span className="term-tabs-start">
          <button className="icon-btn" aria-label="New terminal" title={atLimit ? fullTitle : canRoot ? `New terminal as ${asRoot ? "root" : user}` : "New terminal"} disabled={atLimit} onClick={() => openTerminal(sid, null, undefined, undefined, undefined, true)}><Plus size={14} /></button>
          {canRoot && (
            <button className="icon-btn" aria-label={`New terminal as ${asRoot ? user : "root"}`} title={atLimit ? fullTitle : `New terminal as ${asRoot ? user : "root"}`} disabled={atLimit} onClick={() => openTerminal(sid, null, !asRoot, undefined, undefined, true)}>
              {asRoot ? <User size={14} /> : <ShieldAlert size={14} />}
            </button>
          )}
          <TmuxMenu s={s} free={limit - taken} full={fullTitle} />
        </span>
        <div className="term-tab-list" role="tablist" data-tauri-drag-region>
        {s.terminals.map((t) => (
          <div key={t.key} role="tab" aria-selected={t.key === focus} data-term={t.key} className={`term-tab ${t.key === focus ? "on" : shown.includes(t.key) ? "on second" : ""} ${drag?.key === t.key ? "dragging" : ""}`} onPointerDown={(e) => startDrag(e, t.key, t.title)} onClick={() => { if (justDragged()) return; if (shown.includes(t.key)) patch(sid, { activeTerminal: t.key }); else patch(sid, layout && focus ? { activeTerminal: t.key, termLayout: dock(layout, t.key, focus, "center") } : { activeTerminal: t.key, termLayout: null }); }} onContextMenu={(e) => openContextMenu(e, [
            { label: "Open in new window", icon: AppWindow, run: () => void openServerWindow(sid, "terminal", s.profile.name).catch((err) => useStore.getState().toast({ kind: "error", title: "Couldn't open a window", body: asApiError(err).message })) },
            { label: "Rename", icon: User, run: () => setRenaming(t.key) },
          ])} onDoubleClick={() => setRenaming(t.key)} title={`${t.cwd ?? "home"} · double-click to rename · drag onto the terminal to place it`}>
            {t.root ? <span className="root-mark" title="Runs as root">#</span> : <SquareTerminal size={13} />}
            {renaming === t.key ? (
              <input
                className="input"
                autoFocus
                defaultValue={t.title}
                aria-label="Terminal name"
                onFocus={(e) => e.target.select()}
                onClick={(e) => e.stopPropagation()}
                onBlur={(e) => { renameTerminal(sid, t.key, e.target.value); setRenaming(null); }}
                onKeyDown={(e) => {
                  if (e.key === "Enter") e.currentTarget.blur();
                  if (e.key === "Escape") { e.currentTarget.value = t.title; e.currentTarget.blur(); }
                }}
              />
            ) : t.title}
            <button className="icon-btn" style={{ width: 20, height: 20 }} aria-label="Close terminal" onClick={(e) => { e.stopPropagation(); void okToCloseTab("terminal", t.title, t.launch).then((ok) => ok && closeTerminal(sid, t.key)); }}><X size={12} /></button>
          </div>
        ))}
        </div>
        <span className="term-tabs-end">
          {layout ? (
            <button className="icon-btn" aria-label="Show one terminal" title="Show one terminal" onClick={() => setLayout(null)}><Square size={14} /></button>
          ) : (
            <>
              <button className="icon-btn" aria-label="Split side by side" title="Show two terminals side by side (or drag a tab onto the terminal)" onClick={() => splitWith("row")}><Columns2 size={14} /></button>
              <button className="icon-btn" aria-label="Split one above the other" title="Show two terminals, one above the other (or drag a tab onto the terminal)" onClick={() => splitWith("column")}><Rows2 size={14} /></button>
            </>
          )}
          <TermLayoutsMenu s={s} layout={layout} limit={limit} />
          <BroadcastMenu />
          <button className="icon-btn" aria-label={full ? "Leave full screen" : "Full screen"} title={`${full ? "Leave full screen" : "Full screen: only the terminal"} (${KEYS.termFull})`} onClick={() => setFull(!full)}>{full ? <Minimize2 size={14} /> : <Maximize2 size={14} />}</button>
          <button className="icon-btn" aria-label="Terminal recordings" title="Terminal recordings" onClick={() => useStore.getState().setGlobalView("recordings")}><Video size={14} /></button>
        </span>
      </div>
      <div className="term-host" ref={hostRef}>
        {s.terminals.map((t, i) => {
          const same = s.terminals.filter((x) => x.title === t.title).length > 1;
          const on = shown.includes(t.key);
          return (
            <TerminalPane
              key={t.key}
              sid={sid}
              tab={t}
              label={`${s.profile.name} · ${t.title}${same ? ` ${i + 1}` : ""}`}
              visible={s.tab === "terminal" && on}
              rect={layout && on ? rects.panes.get(t.key) : undefined}
              focused={t.key === focus}
              onFocus={focusPane}
              onHeadDown={headDown}
            />
          );
        })}
        {layout && rects.dividers.map((d) => (
          <div
            key={d.path || "root"}
            className={`term-divider ${d.dir}`}
            style={d.dir === "row" ? { left: `${d.x * 100}%`, top: `${d.y * 100}%`, height: `${d.h * 100}%` } : { left: `${d.x * 100}%`, top: `${d.y * 100}%`, width: `${d.w * 100}%` }}
            onPointerDown={(e) => resizeFrom(e, d)}
            role="separator"
            aria-orientation={d.dir === "row" ? "vertical" : "horizontal"}
          />
        ))}
        {drag?.moved && over && (
          <div className="term-drop" style={{ left: `${over.rect.x * 100}%`, top: `${over.rect.y * 100}%`, width: `${over.rect.w * 100}%`, height: `${over.rect.h * 100}%` }} />
        )}
      </div>
      {drag?.moved && <div className="term-ghost mono" ref={ghostRef}>{drag.title}</div>}
    </div>
  );
}

interface DragState { key: string; title: string; moved: boolean }
interface DropTarget { target: string; edge: Edge; rect: Rect }

/**
 * Pointer-driven docking (HTML drag and drop is unreliable in the webview): press a tab or a
 * pane's title bar, drag over a terminal and drop near an edge to put it there, or in the middle
 * to swap. Dividers resize. The drop preview is state; the ghost label follows the pointer directly.
 */
/** How long a pane's size must stay the same before its terminal is refitted. */
const REFIT_MS = 70;
/** Fires when a drag ends: every terminal refits at once. */
export const FIT_NOW = "orbital:term-fit";

export function useDockDrag(
  hostRef: React.RefObject<HTMLDivElement | null>,
  rects: ReturnType<typeof place>,
  focus: string | null,
  layout: Layout | null,
  apply: (l: Layout | null, active?: string) => void,
) {
  const [drag, setDrag] = useState<DragState | null>(null);
  const [over, setOver] = useState<DropTarget | null>(null);
  const ghostRef = useRef<HTMLDivElement>(null);
  const latest = useRef({ rects, focus, layout, apply });
  latest.current = { rects, focus, layout, apply };
  const dragged = useRef(false);

  const targetAt = (key: string, x: number, y: number): DropTarget | null => {
    const host = hostRef.current?.getBoundingClientRect();
    if (!host || !host.width || !host.height) return null;
    const fx = (x - host.left) / host.width;
    const fy = (y - host.top) / host.height;
    if (fx < 0 || fx > 1 || fy < 0 || fy > 1) return null;
    const { rects: r, layout: l, focus: f } = latest.current;
    const panes: [string, Rect][] = l ? [...r.panes.entries()] : f ? [[f, { x: 0, y: 0, w: 1, h: 1 }]] : [];
    for (const [k, rc] of panes) {
      if (k === key || fx < rc.x || fx > rc.x + rc.w || fy < rc.y || fy > rc.y + rc.h) continue;
      const edge = edgeAt((fx - rc.x) / rc.w, (fy - rc.y) / rc.h);
      return { target: k, edge, rect: previewRect(rc, edge) };
    }
    return null;
  };

  const startDrag = (e: React.PointerEvent, key: string, title: string) => {
    if (e.button !== 0 || (e.target as Element).closest("input, button")) return;
    const sx = e.clientX, sy = e.clientY;
    let moved = false;
    const move = (ev: PointerEvent) => {
      if (!moved) {
        if (Math.hypot(ev.clientX - sx, ev.clientY - sy) < 6) return;
        moved = true;
        setDrag({ key, title, moved: true });
      }
      if (ghostRef.current) { ghostRef.current.style.transform = `translate(${ev.clientX + 12}px, ${ev.clientY + 12}px)`; }
      const t = targetAt(key, ev.clientX, ev.clientY);
      setOver((o) => (o && t && o.target === t.target && o.edge === t.edge ? o : t));
    };
    const up = (ev: PointerEvent) => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("pointercancel", up);
      if (!moved) return;
      dragged.current = true;
      setTimeout(() => { dragged.current = false; }, 0);
      const t = ev.type === "pointerup" ? targetAt(key, ev.clientX, ev.clientY) : null;
      setDrag(null);
      setOver(null);
      if (t) {
        const { layout: l, apply: ap } = latest.current;
        ap(dock(l, key, t.target, t.edge), key);
      }
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", up);
  };

  const resizeFrom = (e: React.PointerEvent, d: ReturnType<typeof place>["dividers"][number]) => {
    e.preventDefault();
    const move = (ev: PointerEvent) => {
      const host = hostRef.current?.getBoundingClientRect();
      const { layout: l, apply: ap } = latest.current;
      if (!host || !l) return;
      const ratio = d.dir === "row"
        ? (ev.clientX - host.left - d.box.x * host.width) / (d.box.w * host.width)
        : (ev.clientY - host.top - d.box.y * host.height) / (d.box.h * host.height);
      // One layout change per frame, however fast the pointer reports.
      pending = setRatio(l, d.path, ratio);
      if (!raf) raf = requestAnimationFrame(() => { raf = 0; if (pending) ap(pending); });
    };
    let raf = 0;
    let pending: Layout | null = null;
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("pointercancel", up);
      cancelAnimationFrame(raf);
      if (pending) latest.current.apply(pending);
      requestAnimationFrame(() => requestAnimationFrame(() => window.dispatchEvent(new Event(FIT_NOW))));
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", up);
  };

  return { drag, over, ghostRef, startDrag, justDragged: () => dragged.current, resizeFrom };
}

/** Installs Mosh from the server's own packages, as "+" → Mosh does. */
async function installMosh(sid: string) {
  const name = useStore.getState().sessions[sid]?.profile.name;
  if (!name || !(await confirm({ title: `Install Mosh on ${name}?`, body: "From the server's own package repositories. Mosh also needs UDP ports 60000 to 61000 open in the server's firewall and in your provider's.", confirmLabel: "Install" }))) return;
  try {
    await runJob((p) => api.installSoftware(sid, "mosh", false, p), { key: `install:${sid}:mosh`, title: "Installing Mosh", sid, done: () => `Mosh is installed on ${name}` });
    void useStore.getState().detectTools(sid);
  } catch { /* The job reports the error. */ }
}

/**
 * tmux: sessions on the server (to reattach after a disconnect, or from
 * another computer) and a new named one. A tmux session keeps running when
 * Orbital disconnects.
 */
function TmuxMenu({ s, label, free, full }: { s: SessionState; label?: boolean; free: number; full?: string }) {
  const toast = useStore((x) => x.toast);
  const openTerminal = useStore((x) => x.openTerminal);
  const asRoot = useSettings((x) => x.terminalAsRoot) && s.info.elevation;
  const [open, setOpen] = useState(false);
  const [list, setList] = useState<TmuxSession[] | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [name, setName] = useState("");
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    setList(null);
    setErr(null);
    api.tmuxSessions(s.info.id, asRoot).then(setList, (e) => setErr(asApiError(e).message));
    const away = (e: MouseEvent) => !box.current?.contains(e.target as Node) && setOpen(false);
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, [open]);
  const valid = /^[A-Za-z0-9_.][A-Za-z0-9_.-]{0,39}$/.test(name);
  const direct = s.info.via.length === 0;
  const go = (session: string) => {
    openTerminal(s.info.id, null, asRoot, { kind: "tmux", session });
    setOpen(false);
    setName("");
  };
  // Each window in a tab of its own; one that already has a tab isn't opened twice.
  const shown = new Set(s.terminals.flatMap((t) => (t.launch?.kind === "tmux" && t.launch.window !== undefined && t.root === asRoot ? [t.launch.window] : [])));
  const goWindows = (session: string, windows: TmuxWindow[]) => {
    const fresh = windows.filter((w) => !shown.has(w.id));
    const now = fresh.slice(0, free);
    now.forEach((w, i) => openTerminal(s.info.id, null, asRoot, { kind: "tmux", session, window: w.id, name: w.name }, undefined, i > 0));
    const known = !fresh.length && s.terminals.find((t) => t.launch?.kind === "tmux" && t.launch.window === windows[0]?.id);
    if (known) useStore.getState().patch(s.info.id, { activeTerminal: known.key, termLayout: null });
    if (now.length < fresh.length) toast({ kind: "info", title: `${now.length} of ${fresh.length} windows opened`, body: "This server's MaxSessions setting leaves no room for more terminals." });
    setOpen(false);
  };
  const addWindow = async (session: string) => {
    try {
      goWindows(session, [await api.tmuxNewWindow(s.info.id, session, asRoot)]);
    } catch (e) {
      setErr(asApiError(e).message);
    }
  };
  return (
    <div className="tmux-menu" ref={box}>
      <button className={label ? "btn" : "icon-btn"} aria-label="tmux and Mosh" title="tmux and Mosh: terminals that keep running" onClick={() => setOpen(!open)}>
        <Layers size={14} />{label && " tmux and Mosh"}
      </button>
      {open && (
        <div className="tmux-pop" role="dialog" aria-label="tmux and Mosh">
          <b>tmux sessions{asRoot ? " (root)" : ""}</b>
          <p className="faint">Keep running when Orbital disconnects; open one again to pick up where you left off.</p>
          {err && <div className="alert">{err}</div>}
          {free <= 0 && <div className="alert">{full}</div>}
          {!list && !err && <div className="faint">Looking…</div>}
          {list?.length === 0 && <div className="faint">None running on this server.</div>}
          {list?.map((t) => (
            <div key={t.name} className="tmux-item">
            <button className="tmux-row" disabled={free <= 0} onClick={() => go(t.name)}>
              <span className="mono">{t.name}</span>
              <span className="faint">{t.windows} {t.windows === 1 ? "window" : "windows"}{t.created ? ` · ${relativeTime(t.created)}` : ""}{t.attached ? " · open elsewhere" : ""}</span>
            </button>
            <div className="tmux-windows">
              {t.open.map((w) => (
                <button key={w.id} className={`chip ${shown.has(w.id) ? "on" : ""}`} title={shown.has(w.id) ? "Show its tab" : "Open this window in its own tab"} onClick={() => goWindows(t.name, [w])}><span className="faint">{w.index}</span> <span data-no-i18n>{w.name}</span></button>
              ))}
              <button className="chip" title="New window in this session" aria-label="New window in this session" onClick={() => void addWindow(t.name)}><Plus size={11} /></button>
              {t.open.length > 1 && <button className="btn ghost" onClick={() => goWindows(t.name, t.open)}>Open all as tabs</button>}
            </div>
            </div>
          ))}
          <form className="tmux-new" onSubmit={(e) => { e.preventDefault(); if (valid) go(name); }}>
            <input className="input mono" placeholder="new session name" value={name} onChange={(e) => setName(e.target.value)} />
            <button className="btn primary" disabled={!valid || free <= 0}>Open</button>
          </form>
          <b className="tmux-mosh">Mosh</b>
          <p className="faint">{direct ? "A terminal that goes on when your network drops or changes, or the computer sleeps. Closing its tab ends it." : "Not possible here: Mosh needs a direct way to the server, and this connection goes through a jump host."}</p>
          <button className="btn" disabled={!direct} onClick={() => { openTerminal(s.info.id, null, false, { kind: "mosh" }); setOpen(false); }}><Plus size={14} /> New Mosh terminal</button>
        </div>
      )}
    </div>
  );
}

/** Every terminal drawing with the GPU: xterm gives those with the same look one shared atlas of letters. */
const gpuTerminals = new Map<Terminal, { addon: WebglAddon; shown: boolean; at: number; release(): void }>();
/** Webviews allow about 16 drawing contexts and drop the oldest beyond that, even one on screen. */
const GPU_KEPT = 8;
let gpuClock = 0;

/**
 * The WebGL renderer, when this computer's webview has it. `refresh` redraws its
 * letters. Each terminal remembers where its letters sit in the shared atlas, so
 * clearing the atlas from one leaves the others pointing at the wrong ones (a prompt
 * turned into `T_ } , ?` until a command ran): every terminal forgets and redraws.
 * With many terminals open, the hidden ones shown longest ago give theirs up and take
 * a new one when they are shown again.
 */
function attachGpuRenderer(term: Terminal): { refresh(): void; shown(on: boolean): void; dispose(): void } {
  const release = () => {
    const mine = gpuTerminals.get(term);
    gpuTerminals.delete(term);
    try { mine?.addon.dispose(); } catch { /* gone */ }
  };
  const attach = () => {
    try {
      const addon = new WebglAddon();
      addon.onContextLoss(release);
      term.loadAddon(addon);
      gpuTerminals.set(term, { addon, shown: true, at: ++gpuClock, release });
    } catch { /* no WebGL here: the DOM renderer stays */ }
  };
  attach();
  return {
    refresh() {
      if (!gpuTerminals.has(term)) return;
      for (const [t, g] of gpuTerminals) {
        try { g.addon.clearTextureAtlas(); t.refresh(0, t.rows - 1); } catch { /* gone */ }
      }
    },
    shown(on) {
      if (on && !gpuTerminals.has(term)) attach();
      const mine = gpuTerminals.get(term);
      if (mine) { mine.shown = on; mine.at = ++gpuClock; }
      const spare = [...gpuTerminals.values()].filter((g) => !g.shown).sort((x, y) => x.at - y.at);
      while (gpuTerminals.size > GPU_KEPT && spare.length) spare.shift()!.release();
    },
    dispose: release,
  };
}

function decode(b64: string): Uint8Array {
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

/** The server's shell history, read once per server and user (kept in memory only). */
const histories = new Map<string, Promise<string[]>>();
function historyFor(sid: string, root: boolean): Promise<string[]> {
  const key = `${sid}:${root}`;
  let h = histories.get(key);
  if (!h) {
    // A failed read is tried again by the next terminal.
    h = api.shellHistory(sid, root).catch(() => { histories.delete(key); return []; });
    histories.set(key, h);
  }
  return h;
}

/** The text on the cursor's line before the cursor (with wrapped rows), and after it. */
function cursorText(term: Terminal): { before: string; after: string } {
  const b = term.buffer.active;
  let y = b.baseY + b.cursorY;
  let line = b.getLine(y);
  let before = (line?.translateToString(false) ?? "").slice(0, b.cursorX);
  const after = (line?.translateToString(true) ?? "").slice(b.cursorX);
  while (line?.isWrapped && y > 0) {
    line = b.getLine(--y);
    before = (line?.translateToString(false) ?? "") + before;
  }
  return { before, after };
}

/** The line ends like a shell prompt ($, #, %, >, ❯), so a command can be typed. */
const atPrompt = (before: string) => /[$#%>❯]\s*$/.test(before);

export const TerminalPane = memo(function TerminalPane({ sid, tab, visible, label, rect, focused, onFocus, onHeadDown }: { sid: string; tab: TermTab; visible: boolean; label: string; rect?: Rect; focused: boolean; onFocus: (key: string) => void; onHeadDown: (e: React.PointerEvent, key: string, title: string) => void }) {
  // Stays the same through a reconnect, which changes `sid`.
  const [paneId] = useState(() => `${sid}:${tab.key}`);
  const sidRef = useRef(sid);
  const lost = useStore((x) => x.sessions[sid]?.lost ?? false);
  const visibleRef = useRef(visible);
  visibleRef.current = visible;
  const labelRef = useRef(label);
  labelRef.current = label;
  const marks = useRef<CommandMarks>(undefined);
  const [commands, setCommands] = useState<Ran[] | null>(null);
  const commandsOpen = useRef(false);
  commandsOpen.current = !!commands;
  /** Starts a shell in this terminal: the first one, or another after a reconnect or `exit`. */
  const openShell = useRef<(again: boolean) => void>(() => {});
  const mosh = tab.launch?.kind === "mosh";
  /** Mosh: the server hasn't been heard for a while. */
  const [quiet, setQuiet] = useState(false);
  /** The shell ended by itself (`exit`), not with the connection: Enter starts another. */
  const ended = useRef(false);
  const broadcasting = useBroadcast((b) => b.on && b.targets.includes(paneId));
  const others = useBroadcast((b) => b.targets.length - 1);
  const host = useRef<HTMLDivElement>(null);
  const fitRef = useRef<FitAddon>(undefined);
  const gpuRef = useRef<{ refresh(): void; shown(on: boolean): void; dispose(): void }>(undefined);
  const termRef = useRef<Terminal>(undefined);
  const tidRef = useRef<string | undefined>(undefined);
  const [recording, setRecording] = useState(false);
  const toast = useStore((x) => x.toast);
  const theme = useResolvedTheme();
  const fontSize = useSettings((x) => x.terminalFontSize);
  const cursorStyle = useSettings((x) => x.terminalCursor);
  const cursorBlink = useSettings((x) => x.terminalCursorBlink);
  const scrollback = useSettings((x) => x.terminalScrollback);
  const fontChoice = useSettings((x) => x.codeFont);
  const accent = useAccentColor();
  const generalScheme = useSettings((x) => x.terminalTheme);
  const scheme = useTerminalScheme(useStore((x) => x.sessions[sid]?.profile.id), generalScheme);
  const textColor = useSettings((x) => x.terminalText);
  const darkStyle = useTermBase();
  const background = useSettings((x) => x.terminalBackground);
  const highlight = useSettings((x) => x.terminalHighlight);
  // The cursor and selection follow the accent colour.
  const termTheme = () => ({ ...termColors(scheme, theme, textColor, background === "app" ? APP_TERM_BG[darkStyle] : undefined), cursor: accent, selectionBackground: `${accent}40` });
  const highlighter = useRef<InputHighlighter>(undefined);
  const outputColours = useSettings((x) => x.terminalOutputColours);
  const outputHL = useRef<OutputHighlighter>(undefined);
  const outColors = useRef<() => OutColors | null>(() => null);
  outColors.current = () => {
    if (!outputColours) return null;
    const c = termTheme();
    return { error: c.brightRed, warn: c.yellow, ok: c.green, ip: c.cyan, url: c.blue, time: c.brightBlack };
  };
  const colorInput = useRef(() => {});
  colorInput.current = () => {
    const c = termTheme();
    highlighter.current?.update(highlight ? { command: c.green, option: c.yellow, argument: c.blue } : null);
  };
  const suggestOn = useSettings((x) => x.terminalSuggestions);
  const suggestOnRef = useRef(suggestOn);
  suggestOnRef.current = suggestOn;
  const popupOn = useSettings((x) => x.terminalPopup);
  const popupOnRef = useRef(popupOn);
  popupOnRef.current = popupOn;
  const [menu, setMenuState] = useState<CompletionMenu | null>(null);
  const menuRef = useRef<CompletionMenu | null>(null);
  const setMenu = (m: CompletionMenu | null) => { menuRef.current = m; setMenuState(m); };
  /** The line on which Esc closed the list: it stays closed until the next one. */
  const dismissed = useRef(false);
  /** Folders already listed for path completion, forgotten at each Enter. */
  const folders = useRef(new Map<string, { name: string; folder: boolean }[]>());
  const [sugg, setSugg] = useState<string[]>([]);
  const suggRef = useRef<string[]>([]);
  const tracker = useRef(new LineTracker());
  const sendRef = useRef<(d: string) => void>(() => {});
  const typed = useRef<string[]>([]);
  const history = useRef<string[]>([]);

  const toggleRecording = async () => {
    const tid = tidRef.current;
    if (!tid) return;
    try {
      await api.terminalRecord(tid, !recording);
      setRecording(!recording);
      if (recording) toast({ kind: "success", title: "Recording saved", body: "Replay it under Terminal recordings." });
    } catch (e) {
      toast({ kind: "error", title: "Couldn't change recording", body: asApiError(e).message });
    }
    termRef.current?.focus();
  };

  /** Work out what to suggest from what's typed and what's on screen. */
  const refresh = useRef(() => {});
  refresh.current = () => {
    const term = termRef.current;
    const t = tracker.current;
    let next: string[] = [];
    if (term && suggestOnRef.current && term.buffer.active.type === "normal" && t.known) {
      const { before, after } = cursorText(term);
      // Only at the end of a line the shell echoed: never while a password is
      // typed (no echo), in a full-screen program, or after edits we can't see.
      if (!after.trim() && before.endsWith(t.line) && (t.line || atPrompt(before))) {
        next = suggest(t.line, { session: typed.current, history: history.current });
      }
    }
    if (next.join("\n") !== suggRef.current.join("\n")) {
      suggRef.current = next;
      setSugg(next);
    }
  };

  /** The list at the cursor, under the same rules: only for a line the shell echoed. */
  const refreshMenu = useRef(() => {});
  refreshMenu.current = () => {
    const term = termRef.current;
    const pane = host.current?.parentElement;
    const t = tracker.current;
    const off = () => { if (menuRef.current) setMenu(null); };
    if (!t.line) dismissed.current = false;
    if (!term || !pane || !popupOnRef.current || dismissed.current || term.buffer.active.type !== "normal" || !t.known || !t.line) return off();
    const { before, after } = cursorText(term);
    if (after.trim() || !before.endsWith(t.line)) return off();
    const path = pathQuery(t.line);
    if (path && !folders.current.has(path.dir)) {
      folders.current.set(path.dir, []);
      void api.listDir(sidRef.current, path.dir).then((list) => {
        folders.current.set(path.dir, list.map((e) => ({ name: e.name, folder: e.kind === "dir" })));
        refreshMenu.current();
      }).catch(() => {});
    }
    const items = complete(t.line, { session: typed.current, history: history.current }, path ? folders.current.get(path.dir) : []);
    const screen = term.element?.querySelector(".xterm-screen")?.getBoundingClientRect();
    if (!items.length || !screen) return off();
    const box = pane.getBoundingClientRect();
    const b = term.buffer.active;
    const above = b.cursorY >= term.rows / 2;
    // Anchored where the word being typed starts, so the list stays put while the word grows.
    const word = t.line.length - (t.line.lastIndexOf(" ") + 1);
    const x = Math.max(4, Math.min(screen.left - box.left + Math.max(0, b.cursorX - word) * (screen.width / term.cols), box.width - 344));
    const y = screen.top - box.top + (b.cursorY + (above ? 0 : 1)) * (screen.height / term.rows);
    const old = menuRef.current;
    const same = !!old && old.items.map((i) => i.label).join() === items.map((i) => i.label).join();
    if (same && old.x === x && old.y === y) return;
    setMenu({ items, x, y, above, index: same ? old.index : 0, entered: same && old.entered });
  };

  /** Type the rest of a completion at the cursor. Enter stays the user's. */
  const pick = (c: Completion) => {
    if (!tidRef.current) return;
    sendRef.current(c.insert);
    tracker.current.feed(c.insert);
    setMenu(null);
    termRef.current?.focus();
  };

  /** Keys the open list takes. True when it used the key. */
  const menuKey = (e: KeyboardEvent) => {
    const m = menuRef.current;
    if (!m || e.type !== "keydown" || e.altKey || e.metaKey || e.ctrlKey || e.shiftKey) return false;
    if (e.key === "Escape") { dismissed.current = true; setMenu(null); }
    else if (e.key === "ArrowDown") setMenu({ ...m, entered: true, index: m.entered ? (m.index + 1) % m.items.length : 0 });
    else if (e.key === "ArrowUp" && m.entered) setMenu(m.index ? { ...m, index: m.index - 1 } : { ...m, entered: false });
    else if (e.key === "Tab" && m.entered) pick(m.items[m.index]);
    else if (e.key === "ArrowRight" && (m.entered || !suggRef.current.length)) pick(m.items[m.entered ? m.index : 0]);
    else return false;
    e.preventDefault();
    return true;
  };
  const menuKeyRef = useRef(menuKey);
  menuKeyRef.current = menuKey;

  /** Type the rest of a suggestion at the prompt. Enter stays the user's. */
  const accept = (cmd: string) => {
    const tid = tidRef.current;
    const t = tracker.current;
    if (!tid || !cmd.startsWith(t.line)) return;
    const rest = cmd.slice(t.line.length);
    if (rest) {
      sendRef.current(rest);
      t.feed(rest);
    }
    termRef.current?.focus();
  };

  // Theme, font size and cursor follow the settings without restarting the shell.
  useEffect(() => {
    const term = termRef.current;
    if (!term) return;
    term.options.theme = termTheme();
    term.options.fontSize = fontSize;
    term.options.cursorStyle = cursorStyle;
    term.options.cursorBlink = cursorBlink;
    term.options.scrollback = scrollback;
    term.options.fontFamily = codeFont(fontChoice);
    try { fitRef.current?.fit(); } catch { /* hidden */ }
    colorInput.current();
    if (!outputColours) outputHL.current?.clear();
  }, [outputColours, theme, scheme, textColor, background, darkStyle, highlight, fontSize, accent, cursorStyle, cursorBlink, scrollback, fontChoice]);

  useEffect(() => {
    let disposed = false;
    const term = new Terminal({
      fontFamily: codeFont(),
      fontSize,
      lineHeight: 1.2,
      cursorBlink,
      cursorStyle,
      allowProposedApi: true,
      macOptionIsMeta: true,
      scrollback,
      theme: termTheme(),
    });
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.loadAddon(new WebLinksAddon());
    // ⌘-click (Ctrl) on a path opens it in Files; a plain click stays the terminal's.
    const pathsOff = term.registerLinkProvider(pathLinks(term, () => useStore.getState().sessions[sidRef.current]?.info.home ?? "/", (h) => void openPath(sidRef.current, h)));
    // Settings → Terminal → Copy on select: a finished selection goes to the clipboard.
    const copySel = term.onSelectionChange(() => {
      const text = term.getSelection();
      if (text && useSettings.getState().terminalCopyOnSelect) void copyText(text);
    });
    // A program on the server (tmux, vim) may copy to this computer's clipboard (OSC 52).
    term.parser.registerOscHandler(52, (data) => {
      const text = useSettings.getState().terminalOsc52 ? parseOsc52(data) : null;
      if (text) void copyText(text).then((ok) => ok && toast({ kind: "info", title: "Copied from the server", body: copiedPreview(text) }));
      return true;
    });
    term.open(host.current!);
    termRef.current = term;
    highlighter.current = new InputHighlighter(term);
    outputHL.current = new OutputHighlighter(term, () => outColors.current());
    const unsearch = searchableTerminal(host.current!.closest(".term-pane")!, term);
    fitRef.current = fit;
    // Draw with the GPU (WebGL), like Warp or iTerm: typing and fast output stay
    // smooth at the display's frame rate. Without WebGL, or if the GPU context is
    // lost, xterm falls back to its DOM renderer.
    const gpu = attachGpuRenderer(term);
    gpuRef.current = gpu;
    try { fit.fit(); } catch { /* hidden */ }
    // The atlas of drawn letters must use the real font: redraw once it has loaded.
    // (When they already had, nothing is redrawn: clearing the shared atlas for no reason is what garbled other panes.)
    if (document.fonts && document.fonts.status !== "loaded") {
      void document.fonts.ready.then(() => { if (!disposed) { gpu.refresh(); try { fit.fit(); } catch { /* hidden */ } } });
    }

    // Keys go out one call at a time, in order; typed keys are drawn at once
    // (local echo) and the server's echo of them is skipped.
    const ahead = new Typeahead();
    let stale = 0;
    const send = keySender((d) => (tidRef.current ? api.terminalWrite(tidRef.current, d) : Promise.resolve()));
    sendRef.current = send;
    const mine = (marks.current = new CommandMarks(term, () => cursorText(term), {
      change: () => { if (commandsOpen.current) setCommands(mine.all()); },
      finished: (c) => {
        const after = useSettings.getState().terminalAlertSecs;
        const ms = (c.ended ?? c.started) - c.started;
        const away = !document.hasFocus() || document.visibilityState !== "visible";
        if (!after || ms < after * 1000 || (visibleRef.current && !away)) return;
        // The program's name only: arguments may hold a secret.
        const failed = c.code !== null && c.code !== 0;
        const title = tr(failed ? `${programOf(c.text)} failed` : `${programOf(c.text)} finished`);
        const body = `${labelRef.current} · ${took(ms)}${failed ? ` · ${tr("exit code")} ${c.code}` : ""}`;
        toast({ kind: failed ? "error" : "success", title, body });
        if (away) void api.notify(title, body).catch(() => {});
      },
    }));
    // Counts shells, so a late message from the one before is ignored.
    let shell = 0;
    const note = (text: string) => term.write(`\r\n\x1b[2m[${text}]\x1b[0m\r\n`);
    openShell.current = (again) => {
      const nth = ++shell;
      const on = sidRef.current;
      tidRef.current = undefined;
      ended.current = false;
      ahead.reset();
      clearTimeout(stale);
      tracker.current.reset();
      mine.stop();
      if (again) {
        // Whatever full-screen program or mouse mode the old shell left on; the scrollback stays.
        // (Leaving a full-screen page moves the cursor, so only when one is open.)
        if (term.buffer.active.type === "alternate") term.write("\x1b[?1049l");
        term.write("\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1006l\x1b[?2004l\x1b[?1l\x1b[?25h\x1b[0m");
        note(tr("new shell"));
      }
      const recordThis = useSettings.getState().recordTerminals;
      setRecording(false);
      api
        .openTerminal(on, term.cols || 100, term.rows || 30, tab.cwd, tab.root, (m) => {
          if (nth !== shell || disposed) return;
          if (m.type === "data") {
            const out = ahead.received(decode(m.data));
            if (out.length) term.write(out);
            if (!ahead.waiting) clearTimeout(stale);
            return;
          }
          if (m.type === "quiet") return setQuiet(m.on);
          setQuiet(false);
          tidRef.current = undefined;
          mine.stop();
          setRecording(false);
          if (m.code != null) {
            ended.current = true;
            return note(`${tr(`session ended with code ${m.code}`)} · ${tr("press Enter for a new shell")}`);
          }
          // No code: the shell was killed, or the connection went away. Asking the server anything
          // tells which, and starts the reconnect that brings a new shell here.
          note(tr("session ended"));
          api.metrics(on).then(
            () => { if (nth === shell && !disposed && sidRef.current === on) { ended.current = true; note(tr("press Enter for a new shell")); } },
            () => {},
          );
        }, tab.launch, recordThis)
        .then((tid) => {
          if (disposed || nth !== shell) return api.terminalClose(tid);
          tidRef.current = tid;
          setRecording(recordThis);
          registerTerminal({ id: paneId, tid, label });
          // A saved layout's start command is typed as if you had, once the shell is up; never again by itself.
          if (tab.startCmd && !again) send(`${tab.startCmd}\r`);
          if (!again) term.focus();
        })
        .catch((e) => {
          if (disposed || nth !== shell) return;
          ended.current = true;
          term.write(`\x1b[31m${tr("Couldn't open a shell")}: ${asApiError(e).message}\x1b[0m\r\n`);
          note(tr("press Enter for a new shell"));
          const why = asApiError(e).message;
          const install = mosh && why.includes("isn't installed");
          if (!again || install) toast({ kind: "error", title: "Terminal failed", body: why, ...(install ? { action: { label: "Install Mosh", run: () => void installMosh(sidRef.current) } } : {}) });
        });
      void historyFor(on, tab.root).then((h) => {
        if (h.length) history.current = h;
      });
    };
    openShell.current(false);

    let frame = 0;
    const later = () => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        refresh.current();
        refreshMenu.current();
        colorInput.current();
      });
    };
    const input = term.onData((d) => {
      if (!tidRef.current) {
        if (ended.current && d === "\r" && !useStore.getState().sessions[sidRef.current]?.lost) openShell.current(true);
        return;
      }
      // A command counts as typed only if the shell showed it (a password isn't echoed).
      const t = tracker.current;
      const shown = !!t.line && cursorText(term).before.endsWith(t.line);
      if (d.includes("\r")) mine.enter(t.known && t.line ? t.line : null);
      const done = t.feed(d);
      if (d.includes("\r")) folders.current.clear();
      if (done && shown) typed.current = [...typed.current.filter((c) => c !== done), done].slice(-200);
      if (useSettings.getState().terminalLocalEcho) {
        const b = term.buffer.active;
        const { before, after } = cursorText(term);
        const now = ahead.typed(d, { normal: b.type === "normal", before, after, room: term.cols - b.cursorX });
        if (now) {
          term.write(now);
          clearTimeout(stale);
          stale = window.setTimeout(() => { const undo = ahead.expire(); if (undo.length) term.write(undo); }, 3000);
        }
      } else ahead.reset();
      send(d);
      broadcastFrom(paneId, d);
      later();
    });
    const parsed = term.onWriteParsed(() => { mine.output(); later(); outputHL.current?.touch(); });
    // → at the end of the line takes the first suggestion, as in fish.
    term.attachCustomKeyEventHandler((e) => {
      if (e.type === "keydown") {
        const dir = isShortcut(e, "prevCommand") ? -1 : isShortcut(e, "nextCommand") ? 1 : 0;
        if (dir || isShortcut(e, "commands")) {
          e.preventDefault();
          e.stopPropagation();
          if (dir) mine.jump(dir);
          else setCommands(commandsOpen.current ? null : mine.all());
          return false;
        }
      }
      if (handleClipboardKey(term, e)) return false;
      if (menuKeyRef.current(e)) return false;
      if (handleAltArrow(term, e)) return false;
      if (e.type === "keydown" && e.key === "ArrowRight" && !e.shiftKey && !e.altKey && !e.metaKey && !e.ctrlKey && suggRef.current.length > 0) {
        accept(suggRef.current[0]);
        return false;
      }
      return true;
    });
    const resize = term.onResize(({ cols, rows }) => {
      // The shell redraws its line at the new width; guesses no longer line up.
      ahead.reset();
      if (tidRef.current) void api.terminalResize(tidRef.current, cols, rows);
    });
    // Refit once the box has stopped changing: while a divider or the window is
    // dragged the letters stay put instead of being redrawn at every step (the
    // renderer blanks for a frame on each resize, which looked like flicker).
    let refitTimer = 0;
    const refit = () => { if (!disposed && host.current && host.current.offsetWidth > 0) try { fit.fit(); } catch { /* ignore */ } };
    const ro = new ResizeObserver(() => { clearTimeout(refitTimer); refitTimer = window.setTimeout(refit, REFIT_MS); });
    ro.observe(host.current!);
    const fitNow = () => { clearTimeout(refitTimer); refit(); };
    window.addEventListener(FIT_NOW, fitNow);

    return () => {
      disposed = true;
      clearTimeout(refitTimer);
      window.removeEventListener(FIT_NOW, fitNow);
      ro.disconnect();
      input.dispose();
      parsed.dispose();
      outputHL.current?.dispose();
      cancelAnimationFrame(frame);
      clearTimeout(stale);
      resize.dispose();
      unregisterTerminal(paneId);
      mine.dispose();
      if (tidRef.current) api.terminalClose(tidRef.current);
      gpu.dispose();
      copySel.dispose();
      unsearch();
      pathsOff.dispose();
      term.dispose();
    };
  }, []);

  // A reconnect gave the server a new session: the terminal keeps what it shows and gets a new shell.
  // One that had ended by itself stays ended.
  useEffect(() => {
    if (sidRef.current === sid) return;
    sidRef.current = sid;
    // A Mosh terminal that is running goes on; it never used the lost connection.
    if (!ended.current && !(mosh && tidRef.current)) openShell.current(true);
  }, [sid]);

  const shownOnce = useRef(false);
  useEffect(() => {
    gpuRef.current?.shown(visible);
    if (!visible) setCommands(null);
    if (visible) {
      const returning = shownOnce.current;
      shownOnce.current = true;
      requestAnimationFrame(() => {
        try { fitRef.current?.fit(); } catch { /* ignore */ }
        // A pane shown again after being hidden: the webview can drop its GPU letters, so draw them afresh.
        // (Not on the first showing: a new terminal has nothing to redraw, and clearing the shared atlas
        // would only disturb the terminals beside it.)
        if (returning) gpuRef.current?.refresh();
        termRef.current?.focus();
      });
    }
  }, [visible]);

  useEffect(() => refresh.current(), [suggestOn]);
  useEffect(() => refreshMenu.current(), [popupOn]);
  useEffect(() => { if (!focused && menuRef.current) setMenu(null); }, [focused]);

  return (
    <div
      className={`term-pane ${rect ? "laid" : ""} ${rect && focused ? "focused" : ""} ${broadcasting ? "broadcasting" : ""}`}
      style={{ visibility: visible ? "visible" : "hidden", ...(rect ? { inset: "auto", left: `${rect.x * 100}%`, top: `${rect.y * 100}%`, width: `${rect.w * 100}%`, height: `${rect.h * 100}%` } : {}) }}
      onPointerDownCapture={() => onFocus(tab.key)}
    >
      {(rect || broadcasting) && (
        <div className="term-pane-head" onPointerDown={rect ? (e) => onHeadDown(e, tab.key, tab.title) : undefined} title={rect ? "Drag to move this terminal" : undefined}>
          <span className="mono">{label}</span>
          {broadcasting && <span className="term-broadcast-tag"><Radio size={11} /> typing also goes to {others} other terminal{others === 1 ? "" : "s"}</span>}
        </div>
      )}
      {mosh ? (lost || quiet) && <div className="term-lost" role="status">{quiet ? "No answer from the server for a moment. What you type is sent as soon as it's back." : "The SSH connection is lost, but this Mosh terminal goes on by itself."}</div>
        : lost && <div className="term-lost" role="status">Connection lost. What's on screen stays, and a new shell opens here after reconnecting.</div>}
      <button
        className="term-rec term-cmds"
        aria-label="Commands that ran here"
        aria-expanded={!!commands}
        title={`Commands that ran here (${KEYS.commands}) · ${KEYS.prevCommand} and ${KEYS.nextCommand} jump between them`}
        onMouseDown={(e) => e.preventDefault()}
        onClick={() => setCommands(commands ? null : marks.current?.all() ?? [])}
      ><History size={12} /></button>
      {commands && visible && (
        <TermCommands
          ran={commands}
          history={history.current}
          onClose={() => { setCommands(null); termRef.current?.focus(); }}
          onJump={(id) => { marks.current?.show(id); setCommands(null); termRef.current?.focus(); }}
          onCopy={(id) => {
            const text = marks.current?.outputOf(id) ?? "";
            if (!text) return toast({ kind: "info", title: "That command printed nothing" });
            void copyText(text).then((ok) => ok && toast({ kind: "success", title: "Output copied" }));
          }}
          onAsk={(c) => {
            setCommands(null);
            const facts: [string, string][] = [...(c.code === null ? [] : [["Exit code", String(c.code)] as [string, string]]), ["Took", c.ended ? took(c.ended - c.started) : "still running"]];
            askAbout(sid, { kind: "command", name: c.text, facts, log: marks.current?.outputOf(c.id) ?? "" });
          }}
          onType={(text) => {
            setCommands(null);
            if (tidRef.current) { sendRef.current(text); tracker.current.feed(text); }
            termRef.current?.focus();
          }}
        />
      )}
      <button
        className={`term-rec ${recording ? "on" : ""}`}
        aria-pressed={recording}
        title={recording ? "Recording what this terminal shows (never what you type). Click to stop." : "Record what this terminal shows, to replay later. Off until you click."}
        onClick={() => void toggleRecording()}
      >● {recording ? "REC" : "Record"}</button>
      <div className="term-xterm" ref={host} onContextMenu={termOs === "mac" ? undefined : (e) => {
        const term = termRef.current;
        if (!term) return;
        openContextMenu(e, [
          ...(term.hasSelection() ? [{ label: "Copy", run: () => copySelection(term) }] : []),
          { label: "Paste", run: () => void pasteInto(term) },
        ]);
      }} />
      {menu && visible && <TermCompletions menu={menu} onPick={pick} />}
      {suggestOn && (
        <div className="term-suggest" aria-label="Suggested commands">
          {sugg.length > 0 ? (
            <>
              <Sparkles size={12} className="faint" />
              {sugg.map((c, i) => (
                <button key={c} className={`term-chip mono ${i === 0 ? "first" : ""}`} title={i === 0 ? "→ or click to type it (Enter runs it)" : "Click to type it (Enter runs it)"} onMouseDown={(e) => e.preventDefault()} onClick={() => accept(c)}>
                  {c}
                </button>
              ))}
              <span className="faint term-suggest-hint"><kbd>→</kbd> types the first · <CornerDownLeft size={11} /> runs it</span>
            </>
          ) : (
            <span className="faint">Suggestions from this server's history and common next steps appear here as you type.</span>
          )}
        </div>
      )}
    </div>
  );
});

/** "Type in several": choose terminals (any server) that get the same keys; clearly marked while on. */
function BroadcastMenu() {
  const [open, setOpen] = useState(false);
  const live = useLiveTerminals((x) => x.list);
  const b = useBroadcast();
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const away = (e: MouseEvent) => !ref.current?.contains(e.target as Node) && setOpen(false);
    window.addEventListener("mousedown", away);
    return () => window.removeEventListener("mousedown", away);
  }, [open]);
  return (
    <div className="menu-anchor" ref={ref}>
      <button className={`icon-btn ${b.on ? "on broadcast-on" : ""}`} aria-label="Type in several terminals" title={b.on ? `Typing goes to ${b.targets.length} terminals` : "Type in several terminals at once"} onClick={() => setOpen(!open)}>
        <Radio size={14} />{b.on && <span className="count">{b.targets.length}</span>}
      </button>
      {open && (
        <div className="menu broadcast-menu" role="dialog" aria-label="Type in several terminals">
          <div className="broadcast-head">
            <b>Type in several terminals</b>
            <label className="check"><input type="checkbox" className="switch" checked={b.on} disabled={b.targets.length < 2} onChange={(e) => b.setOn(e.target.checked)} /> On</label>
          </div>
          <p className="faint">What you type in one checked terminal also goes to the others. Check two or more; each shows a stripe while it's on.</p>
          {live.length === 0 && <p className="faint">No terminals open.</p>}
          {live.map((t) => (
            <label key={t.id} className="check broadcast-item">
              <input type="checkbox" checked={b.targets.includes(t.id)} onChange={() => b.toggle(t.id)} /> <span className="mono">{t.label}</span>
            </label>
          ))}
        </div>
      )}
    </div>
  );
}
