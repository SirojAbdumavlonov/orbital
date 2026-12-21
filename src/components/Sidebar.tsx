import { createPortal } from "react-dom";
import { PROTOCOL_NAMES } from "./ProfileDialog";
import { ServerAvatar } from "./ServerAvatar";
import { OPEN_COMMANDS } from "../lib/commands";
import { useOfferSshImport } from "../lib/sshImportable";
import { Animated } from "./ui";
import { JobsMenu } from "./JobsMenu";
import { Activity, AppWindow, BookOpen, SquareCode, ChevronDown, ChevronLeft, ChevronRight, FileInput, Globe, Home, KeyRound, LifeBuoy, Loader2, MessageSquare, Moon, PanelLeftClose, PanelLeftOpen, Pencil, Plus, Search, Settings, Sparkles, SquareTerminal, Sun, Unplug } from "lucide-react";
import { isMac, KEYS } from "../lib/platform";
import { useResolvedTheme, useSettings } from "../lib/settings";
import { useEffect, useMemo, useRef, useState } from "react";
import { asApiError, Profile } from "../lib/api";
import { openBlankWindow, openPageWindow, openProfileWindow, openServerWindow, PAGES, type GlobalPage } from "../lib/windows";
import { Point, useTearOff } from "../lib/tearOff";
import { applyOrder, useServerOrder } from "../lib/serverOrder";
import { openContextMenu, TearGhost } from "./ContextMenu";
import { sshCommand } from "../lib/sshCommand";
import { useTags, withTags } from "../lib/tags";
import { TagFilter } from "./TagFilter";
import { goTo, useStore } from "../store";
import { useSessionHealth } from "../lib/health";

export function Sidebar() {
  const { profiles, sessions, active, connecting, connect, disconnect, setEditing, globalView, setGlobalView } = useStore();
  const live = useMemo(() => {
    const m: Record<string, string> = {};
    for (const s of Object.values(sessions)) m[s.profile.id] = s.info.id;
    return m;
  }, [sessions]);
  const tagsBy = useTags((x) => x.byProfile);
  const chosenTags = useTags((x) => x.chosen);
  const order = useServerOrder((x) => x.order);
  const groups = useMemo(() => {
    const g = new Map<string, Profile[]>();
    for (const p of withTags(profiles, tagsBy, chosenTags)) {
      const k = p.groupName?.trim() || "Servers";
      g.set(k, [...(g.get(k) ?? []), p]);
    }
    return [...g.entries()].map(([k, list]) => [k, applyOrder(list, order)] as [string, Profile[]]);
  }, [profiles, tagsBy, chosenTags, order]);
  const activeProfile = active ? sessions[active]?.profile.id : null;
  const theme = useResolvedTheme();
  const setPref = useSettings((x) => x.set);
  const rail = useSettings((x) => x.sidebarHidden);

  // A server opens in its own window when dragged out of the list or from its right-click menu.
  const inWindow = (profileId: string, at?: Point) => {
    const p = profiles.find((x) => x.id === profileId);
    if (!p) return;
    const sid = live[p.id];
    const fail = (err: unknown) => useStore.getState().toast({ kind: "error", title: "Couldn't open a window", body: asApiError(err).message });
    if (sid) void openServerWindow(sid, sessions[sid]?.tab ?? null, p.name, at).catch(fail);
    else void openProfileWindow(p.id, p.name, at).catch(fail);
  };
  const [collapsed, setCollapsed] = useState<string[]>(() => {
    try { return JSON.parse(localStorage.getItem("orbital.foldedGroups") ?? "[]"); } catch { return []; }
  });
  const fold = (name: string) => {
    const next = collapsed.includes(name) ? collapsed.filter((g) => g !== name) : [...collapsed, name];
    setCollapsed(next);
    try { localStorage.setItem("orbital.foldedGroups", JSON.stringify(next)); } catch { /* private mode */ }
  };
  // Dropping a server on another one in its group puts it there; far to the side opens it in a window.
  const tear = useTearOff(".sidebar-scroll", (id, at) => inWindow(id, at), "x", (id, over, after) => {
    const g = groups.find(([, list]) => list.some((p) => p.id === id));
    if (g) useServerOrder.getState().move(g[1].map((p) => p.id), id, over, after);
  });
  const copyValue = (what: string, value: string) => {
    void navigator.clipboard?.writeText(value).catch(() => {});
    useStore.getState().toast({ kind: "success", title: `${what} copied`, body: value });
  };
  const serverMenu = (e: React.MouseEvent, p: (typeof profiles)[number]) => {
    const sid = live[p.id];
    const cmd = sshCommand(p, profiles);
    openContextMenu(e, [
      { label: sid ? "Show" : "Connect", icon: sid ? Home : Plus, run: () => connect(p.id) },
      { label: "Open in new window", icon: AppWindow, run: () => inWindow(p.id) },
      "separator",
      { label: "Copy host", icon: SquareTerminal, run: () => copyValue("Host", p.host) },
      ...(p.username ? [{ label: "Copy username", icon: SquareTerminal, run: () => copyValue("Username", p.username) }] : []),
      ...(cmd ? [{ label: "Copy ssh command", icon: SquareTerminal, run: () => { void navigator.clipboard?.writeText(cmd).catch(() => {}); useStore.getState().toast({ kind: "success", title: "ssh command copied", body: cmd }); } }] : []),
      { label: "Edit…", icon: Pencil, run: () => setEditing(p) },
      ...(sid ? ["separator" as const, { label: "Disconnect", icon: Unplug, danger: true, run: () => disconnect(sid) }] : []),
    ]);
  };

  return (
    <aside className="sidebar">
      {/* The window's close/minimise/zoom buttons sit at the left of this bar. */}
      {/* The sidebar and back/forward buttons float over the left of this bar (NavButtons), so they stay put when the sidebar hides. */}
      <div className="sidebar-top" data-tauri-drag-region>
        <span className="spacer" data-tauri-drag-region />
        <button className="icon-btn" title={theme === "dark" ? "Switch to light mode" : "Switch to dark mode"} aria-label={theme === "dark" ? "Switch to light mode" : "Switch to dark mode"} onClick={() => setPref({ theme: theme === "dark" ? "light" : "dark" })}>
          {theme === "dark" ? <Sun size={15} /> : <Moon size={15} />}
        </button>
        <AddMenu />
      </div>
      {/* Back to the main page (recent servers, what's new); open connections stay open. */}
      <div className="sidebar-jump">
        <button title={`Jump to a server, tab or action (${KEYS.commandMenu})`} onClick={() => window.dispatchEvent(new Event(OPEN_COMMANDS))}>
          <Search size={14} /><span>Jump to…</span><kbd>{KEYS.commandMenu}</kbd>
        </button>
      </div>
      <div className="sidebar-home">
        <button className={`nav-item ${!globalView && !active ? "on" : ""}`} title="Main page: recent servers and what's new. Open servers stay connected." onClick={() => goTo(null)}>
          <Home size={15} /> Home
        </button>
      </div>
      <TagFilter />
      <div className="sidebar-scroll">
        {groups.length === 0 && <p className="faint" style={{ padding: "8px" }}>{profiles.length ? "No server has all the chosen tags." : "No servers yet."}</p>}
        {groups.map(([name, list]) => (
          <Animated key={name}>
            <button className={`group-name ${collapsed.includes(name) ? "folded" : ""}`} aria-expanded={!collapsed.includes(name)} onClick={() => fold(name)} title={collapsed.includes(name) ? "Show these servers" : "Fold this group"}>
              <ChevronDown size={12} className="group-chevron" />
              <span>{name}</span>
              <span className="group-count">{list.filter((p) => live[p.id]).length ? `${list.filter((p) => live[p.id]).length}/` : ""}{list.length}</span>
            </button>
            {list.filter((p) => !collapsed.includes(name) || activeProfile === p.id).map((p) => {
              const sid = live[p.id];
              return (
                <div
                  key={p.id}
                  className={`server ${activeProfile === p.id && !globalView ? "active" : ""} ${tear.ghost?.id === p.id ? "dragging" : ""} ${tear.ghost?.over?.id === p.id ? (tear.ghost.over.after ? "drop-after" : "drop-before") : ""}`}
                  onClick={() => connect(p.id)}
                  onDoubleClick={() => setEditing(p)}
                  onContextMenu={(e) => serverMenu(e, p)}
                  data-tear-id={p.id}
                  data-order-group={name}
                  {...tear.handlers}
                  title={`${p.username}@${p.host}:${p.port}`}
                >
                  <ServerAvatar name={p.name} colour={p.color}>{sid ? <HealthDot sid={sid} /> : <span className="dot" />}</ServerAvatar>
                  <div style={{ minWidth: 0 }}>
                    <div className="name">{p.name}</div>
                    {sid && <HealthReason sid={sid} />}
                    <div className="addr">
                      {(p.protocol ?? "sftp") !== "sftp" && <span className="proto">{PROTOCOL_NAMES[p.protocol].replace(" (HTTPS)", "S")}</span>}
                      {p.protocol === "s3" ? p.initialPath || p.host : <>{p.username}@{p.host}{p.port !== 22 && (p.protocol ?? "sftp") === "sftp" ? `:${p.port}` : ""}</>}
                      {p.jumpProfileId && <span className="faint"> via {profiles.find((j) => j.id === p.jumpProfileId)?.name ?? "jump host"}</span>}
                    </div>
                  </div>
                  {connecting[p.id] ? (
                    <Loader2 size={14} className="spin faint" />
                  ) : (
                    <div className="row-actions">
                      {sshCommand(p, profiles) && (
                        <button className="icon-btn" aria-label="Copy ssh command" title={`Copy: ${sshCommand(p, profiles)}`} onClick={(e) => {
                          e.stopPropagation();
                          const cmd = sshCommand(p, profiles)!;
                          void navigator.clipboard?.writeText(cmd).catch(() => {});
                          useStore.getState().toast({ kind: "success", title: "ssh command copied", body: cmd });
                        }}>
                          <SquareTerminal size={13} />
                        </button>
                      )}
                      <button className="icon-btn" aria-label="Edit server" title="Edit" onClick={(e) => { e.stopPropagation(); setEditing(p); }}>
                        <Pencil size={13} />
                      </button>
                      {sid && (
                        <button className="icon-btn" aria-label="Disconnect" title="Disconnect" onClick={(e) => { e.stopPropagation(); disconnect(sid); }}>
                          <Unplug size={13} />
                        </button>
                      )}
                    </div>
                  )}
                </div>
              );
            })}
          </Animated>
        ))}
      </div>
      <div className="sidebar-foot" onContextMenu={(e) => {
        const b = (e.target as Element).closest<HTMLElement>("[data-page]");
        const page = b?.dataset.page;
        if (!page || !(PAGES as readonly string[]).includes(page)) return;
        openContextMenu(e, [{ label: "Open in new window", icon: AppWindow, run: () => void openPageWindow(page as GlobalPage, b!.dataset.pageName ?? "Orbital").catch((err) => useStore.getState().toast({ kind: "error", title: "Couldn't open a window", body: asApiError(err).message })) }]);
      }}>
        <JobsMenu />
        <button title={rail ? "Changes" : undefined} className={`nav-item ${globalView === "changes" ? "on" : ""}`} data-page="changes" data-page-name="Changes" onClick={() => setGlobalView("changes")}>
          <Sparkles size={15} /> Changes
        </button>
        <button title={rail ? "Domains" : undefined} className={`nav-item ${globalView === "domains" ? "on" : ""}`} data-page="domains" data-page-name="Domains" onClick={() => setGlobalView("domains")}>
          <Globe size={15} /> Domains
        </button>
        <button title={rail ? "Activity log" : undefined} className={`nav-item ${globalView === "activity" ? "on" : ""}`} data-page="activity" data-page-name="Activity log" onClick={() => setGlobalView("activity")}>
          <Activity size={15} /> Activity log
        </button>
        <button title={rail ? "Snippets" : undefined} className={`nav-item ${globalView === "snippets" ? "on" : ""}`} data-page="snippets" data-page-name="Snippets" onClick={() => setGlobalView("snippets")}>
          <SquareCode size={15} /> Snippets
        </button>
        <button title={rail ? "Security" : undefined} className={`nav-item ${globalView === "knownHosts" ? "on" : ""}`} data-page="knownHosts" data-page-name="Security" onClick={() => setGlobalView("knownHosts")}>
          <KeyRound size={15} /> Security
        </button>
        <button title={rail ? "Settings" : undefined} className={`nav-item ${globalView === "settings" ? "on" : ""}`} data-page="settings" data-page-name="Settings" onClick={() => setGlobalView("settings")}>
          <Settings size={15} /> Settings
        </button>
        <button title={rail ? "Handbook" : undefined} className={`nav-item ${globalView === "handbook" ? "on" : ""}`} data-page="handbook" data-page-name="Handbook" onClick={() => setGlobalView("handbook")}>
            <BookOpen size={15} /> Handbook
        </button>
        <div className="nav-pair">
          <button title={rail ? "Help" : undefined} className={`nav-item ${globalView === "help" ? "on" : ""}`} data-page="help" data-page-name="Help" onClick={() => setGlobalView("help")}>
            <LifeBuoy size={15} /> Help
          </button>
          <button title={rail ? "Feedback" : undefined} className={`nav-item ${globalView === "feedback" ? "on" : ""}`} data-page="feedback" data-page-name="Feedback" onClick={() => setGlobalView("feedback")}>
            <MessageSquare size={15} /> Feedback
          </button>
        </div>
      </div>
      {createPortal(<TearGhost ghost={tear.ghost} label={tear.ghost ? profiles.find((x) => x.id === tear.ghost!.id)?.name ?? "" : ""} />, document.body)}
    </aside>
  );
}

/**
 * Sidebar toggle and back/forward, next to the window buttons. Drawn once, at a
 * fixed place, whether the sidebar is shown or hidden, so they never move.
 */
export function NavButtons() {
  const { navBack, navFwd, goBack, goForward } = useStore();
  const hidden = useSettings((x) => x.sidebarHidden);
  const setPref = useSettings((x) => x.set);
  return (
    <div className="float-nav">
      <button className="icon-btn" title={`${hidden ? "Show" : "Hide"} sidebar (${KEYS.sidebar})`} aria-label={hidden ? "Show sidebar" : "Hide sidebar"} onClick={() => setPref({ sidebarHidden: !hidden })}>
        {hidden ? <PanelLeftOpen size={16} /> : <PanelLeftClose size={16} />}
      </button>
      <button className="icon-btn" title={`Back (${KEYS.back}${isMac ? " or swipe right with two fingers" : ""})`} aria-label="Back" disabled={navBack.length === 0} onClick={goBack}><ChevronLeft size={17} /></button>
      <button className="icon-btn" title={`Forward (${KEYS.forward})`} aria-label="Forward" disabled={navFwd.length === 0} onClick={goForward}><ChevronRight size={17} /></button>
    </div>
  );
}

/** "+" at the top of the sidebar: add a server by hand or import from ~/.ssh/config. */
function AddMenu() {
  const { setEditing, setImportingSsh } = useStore();
  const offerImport = useOfferSshImport();
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const away = (e: MouseEvent) => !ref.current?.contains(e.target as Node) && setOpen(false);
    const esc = (e: KeyboardEvent) => e.key === "Escape" && setOpen(false);
    window.addEventListener("mousedown", away);
    window.addEventListener("keydown", esc);
    return () => {
      window.removeEventListener("mousedown", away);
      window.removeEventListener("keydown", esc);
    };
  }, [open]);
  const pick = (f: () => void) => () => {
    setOpen(false);
    f();
  };
  return (
    <div className="menu-anchor" ref={ref}>
      <button className="icon-btn" title="Add server" aria-label="Add server" aria-haspopup="menu" aria-expanded={open} onClick={() => setOpen(!open)}>
        <Plus size={16} />
      </button>
      {open && (
        <div className="menu flip add-menu" role="menu">
          <button role="menuitem" className="menu-item" onClick={pick(() => setEditing("new"))}>
            <Plus size={14} /><span className="menu-name">Add server…</span><span className="state">{KEYS.newServer}</span>
          </button>
          <button role="menuitem" className="menu-item" onClick={pick(() => void openBlankWindow().catch((err) => useStore.getState().toast({ kind: "error", title: "Couldn't open a window", body: asApiError(err).message })))}>
            <AppWindow size={14} /><span className="menu-name">New window<small>Another Orbital window, like a browser's</small></span>
          </button>
          {offerImport && (
            <button role="menuitem" className="menu-item" onClick={pick(() => setImportingSsh(true))}>
              <FileInput size={14} /><span className="menu-name">Import from ~/.ssh/config…<small>Pick hosts, jump hosts included</small></span>
            </button>
          )}
        </div>
      )}
    </div>
  );
}

/** A connected server's status dot: green when all is well, the warning or alarm colour when something needs attention. */
function HealthDot({ sid }: { sid: string }) {
  const h = useSessionHealth(sid);
  const what = h.level === "ok" ? "Connected; all looks fine" : h.level === "unknown" ? "Connected" : h.reasons.join("\n");
  return <span className={`dot live health-${h.level}`} title={what} aria-label={what} />;
}

/** The first reason, under the server's name, while something needs attention. */
function HealthReason({ sid }: { sid: string }) {
  const h = useSessionHealth(sid);
  if (h.level !== "warn" && h.level !== "bad") return null;
  return (
    <div className={`health-reason ${h.level}`} title={h.reasons.join("\n")}>
      {h.reasons[0]}{h.reasons.length > 1 ? ` +${h.reasons.length - 1}` : ""}
    </div>
  );
}
