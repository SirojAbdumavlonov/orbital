import { useKeymap } from "../lib/keymap";
import { createPortal } from "react-dom";
import { groupPath, groupTree, serversUnder, type GroupNode } from "../lib/groups";
import { addGroup, deleteGroup, moveGroup, moveServer, useGroupFolders } from "../lib/groupFolders";
import { groupHidden, serverHidden, useHiddenServers, withGroupShown } from "../lib/hiddenServers";
import { GroupDialog, type GroupAsk } from "./GroupDialog";
import { PROTOCOL_NAMES } from "./ProfileDialog";
import { ServerAvatar } from "./ServerAvatar";
import { OPEN_COMMANDS } from "../lib/commands";
import { useOfferSshImport } from "../lib/sshImportable";
import { Animated } from "./ui";
import { JobsMenu } from "./JobsMenu";
import { NoticesMenu } from "./NoticesMenu";
import { Activity, AppWindow, BookOpen, FolderInput, FolderPlus, Trash2, SquareCode, ChevronDown, Copy, ChevronLeft, ChevronRight, Ellipsis, Eye, EyeOff, FileInput, Globe, Home, KeyRound, LifeBuoy, Loader2, type LucideIcon, MessageSquare, Moon, PanelLeftClose, PanelLeftOpen, Pencil, Plus, Search, Settings, Sparkles, SquareTerminal, Sun, Unplug, Radar } from "lucide-react";
import { isMac, KEYS } from "../lib/platform";
import { useResolvedTheme, useSettings } from "../lib/settings";
import { useEffect, useMemo, useRef, useState, Fragment, type CSSProperties } from "react";
import { api, asApiError } from "../lib/api";
import { openBlankWindow, openPageWindow, openProfileWindow, openServerWindow, PAGES, type GlobalPage } from "../lib/windows";
import { Point, useTearOff } from "../lib/tearOff";
import { applyOrder, useServerOrder } from "../lib/serverOrder";
import { openContextMenu, openMenuFrom, TearGhost, useMenuOpen } from "./ContextMenu";
import { WorkspaceNav } from "./WorkspaceNav";
import { sshCommand } from "../lib/sshCommand";
import { useTags, withTags } from "../lib/tags";
import { TagFilter } from "./TagFilter";
import { goTo, useStore, useStoreKeys } from "../store";
import { useSessionHealth } from "../lib/health";

interface FootPage { page: GlobalPage; name: string; icon: LucideIcon }
/** The pages kept in sight at the bottom, and the ones under More. */
const FOOT_PAGES: FootPage[] = [
  { page: "activity", name: "Activity log", icon: Activity },
  { page: "domains", name: "Domains", icon: Globe },
  { page: "snippets", name: "Snippets", icon: SquareCode },
  { page: "settings", name: "Settings", icon: Settings },
];
const MORE_PAGES: FootPage[] = [
  { page: "knownHosts", name: "Security", icon: KeyRound },
  { page: "changes", name: "Changes", icon: Sparkles },
  { page: "handbook", name: "Handbook", icon: BookOpen },
  { page: "help", name: "Help", icon: LifeBuoy },
  { page: "feedback", name: "Feedback", icon: MessageSquare },
];

export function Sidebar() {
  useKeymap((k) => k.map); // its shortcut labels follow Settings
  const { profiles, sessions, active, connecting, connect, disconnect, setEditing, globalView, setGlobalView, wsShown } = useStoreKeys("profiles", "sessions", "active", "connecting", "connect", "disconnect", "setEditing", "globalView", "setGlobalView", "wsShown");
  const live = useMemo(() => {
    const m: Record<string, string> = {};
    for (const s of Object.values(sessions)) m[s.profile.id] = s.info.id;
    return m;
  }, [sessions]);
  const tagsBy = useTags((x) => x.byProfile);
  const chosenTags = useTags((x) => x.chosen);
  const order = useServerOrder((x) => x.order);
  const folders = useGroupFolders((x) => x.folders);
  const shownProfiles = useMemo(() => applyOrder(withTags(profiles, tagsBy, chosenTags), order), [profiles, tagsBy, chosenTags, order]);
  // Empty groups are left out while a tag filter is on: they can't match it.
  const hiddenGroups = useHiddenServers((x) => x.groups);
  const hiddenServers = useHiddenServers((x) => x.servers);
  const saveHidden = useHiddenServers((x) => x.save);
  const [showHidden, setShowHidden] = useState(false);
  // A hidden server is still listed while it is connected: you need to get back to it.
  const away = useMemo(() => {
    const h = { groups: hiddenGroups, servers: hiddenServers };
    return new Set(shownProfiles.filter((p) => serverHidden(p, h) && !live[p.id] && !connecting[p.id]).map((p) => p.id));
  }, [shownProfiles, hiddenGroups, hiddenServers, live, connecting]);
  const tree = useMemo(() => groupTree(
    showHidden ? shownProfiles : shownProfiles.filter((p) => !away.has(p.id)),
    chosenTags.length ? [] : showHidden ? folders : folders.filter((f) => !groupHidden(f, hiddenGroups)),
  ), [shownProfiles, away, showHidden, folders, hiddenGroups, chosenTags]);
  const anyHidden = away.size > 0 || (!chosenTags.length && folders.some((f) => groupHidden(f, hiddenGroups)));
  const hide = (name: string, next: { groups?: string[]; servers?: string[] }, connected: boolean) => {
    const before = { groups: hiddenGroups, servers: hiddenServers };
    saveHidden(next);
    useStore.getState().toast({
      kind: "success",
      title: `“${name}” hidden`,
      body: connected ? "Connected servers stay in the list until you disconnect them." : "“Show hidden” at the end of the list brings it back.",
      action: { label: "Undo", run: () => saveHidden(before) },
    });
  };
  const hideGroup = (path: string) => hide(path.slice(path.lastIndexOf("/") + 1), { groups: [...hiddenGroups, path] }, profiles.some((p) => live[p.id] && groupHidden(groupPath(p.groupName), [path])));
  const [ask, setAsk] = useState<GroupAsk | null>(null);
  const paths = useMemo(() => {
    const out: string[] = [];
    const walk = (n: GroupNode) => { if (n.path) out.push(n.path); n.children.forEach(walk); };
    groupTree(profiles, folders).forEach(walk);
    return out;
  }, [profiles, folders]);
  const activeProfile = active ? sessions[active]?.profile.id : null;
  const theme = useResolvedTheme();
  const setPref = useSettings((x) => x.set);
  const rail = useSettings((x) => x.sidebarHidden);
  const moreRef = useRef<HTMLButtonElement>(null);
  const moreOpen = useMenuOpen(moreRef);
  const morePage = MORE_PAGES.find((p) => p.page === globalView);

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
    if (over.startsWith("group:")) return void moveServer(id, over.slice(6));
    const group = groupPath(profiles.find((p) => p.id === id)?.groupName);
    useServerOrder.getState().move(shownProfiles.filter((p) => groupPath(p.groupName) === group).map((p) => p.id), id, over, after);
  });
  const groupMenu = (e: React.MouseEvent, path: string) => openContextMenu(e, path
    ? [
        { label: "New group inside…", icon: FolderPlus, run: () => setAsk({ kind: "new", inside: path }) },
        { label: "Rename or move…", icon: Pencil, run: () => setAsk({ kind: "rename", path }) },
        groupHidden(path, hiddenGroups)
          ? { label: "Show group in sidebar", icon: Eye, run: () => saveHidden({ groups: withGroupShown(hiddenGroups, path) }) }
          : { label: "Hide group", icon: EyeOff, run: () => hideGroup(path) },
        "separator",
        { label: "Delete group (keeps servers)", icon: Trash2, danger: true, run: () => void deleteGroup(path) },
      ]
    : [{ label: "New group…", icon: FolderPlus, run: () => setAsk({ kind: "new", inside: "" }) }]);
  const copyValue = (what: string, value: string) => {
    void navigator.clipboard?.writeText(value).catch(() => {});
    useStore.getState().toast({ kind: "success", title: `${what} copied`, body: value });
  };
  // A copy of the server's settings, opened to be changed. Passwords stay with the original.
  const duplicate = async (id: string) => {
    const { toast, loadProfiles } = useStore.getState();
    try {
      const copy = await api.duplicateProfile(id);
      await loadProfiles();
      setEditing(copy);
      toast({ kind: "success", title: `“${copy.name}” added`, body: "Saved passwords and agent forwarding aren't copied." });
    } catch (e) {
      toast({ kind: "error", title: "Couldn't duplicate the server", body: asApiError(e).message });
    }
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
      { label: "Duplicate", icon: Copy, run: () => void duplicate(p.id) },
      { label: "Move to group…", icon: FolderInput, run: () => setAsk({ kind: "move", id: p.id, name: p.name, current: groupPath(p.groupName) }) },
      serverHidden(p, { groups: hiddenGroups, servers: hiddenServers })
        // In a hidden group, the group has to show as well.
        ? { label: groupHidden(groupPath(p.groupName), hiddenGroups) ? "Show group in sidebar" : "Show in sidebar", icon: Eye, run: () => saveHidden({ groups: withGroupShown(hiddenGroups, groupPath(p.groupName)), servers: hiddenServers.filter((x) => x !== p.id) }) }
        : { label: "Hide from sidebar", icon: EyeOff, run: () => hide(p.name, { servers: [...hiddenServers, p.id] }, !!sid) },
      ...(sid ? ["separator" as const, { label: "Disconnect", icon: Unplug, danger: true, run: () => disconnect(sid) }] : []),
    ]);
  };

  // A group: its heading, the groups inside it, then its own servers.
  const renderGroup = (n: GroupNode, depth: number): React.ReactNode => {
    const key = n.path || n.name;
    const folded = collapsed.includes(key);
    const all = serversUnder(n);
    const connected = all.filter((p) => live[p.id]).length;
    return (
      <Animated>
        <button
          className={`group-name ${folded ? "folded" : ""} ${n.path && groupHidden(n.path, hiddenGroups) ? "away" : ""} ${tear.ghost?.over?.id === `group:${n.path}` ? "drop-into" : ""}`}
          style={{ "--depth": depth } as CSSProperties}
          aria-expanded={!folded}
          onClick={() => fold(key)}
          onContextMenu={(e) => groupMenu(e, n.path)}
          data-drop-group={n.path}
          title={folded ? "Show these servers" : "Fold this group"}
        >
          <ChevronDown size={12} className="group-chevron" />
          <span>{n.name}</span>
          <span className="group-count">{connected ? `${connected}/` : ""}{all.length}</span>
        </button>
        {!folded && n.children.map((c) => <Fragment key={c.path}>{renderGroup(c, depth + 1)}</Fragment>)}
        {n.servers.filter((p) => !folded || activeProfile === p.id).map((p) => {
          const sid = live[p.id];
          return (
            <div
              key={p.id}
              className={`server ${away.has(p.id) ? "away" : ""} ${activeProfile === p.id && !globalView && !wsShown ? "active" : ""} ${tear.ghost?.id === p.id ? "dragging" : ""} ${tear.ghost?.over?.id === p.id ? (tear.ghost.over.after ? "drop-after" : "drop-before") : ""}`}
              onClick={() => connect(p.id)}
              onDoubleClick={() => setEditing(p)}
              onContextMenu={(e) => serverMenu(e, p)}
              data-tear-id={p.id}
              data-order-group={`in:${n.path}`}
              {...tear.handlers}
              style={{ "--depth": depth } as CSSProperties}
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
    );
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
        <AddMenu onNewGroup={() => setAsk({ kind: "new", inside: "" })} />
      </div>
      {/* Back to the main page (recent servers, what's new); open connections stay open. */}
      <div className="sidebar-jump">
        <button title={`Jump to a server, tab or action (${KEYS.commandMenu})`} onClick={() => window.dispatchEvent(new Event(OPEN_COMMANDS))}>
          <Search size={14} /><span>Jump to…</span><kbd>{KEYS.commandMenu}</kbd>
        </button>
      </div>
      <div className="sidebar-home">
        <button className={`nav-item ${!globalView && !active && !wsShown ? "on" : ""}`} title="Main page: recent servers and what's new. Open servers stay connected." onClick={() => goTo(null)}>
          <Home size={15} /> Home
        </button>
      </div>
      {!rail && <WorkspaceNav />}
      <TagFilter />
      <div className="sidebar-scroll">
        {tree.length === 0 && <p className="faint" style={{ padding: "8px" }}>{!profiles.length ? "No servers yet." : anyHidden ? "All servers here are hidden." : "No server has all the chosen tags."}</p>}
        {tree.map((n) => <Fragment key={n.path}>{renderGroup(n, 0)}</Fragment>)}
        {anyHidden && (
          <button className="nav-item hidden-toggle" aria-pressed={showHidden} title={showHidden ? "Hide them again" : "Show hidden servers and groups"} onClick={() => setShowHidden(!showHidden)}>
            {showHidden ? <EyeOff size={14} /> : <Eye size={14} />} {showHidden ? "Hide them again" : "Show hidden"}
            {!showHidden && away.size > 0 && <small>{away.size}</small>}
          </button>
        )}
      </div>
      <div className="sidebar-foot" onContextMenu={(e) => {
        const b = (e.target as Element).closest<HTMLElement>("[data-page]");
        const page = b?.dataset.page;
        if (!page || !(PAGES as readonly string[]).includes(page)) return;
        openContextMenu(e, [{ label: "Open in new window", icon: AppWindow, run: () => void openPageWindow(page as GlobalPage, b!.dataset.pageName ?? "Orbital").catch((err) => useStore.getState().toast({ kind: "error", title: "Couldn't open a window", body: asApiError(err).message })) }]);
      }}>
        <JobsMenu />
        {FOOT_PAGES.map((p) => (
          <button key={p.page} title={rail ? p.name : undefined} className={`nav-item ${globalView === p.page ? "on" : ""}`} data-page={p.page} data-page-name={p.name} onClick={() => setGlobalView(p.page)}>
            <p.icon size={15} /> {p.name}
          </button>
        ))}
        <NoticesMenu />
        {/* Right-clicking it, while one of its pages is shown, offers that page in a window like the others. */}
        <button ref={moreRef} title={rail ? "More" : undefined} className={`nav-item ${morePage || moreOpen ? "on" : ""}`} data-nav="more" data-page={morePage?.page} data-page-name={morePage?.name}
          aria-haspopup="menu" aria-expanded={moreOpen}
          onClick={(e) => openMenuFrom(e.currentTarget, MORE_PAGES.map((p) => ({ label: p.name, icon: p.icon, on: globalView === p.page, run: () => setGlobalView(p.page) })))}>
          <Ellipsis size={15} /> More
        </button>
      </div>
      {ask && <GroupDialog ask={ask} paths={paths} onClose={() => setAsk(null)} onDone={(path) => {
        if (ask.kind === "new") addGroup(path);
        else if (ask.kind === "rename") void moveGroup(ask.path, path);
        else void moveServer(ask.id, path);
      }} />}
      {createPortal(<TearGhost ghost={tear.ghost} label={tear.ghost ? profiles.find((x) => x.id === tear.ghost!.id)?.name ?? "" : ""} />, document.body)}
    </aside>
  );
}

/**
 * Sidebar toggle and back/forward, next to the window buttons. Drawn once, at a
 * fixed place, whether the sidebar is shown or hidden, so they never move.
 */
export function NavButtons() {
  const { navBack, navFwd, goBack, goForward } = useStoreKeys("navBack", "navFwd", "goBack", "goForward");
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
function AddMenu({ onNewGroup }: { onNewGroup: () => void }) {
  const { setEditing, setImportingSsh } = useStoreKeys("setEditing", "setImportingSsh");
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
          <button role="menuitem" className="menu-item" onClick={pick(onNewGroup)}>
            <FolderPlus size={14} /><span className="menu-name">New group…<small>A folder for servers, and for more groups</small></span>
          </button>
          <button role="menuitem" className="menu-item" onClick={pick(() => void openBlankWindow().catch((err) => useStore.getState().toast({ kind: "error", title: "Couldn't open a window", body: asApiError(err).message })))}>
            <AppWindow size={14} /><span className="menu-name">New window<small>Another Orbital window, like a browser's</small></span>
          </button>
          <button role="menuitem" className="menu-item" onClick={pick(() => useStore.getState().setFindingServers(true))}>
            <Radar size={14} /><span className="menu-name">Find my servers…<small>From Tailscale, or a Proxmox server</small></span>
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
