import { Layers, Plus, Server, SquareTerminal, X } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { dock, keysOf, place, prune } from "../lib/termLayout";
import { addTerm, newKey, profilesOf, removeTerm, renameTerm, useWorkspaces, type WsTerm } from "../lib/workspaces";
import { useSettings } from "../lib/settings";
import { useStore } from "../store";
import { FIT_NOW, TerminalPane, useDockDrag } from "./TerminalView";

/**
 * One workspace: terminals from several servers in one place, a list of them on the left
 * (grouped by server) and the split layout on the right. It stays mounted while you look
 * at something else, so the shells keep running. Opening it connects its servers.
 */
export function WorkspaceView({ id, visible }: { id: string; visible: boolean }) {
  const ws = useWorkspaces((x) => x.list.find((w) => w.id === id));
  const update = useWorkspaces((x) => x.update);
  const profiles = useStore((x) => x.profiles);
  const sessions = useStore((x) => x.sessions);
  const connecting = useStore((x) => x.connecting);
  const asRoot = useSettings((x) => x.terminalAsRoot);
  const [adding, setAdding] = useState(false);
  const [renaming, setRenaming] = useState<string | null>(null);
  const menuRef = useRef<HTMLDivElement>(null);
  const hostRef = useRef<HTMLDivElement>(null);

  const sidOf = useCallback((profileId: string) => Object.values(sessions).find((s) => s.profile.id === profileId && !s.lost)?.info.id ?? null, [sessions]);
  // A lost connection keeps its panes: they show what they had, and get a new shell when it is back.
  const paneSid = (profileId: string) => sidOf(profileId) ?? Object.values(sessions).find((s) => s.profile.id === profileId)?.info.id ?? null;
  const nameOf = (profileId: string) => profiles.find((p) => p.id === profileId)?.name ?? "Unknown server";

  // Opening a workspace connects its servers, one after another: a question (password, new host key)
  // stops the rest, which then wait with a Connect button.
  const connectAll = useCallback(async () => {
    const cur = useWorkspaces.getState().list.find((w) => w.id === id);
    if (!cur) return;
    for (const pid of profilesOf(cur)) {
      const st = useStore.getState();
      if (!st.profiles.some((p) => p.id === pid)) continue;
      if (Object.values(st.sessions).some((s) => s.profile.id === pid && !s.lost) || st.connecting[pid]) continue;
      await st.connect(pid);
      if (useStore.getState().prompt) break;
    }
  }, [id]);
  useEffect(() => { if (profiles.length) void connectAll(); /* once per opening, when the server list is known */ // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id, profiles.length > 0]);
  useEffect(() => {
    if (!adding) return;
    const away = (e: MouseEvent) => !menuRef.current?.contains(e.target as Node) && setAdding(false);
    window.addEventListener("mousedown", away);
    return () => window.removeEventListener("mousedown", away);
  }, [adding]);

  const terms = ws?.terms ?? [];
  const layout = prune(ws?.layout, terms.map((t) => t.key));
  const shown = layout ? keysOf(layout) : ws?.active ? [ws.active] : [];
  const focus = ws?.active && shown.includes(ws.active) ? ws.active : shown[0] ?? null;
  const layoutKey = layout ? JSON.stringify(layout) : "";
  // eslint-disable-next-line react-hooks/exhaustive-deps
  const rects = useMemo(() => place(layout), [layoutKey]);
  const setLayout = (l: typeof layout, active?: string) => update(id, (w) => ({ ...w, layout: l, ...(active ? { active } : {}) }));
  const { drag, over, ghostRef, startDrag, justDragged, resizeFrom } = useDockDrag(hostRef, rects, focus, layout, (l, k) => setLayout(l, k));
  const startRef = useRef(startDrag);
  startRef.current = startDrag;
  const headDown = useCallback((e: React.PointerEvent, key: string, title: string) => startRef.current(e, key, title), []);
  const focusPane = useCallback((key: string) => update(id, (w) => (w.active === key ? w : { ...w, active: key })), [id, update]);
  // A pane keeps its size once the layout changes: refit when the list appears or goes.
  useEffect(() => { requestAnimationFrame(() => window.dispatchEvent(new Event(FIT_NOW))); }, [terms.length]);

  if (!ws) return null;

  const add = (profileId: string) => {
    setAdding(false);
    const sid = sidOf(profileId);
    const canRoot = !!sid && sessions[sid]?.info.elevation;
    const root = asRoot && canRoot;
    const profile = profiles.find((p) => p.id === profileId);
    const term: WsTerm = { key: newKey(), profileId, title: root || profile?.username === "root" ? "root" : "shell", cwd: null, root: root || profile?.username === "root" };
    update(id, (w) => addTerm(w, term));
    if (!sid) void useStore.getState().connect(profileId);
  };
  const pick = (t: WsTerm) => {
    if (justDragged()) return;
    if (shown.includes(t.key)) update(id, (w) => ({ ...w, active: t.key }));
    else update(id, (w) => (layout && focus ? { ...w, active: t.key, layout: dock(layout, t.key, focus, "center") } : { ...w, active: t.key, layout: null }));
  };

  const groups = profilesOf(ws).map((pid) => ({ pid, list: terms.filter((t) => t.profileId === pid) }));
  const sshProfiles = profiles.filter((p) => (p.protocol ?? "sftp") === "sftp");
  const state = (pid: string) => (sidOf(pid) ? "on" : connecting[pid] ? "wait" : "off");

  return (
    <div className="main ws" style={{ display: visible ? "flex" : "none" }}>
      <header className="header">
        <div className="header-top drag" data-tauri-drag-region>
          <div className="header-title" data-tauri-drag-region>
            <strong>{ws.name}</strong>
            <small>{terms.length === 0 ? "No terminals yet" : `${terms.length} terminal${terms.length === 1 ? "" : "s"} on ${groups.length} server${groups.length === 1 ? "" : "s"}`}</small>
          </div>
        </div>
      </header>
      <div className="ws-body">
        <aside className="ws-side" aria-label="Terminals in this workspace">
          <div className="ws-side-head">
            <b>Terminals</b>
            <div className="menu-anchor" ref={menuRef}>
              <button className="icon-btn" aria-label="Add a terminal" title="Add a terminal on a server" onClick={() => setAdding(!adding)}><Plus size={14} /></button>
              {adding && (
                <div className="menu ws-add" role="menu" aria-label="Choose a server">
                  {sshProfiles.length === 0 && <p className="faint">Add a server first.</p>}
                  {sshProfiles.map((p) => (
                    <button key={p.id} role="menuitem" onClick={() => add(p.id)}>
                      <span className={`ws-dot ${state(p.id)}`} /> {p.name}
                    </button>
                  ))}
                </div>
              )}
            </div>
          </div>
          <div className="ws-list">
            {groups.length === 0 && <p className="faint ws-empty">Add terminals from different servers. They open together, and the arrangement is kept.</p>}
            {groups.map(({ pid, list }) => (
              <section key={pid} className="ws-group">
                <h4><span className={`ws-dot ${state(pid)}`} /> <Server size={11} /> {nameOf(pid)}
                  {state(pid) === "off" && <button className="ws-connect" onClick={() => void useStore.getState().connect(pid)}>Connect</button>}
                </h4>
                {list.map((t) => (
                  <div
                    key={t.key}
                    role="button"
                    tabIndex={0}
                    className={`ws-item ${t.key === focus ? "on" : shown.includes(t.key) ? "on second" : ""} ${drag?.key === t.key ? "dragging" : ""}`}
                    data-term={t.key}
                    title="Click to show · drag onto the terminals to place it · double-click to rename"
                    onPointerDown={(e) => startDrag(e, t.key, `${nameOf(pid)} · ${t.title}`)}
                    onClick={() => pick(t)}
                    onDoubleClick={() => setRenaming(t.key)}
                    onKeyDown={(e) => { if (e.key === "Enter") pick(t); }}
                  >
                    {t.root ? <span className="root-mark" title="Runs as root">#</span> : <SquareTerminal size={13} />}
                    {renaming === t.key ? (
                      <input
                        className="input"
                        autoFocus
                        defaultValue={t.title}
                        aria-label="Terminal name"
                        onFocus={(e) => e.target.select()}
                        onClick={(e) => e.stopPropagation()}
                        onBlur={(e) => { update(id, (w) => renameTerm(w, t.key, e.target.value)); setRenaming(null); }}
                        onKeyDown={(e) => { if (e.key === "Enter") e.currentTarget.blur(); if (e.key === "Escape") { e.currentTarget.value = t.title; e.currentTarget.blur(); } }}
                      />
                    ) : <span className="ws-title">{t.title}</span>}
                    <button className="icon-btn" aria-label="Close terminal" onClick={(e) => { e.stopPropagation(); update(id, (w) => removeTerm(w, t.key)); }}><X size={12} /></button>
                  </div>
                ))}
              </section>
            ))}
          </div>
        </aside>
        <div className="term-wrap ws-term">
          {terms.length === 0 ? (
            <div className="empty">
              <div>
                <Layers size={28} />
                <h3>{ws.name}</h3>
                <p>A workspace keeps terminals from several servers together and brings them back as you left them. Add the first one.</p>
                <button className="btn primary" onClick={() => setAdding(true)}><Plus size={14} /> Add a terminal</button>
              </div>
            </div>
          ) : (
            <div className="term-host" ref={hostRef}>
              {terms.map((t, i) => {
                const sid = paneSid(t.profileId);
                const on = shown.includes(t.key);
                const rect = layout && on ? rects.panes.get(t.key) : undefined;
                if (!sid) {
                  if (!on) return null;
                  return (
                    <div key={t.key} className={`term-pane ws-wait ${rect ? "laid" : ""}`} style={rect ? { left: `${rect.x * 100}%`, top: `${rect.y * 100}%`, width: `${rect.w * 100}%`, height: `${rect.h * 100}%`, inset: "auto" } : undefined}>
                      <p>{connecting[t.profileId] ? `Connecting to ${nameOf(t.profileId)}…` : `${nameOf(t.profileId)} is not connected.`}</p>
                      {!connecting[t.profileId] && <button className="btn" onClick={() => void useStore.getState().connect(t.profileId)}>Connect</button>}
                    </div>
                  );
                }
                const same = terms.filter((x) => x.profileId === t.profileId && x.title === t.title).length > 1;
                return (
                  <TerminalPane
                    key={t.key}
                    sid={sid}
                    tab={t}
                    label={`${nameOf(t.profileId)} · ${t.title}${same ? ` ${i + 1}` : ""}`}
                    visible={visible && on}
                    rect={rect}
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
              {drag?.moved && over && <div className="term-drop" style={{ left: `${over.rect.x * 100}%`, top: `${over.rect.y * 100}%`, width: `${over.rect.w * 100}%`, height: `${over.rect.h * 100}%` }} />}
            </div>
          )}
        </div>
      </div>
      {drag?.moved && <div className="term-ghost mono" ref={ghostRef}>{drag.title}</div>}
    </div>
  );
}
