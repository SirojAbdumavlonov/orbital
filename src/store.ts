import { dock, keysOf, prune, type Layout } from "./lib/termLayout";
import { canRetryPassword } from "./lib/connectHelp";
import { preloadEditor } from "./lib/editorLoader";
import type { TermLaunch, ProfileInput } from "./lib/api";
import { useTags } from "./lib/tags";
import { toast as sonner } from "sonner";
import { tr } from "./i18n/translate";
import { useSettings } from "./lib/settings";
import { lastFolder, startFolder } from "./lib/startFolder";
import { create } from "zustand";
import { useShallow } from "zustand/react/shallow";
import { api, asApiError, ApiError, ConnectOpts, DetectedTool, Profile, SessionInfo, Validator , noteReplaced, setNotConnectedHandler, setReconnector } from "./lib/api";
import { nextTry, onScreen, onWindowSelected, windowSelected } from "./lib/onScreen";
import { usePanes } from "./lib/panes";
import { movePage } from "./lib/pageMotion";
import { forgetKept, restoreKept, takeKept } from "./lib/kept";
import { forgetMetrics, moveMetrics } from "./lib/liveMetrics";
import { sameMachine } from "./lib/sameMachine";
import { profilesOf, useWorkspaces } from "./lib/workspaces";
import { useNotices } from "./lib/notices";
import { orderTabs, useTabOrder } from "./lib/tabStrip";
import { forgetVisits, noteVisit, tabAfterClose, visitsOf } from "./lib/tabHistory";

/** Built-in tabs, plus one `tool:<id>` tab per piece of detected software the user opened. */
/** SFTP sessions are full SSH servers; FTP, WebDAV and S3 offer files only. */
export const isSsh = (s: { info: { protocol?: string } }) => (s.info.protocol ?? "sftp") === "sftp";

export type Tab = "files" | "services" | "monitor" | "terminal" | "activity" | `tool:${string}`;

/** Tabs offered on every server, whatever software it runs. */
export const ALWAYS_TOOLS = ["setup", "checkup", "timeline", "alerts", "notes", "logins", "requests", "stacks", "agent", "updates", "cleanup", "backups", "deploy", "logs", "tunnels", "ports", "network", "caches", "users", "sudo", "sshkeys", "secaudit", "kernel", "processes", "disks", "packages", "system", "confighistory", "compare", "whydown", "statuspage", "aisessions"];

export interface OpenFile {
  path: string;
  content: string;
  original: string;
  mtime: number | null;
  writable: boolean;
  validator: Validator | null;
}

export interface TermTab {
  key: string;
  title: string;
  cwd: string | null;
  /** Runs as root through sudo. */
  root: boolean;
  /** What it runs: a shell (default), a tmux session or a container's shell. */
  launch?: TermLaunch;
  /** Typed into the shell once it is open (from a saved layout). */
  startCmd?: string;
}

export interface SessionState {
  /** Names this server's pages on screen. A reconnect changes the session id but not this, so its terminals stay as they are. */
  uiKey: string;
  /** Shown in this window but opened by another one (same connection): closing it here leaves it connected. */
  attached?: boolean;
  info: SessionInfo;
  profile: Profile;
  tab: Tab;
  cwd: string;
  files: OpenFile[];
  activeFile: string | null;
  terminals: TermTab[];
  activeTerminal: string | null;
  /** Which terminals are on screen together and where (dragged into place); null shows only the active one. */
  termLayout?: Layout | null;
  lost: boolean;
  /** Lost, and connecting again needs an answer (a password, a new host key): Orbital waits for Reconnect. */
  needsUser?: boolean;
  /** Software found on the server; null until the first detection finishes. */
  tools: DetectedTool[] | null;
  /** Ids of the tool tabs that are open, in order. Remembered per server. */
  toolTabs: string[];
  /** Domains handed from the nginx tab to the certificates tab's "new certificate" form. */
  certDomains?: string[] | null;
  /** The tool tab showing the editor beside itself (files opened from that tab), if any. */
  editorDock?: Tab | null;
  /** A folder shown beside a tool tab (opened from that tab), instead of switching to Files. */
  folderDock?: { tab: Tab; path: string } | null;
  /** The server's settings changed after connecting; a reconnect applies them. */
  stale?: boolean;
}

/** Where the user is: a server's tab, a global page, or the start page. */
/** A place to go back to: a server's tab (and, in Files, the folder) or a global page. */
export type Loc = { sid: string; tab: Tab; cwd?: string } | { global: NonNullable<State["globalView"]> } | null;

/** Software with its own tab view (the rest get the generic one). */
export const DEDICATED_TOOLS = ["podman", "setup", "checkup", "timeline", "agent", "updates", "cleanup", "docker", "nginx", "ufw", "firewalld", "fail2ban", "certbot", "sshd", "ports", "postgresql", "mysql", "mongodb", "redis", "memcached", "caches", "apache", "haproxy", "users", "cron", "deploy", "logs", "tunnels", "network", "sshkeys", "sudo", "backups", "notes", "stacks", "logins", "secaudit", "kernel", "processes", "disks", "packages", "system", "confighistory", "compare", "whydown", "statuspage", "aisessions"];

/** Profile fields that only take effect on a new connection. */
const CONNECTION_FIELDS = ["host", "port", "username", "authMethod", "keyPath", "sudoMode", "initialPath", "jumpProfileId"] as const;
export function connectionChanged(a: Profile, b: Profile): boolean {
  return CONNECTION_FIELDS.some((k) => (a[k] ?? null) !== (b[k] ?? null));
}

export type Prompt =
  // `profileId` is the server being connected to; `opts` is what has been
  // collected so far (secrets typed for earlier hops), carried into the retry.
  | { type: "hostkey"; profileId: string; host: string; port: number; algorithm: string; fingerprint: string; opts?: ConnectOpts }
  | { type: "mismatch"; profileId: string; host: string; port: number; expected: string; actual: string }
  // `forProfileId` is the hop that needs the secret: the server itself or one of its jump hosts.
  | { type: "credentials"; profileId: string; forProfileId: string; what: string; user: string; host: string; error?: string; opts?: ConnectOpts }
  // The server's own question (a one-time code); the answer is used once and never saved.
  | { type: "code"; profileId: string; forProfileId: string; question: string; user: string; host: string; error?: string; opts?: ConnectOpts; /** The PIN of a security key on this computer, not a question from the server. */ securityKey?: boolean }
  // Nothing more to ask: what went wrong with `forProfileId` (the server or a jump host) and what to try.
  | { type: "failed"; profileId: string; forProfileId: string; error: ApiError };

export interface Toast {
  id: number;
  kind: "info" | "success" | "error";
  title: string;
  body?: string;
  action?: { label: string; run: () => void };
}

interface State {
  profiles: Profile[];
  /** The server list has been read once (session restore waits for it). */
  profilesLoaded: boolean;
  sessions: Record<string, SessionState>;
  order: string[];
  active: string | null;
  connecting: Record<string, boolean>;
  prompt: Prompt | null;
  editing: Profile | "new" | null;
  /** The "Import from ~/.ssh/config" dialog is open. */
  importingSsh: boolean;
  /** The "Find my servers" dialog is open. */
  findingServers: boolean;
  /** What is already filled in when "Add server" opens. */
  newServer: Partial<ProfileInput> | null;
  globalView: "activity" | "knownHosts" | "settings" | "domains" | "uptime" | "snippets" | "changes" | "help" | "handbook" | "feedback" | "recordings" | "tls" | null;
  /** The workspace on screen (ids in lib/workspaces.ts), or null. Any move to a server or page closes it from view. */
  wsShown: string | null;
  /** Back and forward history, like a browser. */
  navBack: Loc[];
  navFwd: Loc[];
  /** Asked after saving changed settings of a connected server. */
  reconnectAsk: string | null;
  /** Server the "New website" dialog is open for. */
  newWebsite: string | null;
  /** New website opened for an app on this port (Apps → Publish): starts as a proxy to it. */
  newWebsitePort: number | null;
  newWebsiteRoot: string | null;
  /** That folder holds a one-page app: every address opens its index.html. */
  newWebsiteSpa: boolean;
  /** "Put my project online" is open for this session. */
  putOnline: string | null;
  /** Session whose Files tab should open "Send to server" (from ⌘K). */
  sendRequest: string | null;
  /** A line for the editor to go to, once it shows that file (search results). */
  gotoLine: { sid: string; path: string; line: number } | null;
  /** Bumped when a website was created, so the nginx view reads its config again. */
  websiteRev: number;

  loadProfiles(): Promise<void>;
  goBack(): void;
  goForward(): void;
  /** Close and reopen a server's connection, keeping the tab the user was on. */
  /** A new connection to the same server, keeping the tab, folder, selections and an open New website dialog. Returns the new session id. */
  reconnect(sessionId: string): Promise<string | null>;
  /** On launch: reopen the servers you had open, where you were; returns the names that couldn't be reopened. */
  restoreSessions(places: SavedPlace[], activeProfileId: string | null): Promise<string[]>;
  /** After a dropped connection: reconnect without a question and without moving the user (a few tries, or after these waits in ms); the new id, or null. Only for a server on screen in the selected window. */
  quietReconnect(sessionId: string, waits?: number[]): Promise<string | null>;
  /** After a profile was saved: mark its sessions for reconnect if connection settings changed. */
  profileSaved(before: Profile | null, after: Profile, secretsChanged: boolean): "reconnect" | "none";
  setReconnectAsk(sessionId: string | null): void;
  renameTerminal(sessionId: string, key: string, title: string): void;
  connect(profileId: string, opts?: ConnectOpts): Promise<void>;
  disconnect(sessionId: string): Promise<void>;
  /** Show a session another window opened (this window was opened for it). */
  attachSession(sessionId: string, tab: string | null): Promise<void>;
  setActive(sessionId: string): void;
  setTab(sessionId: string, tab: Tab): void;
  patch(sessionId: string, p: Partial<SessionState> | ((s: SessionState) => Partial<SessionState>)): void;
  /** Open a shell. `asRoot` defaults to the "terminals as root" setting when this server has sudo. */
  openTerminal(sessionId: string, cwd?: string | null, asRoot?: boolean, launch?: TermLaunch, startCmd?: string, background?: boolean): void;
  closeTerminal(sessionId: string, key: string): void;
  detectTools(sessionId: string): Promise<void>;
  openTool(sessionId: string, toolId: string): void;
  closeTool(sessionId: string, toolId: string): void;
  /** Open a remote file in the editor: beside a tool tab when opened from one, otherwise in Files. */
  /** `line`: scrolled to and selected once the editor shows the file. */
  openFile(sessionId: string, path: string, line?: number): Promise<void>;
  /** Show a remote folder: beside a tool tab when called from one, otherwise in Files. */
  showFolder(sessionId: string, path: string): void;
  setPrompt(p: Prompt | null): void;
  toast(t: Omit<Toast, "id">): void;
  dismiss(id: number): void;
  setEditing(p: Profile | "new" | null, newServer?: Partial<ProfileInput>): void;
  setFindingServers(findingServers: boolean): void;
  setImportingSsh(open: boolean): void;
  setGlobalView(v: State["globalView"]): void;
  showWorkspace(id: string | null): void;
  setNewWebsite(sessionId: string | null, port?: number, root?: string, spa?: boolean): void;
  setPutOnline(sessionId: string | null): void;
}

const toolTabsKey = (profileId: string) => `orbital.toolTabs.${profileId}`;
function loadToolTabs(profileId: string): string[] | null {
  try {
    const v = JSON.parse(localStorage.getItem(toolTabsKey(profileId)) ?? "null");
    // "Search logs" is now part of Logs.
    return Array.isArray(v) ? [...new Set(v.filter((x) => typeof x === "string").map((x) => (x === "logsearch" ? "logs" : x)))] : null;
  } catch {
    return null;
  }
}
function saveToolTabs(profileId: string, ids: string[]) {
  try {
    localStorage.setItem(toolTabsKey(profileId), JSON.stringify(ids));
  } catch {
    /* private mode or full: tabs just won't be remembered */
  }
}

let termSeq = 0;

export const useStore = create<State>((set, get) => ({
  profiles: [],
  profilesLoaded: false,
  sessions: {},
  order: [],
  active: null,
  connecting: {},
  prompt: null,
  editing: null,
  importingSsh: false,
  findingServers: false,
  newServer: null,
  globalView: null,
  wsShown: null,
  newWebsite: null,
  newWebsitePort: null,
  newWebsiteRoot: null,
  newWebsiteSpa: false,
  putOnline: null,
  sendRequest: null,
  gotoLine: null,
  websiteRev: 0,
  navBack: [],
  navFwd: [],
  reconnectAsk: null,

  goBack() {
    const { navBack, navFwd } = get();
    for (let i = navBack.length - 1; i >= 0; i--) {
      if (!reachable(navBack[i])) continue;
      const here = currentLoc(get());
      movePage(here, navBack[i], "back");
      navigating = true;
      goTo(navBack[i]);
      navigating = false;
      set({ navBack: navBack.slice(0, i), navFwd: [...navFwd, here] });
      return;
    }
  },

  goForward() {
    const { navBack, navFwd } = get();
    for (let i = navFwd.length - 1; i >= 0; i--) {
      if (!reachable(navFwd[i])) continue;
      const here = currentLoc(get());
      movePage(here, navFwd[i], "forward");
      navigating = true;
      goTo(navFwd[i]);
      navigating = false;
      set({ navFwd: navFwd.slice(0, i), navBack: [...navBack, here] });
      return;
    }
  },

  async reconnect(sessionId) {
    const s = get().sessions[sessionId];
    if (!s) return null;
    const uiKey = s.uiKey;
    // The old connection counts as lost, so connecting makes a new one, which takes its place.
    set({ reconnectAsk: null });
    get().patch(sessionId, { lost: true });
    await get().connect(s.profile.id);
    const fresh = Object.values(get().sessions).find((x) => x.uiKey === uiKey && !x.lost);
    return fresh?.info.id ?? null;
  },

  async restoreSessions(places, activeProfileId) {
    const skipped: string[] = [];
    for (const place of places) {
      const profile = get().profiles.find((p) => p.id === place.profileId);
      if (!profile || Object.values(get().sessions).some((x) => x.profile.id === profile.id && !x.lost)) continue;
      set((st) => ({ connecting: { ...st.connecting, [profile.id]: true } }));
      try {
        const info = await api.connect(profile.id);
        const session = newSession(info, profile);
        const tab = place.tab === "terminal" && !place.terminals?.length ? "files" : place.tab;
        set((st) => ({
          sessions: { ...st.sessions, [info.id]: { ...session, tab, cwd: place.cwd || info.home, toolTabs: info.protocol === "sftp" ? place.toolTabs : [] } },
          order: [...st.order, info.id],
          // Show the server you were on; the others open behind it.
          active: profile.id === activeProfileId || !st.active ? info.id : st.active,
        }));
        if (info.protocol === "sftp") get().detectTools(info.id);
        if (info.protocol === "sftp") {
          for (const t of place.terminals ?? []) get().openTerminal(info.id, t.cwd, t.root, t.launch);
          // Files open one after another; one that is gone says so and the rest still open.
          for (const path of place.files ?? []) await get().openFile(info.id, path);
          if (place.activeFile && place.files?.includes(place.activeFile)) await get().openFile(info.id, place.activeFile);
        }
        // The opens above move the tab; put it back where it was.
        get().patch(info.id, { tab });
      } catch {
        // Needs you (a password, a new host key) or is unreachable: leave it in the sidebar.
        skipped.push(profile.name);
      } finally {
        set((st) => ({ connecting: { ...st.connecting, [profile.id]: false } }));
      }
    }
    return skipped;
  },

  quietReconnect(sessionId, waits = QUIET_RETRY_MS) {
    // One at a time per server: a failed call and `watchLost` may both ask.
    let job = quiet.get(sessionId);
    if (!job) {
      job = reconnectQuietly(sessionId, waits).finally(() => quiet.delete(sessionId));
      quiet.set(sessionId, job);
    }
    return job;
  },

  profileSaved(before, after, secretsChanged) {
    const live = Object.values(get().sessions).filter((x) => x.profile.id === after.id && !x.lost);
    if (live.length === 0) return "none";
    const needs = secretsChanged || (before ? connectionChanged(before, after) : false);
    // Name, colour and group show at once; connection settings wait for a reconnect.
    for (const x of live) get().patch(x.info.id, (cur) => ({ profile: { ...after }, stale: cur.stale || needs }));
    return needs ? "reconnect" : "none";
  },

  setReconnectAsk(reconnectAsk) {
    set({ reconnectAsk });
  },

  renameTerminal(sessionId, key, title) {
    const t = title.trim();
    if (!t) return;
    get().patch(sessionId, (s) => ({ terminals: s.terminals.map((x) => (x.key === key ? { ...x, title: t.slice(0, 40) } : x)) }));
  },

  async loadProfiles() {
    set({ profiles: await api.listProfiles(), profilesLoaded: true });
    void useTags.getState().load();
  },

  async connect(profileId, opts) {
    const existing = Object.values(get().sessions).find((s) => s.profile.id === profileId && !s.lost);
    if (existing && !opts) {
      set({ active: existing.info.id, globalView: null, wsShown: null });
      return;
    }
    const profile = get().profiles.find((p) => p.id === profileId);
    if (!profile) return;
    // Clicking the server again while it connects doesn't start a second
    // connection (and a second tab for it): the first one carries on.
    if (get().connecting[profileId] && !opts) return;
    set((s) => ({ connecting: { ...s.connecting, [profileId]: true } }));
    try {
      const info = await api.connect(profileId, opts);
      // It reconnected by itself while this one was being made: one connection is enough.
      const already = !existing && Object.values(get().sessions).find((x) => x.profile.id === profileId && !x.lost);
      if (already) {
        if (already.info.id !== info.id) void api.disconnect(info.id).catch(() => {});
        set((s) => ({ ...(s.wsShown ? {} : { active: already.info.id, globalView: null }), prompt: null }));
        return;
      }
      // A lost connection to this server is still here: the new one takes its place.
      const dead = Object.values(get().sessions).find((x) => x.profile.id === profileId && x.lost);
      if (dead) {
        takeOver(dead.info.id, info);
        set((s) => ({ ...(s.wsShown ? {} : { active: info.id, globalView: null }), prompt: null }));
        get().loadProfiles();
        if (info.protocol === "sftp") get().detectTools(info.id);
        return;
      }
      const session = newSession(info, profile);
      // Connecting from a workspace (its servers open together) leaves you in it.
      set((s) => ({
        sessions: { ...s.sessions, [info.id]: session },
        order: [...s.order, info.id],
        ...(s.wsShown ? {} : { active: info.id, globalView: null }),
        prompt: null,
      }));
      get().loadProfiles();
      if (info.protocol === "sftp") get().detectTools(info.id);
    } catch (e) {
      const dead = Object.values(get().sessions).find((x) => x.profile.id === profileId && x.lost);
      if (dead) get().patch(dead.info.id, { needsUser: NEEDS_USER.includes(asApiError(e).kind) });
      handleConnectError(profileId, asApiError(e), opts);
    } finally {
      set((s) => ({ connecting: { ...s.connecting, [profileId]: false } }));
    }
  },

  async attachSession(sessionId, tab) {
    try {
      const info = await api.sessionInfo(sessionId);
      if (!get().profilesLoaded) await get().loadProfiles();
      const profile = get().profiles.find((p) => p.id === info.profileId);
      if (!profile) return;
      const session: SessionState = { ...newSession(info, profile), attached: true };
      if (tab && (tab.startsWith("tool:") || ["files", "monitor", "terminal", "services", "activity"].includes(tab))) {
        session.tab = tab as Tab;
        if (tab.startsWith("tool:") && !session.toolTabs.includes(tab.slice(5))) session.toolTabs = [...session.toolTabs, tab.slice(5)];
      }
      set((s) => ({ sessions: { ...s.sessions, [info.id]: session }, order: [...s.order, info.id], active: info.id, globalView: null }));
      if (info.protocol === "sftp") get().detectTools(info.id);
    } catch {
      // The other window closed it meanwhile: connect here instead.
      get().toast({ kind: "info", title: "That server was closed in the other window", body: "Click it in the sidebar to connect here." });
    }
  },

  async disconnect(sessionId) {
    // A server another window opened stays connected there; this window just stops showing it.
    if (!get().sessions[sessionId]?.attached) await api.disconnect(sessionId).catch(() => {});
    forgetKept(`${sessionId}:`);
    forgetMetrics(sessionId);
    set((s) => {
      const sessions = { ...s.sessions };
      delete sessions[sessionId];
      const order = s.order.filter((id) => id !== sessionId);
      return { sessions, order, active: s.active === sessionId ? order[order.length - 1] ?? null : s.active };
    });
  },

  setActive(sessionId) {
    set({ active: sessionId, globalView: null, wsShown: null });
  },

  setTab(sessionId, tab) {
    get().patch(sessionId, { tab });
  },

  patch(sessionId, p) {
    set((s) => {
      const cur = s.sessions[sessionId];
      if (!cur) return {};
      const delta = typeof p === "function" ? p(cur) : p;
      return { sessions: { ...s.sessions, [sessionId]: { ...cur, ...delta } } };
    });
  },

  openTerminal(sessionId, cwd = null, asRoot, launch, startCmd, background) {
    const n = ++termSeq;
    const key = `t${n}`;
    const sess = get().sessions[sessionId];
    if (!sess) return;
    const canRoot = sess.info.elevation;
    const root = (asRoot ?? useSettings.getState().terminalAsRoot) && canRoot;
    // With "Open terminals in tmux", plain terminals become tmux sessions
    // orbital-1, orbital-2, …: after a restart the first one picks its session up again.
    const run: TermLaunch = launch ?? (useSettings.getState().terminalTmux ? { kind: "tmux", session: `orbital-${n}` } : { kind: "shell" });
    const where = cwd ? cwd.split("/").filter(Boolean).pop() ?? "/" : null;
    const title =
      run.kind === "tmux" ? (run.window === undefined ? `tmux ${run.session}` : run.name || `${run.session} @${run.window}`) : run.kind === "container" ? run.id : where ?? (run.kind === "mosh" ? "mosh" : root || sess.profile.username === "root" ? "root" : "shell");
    get().patch(sessionId, (s) => {
      const terminals = [...s.terminals, { key, title, cwd, root: root || s.profile.username === "root", launch: run, ...(startCmd ? { startCmd } : {}) }];
      // Several terminals on screen: the new one takes the place of the one you are in, the rest stay as they are.
      const layout = prune(s.termLayout, s.terminals.map((t) => t.key));
      if (layout && s.activeTerminal && keysOf(layout).includes(s.activeTerminal)) {
        return { terminals, termLayout: dock(layout, key, s.activeTerminal, "center"), activeTerminal: key, ...(background ? {} : { tab: "terminal" as const }) };
      }
      // From the Terminal tab's own + buttons the new terminal opens beside the one you are in: you stay where you are.
      return { terminals, ...(background && s.activeTerminal ? {} : { activeTerminal: key, tab: "terminal" as const }) };
    });
  },

  closeTerminal(sessionId, key) {
    get().patch(sessionId, (s) => {
      const terminals = s.terminals.filter((t) => t.key !== key);
      return { terminals, activeTerminal: s.activeTerminal === key ? terminals[terminals.length - 1]?.key ?? null : s.activeTerminal };
    });
  },

  async detectTools(sessionId) {
    try {
      // Docker's version too: software installed since connecting (from "+") works without reconnecting.
      const [tools, dockerVersion] = await Promise.all([api.detectTools(sessionId), api.dockerVersion(sessionId).catch(() => undefined)]);
      get().patch(sessionId, (s) => {
        if (dockerVersion !== undefined && dockerVersion !== s.info.dockerVersion) s = { ...s, info: { ...s.info, dockerVersion } };
        // Drop remembered tabs for software that is no longer on the server.
        const toolTabs = s.toolTabs.filter((id) => ALWAYS_TOOLS.includes(id) || tools.some((t) => t.id === id) || (id === "docker" && !!s.info.dockerVersion));
        const gone = s.tab.startsWith("tool:") && !toolTabs.includes(s.tab.slice(5));
        return { info: s.info, tools, toolTabs, tab: gone ? "files" : s.tab };
      });
    } catch {
      get().patch(sessionId, (s) => ({ tools: s.tools ?? [] }));
    }
  },

  openTool(sessionId, toolId) {
    get().patch(sessionId, (s) => {
      const toolTabs = s.toolTabs.includes(toolId) ? s.toolTabs : [...s.toolTabs, toolId];
      saveToolTabs(s.profile.id, toolTabs);
      return { toolTabs, tab: `tool:${toolId}` };
    });
  },

  closeTool(sessionId, toolId) {
    get().patch(sessionId, (s) => {
      const toolTabs = s.toolTabs.filter((id) => id !== toolId);
      saveToolTabs(s.profile.id, toolTabs);
      const closed = `tool:${toolId}`;
      if (s.tab !== closed) return { toolTabs };
      // Back to the tab you were on before, else the one to the left (not always Files).
      const fixed: Tab[] = !isSsh(s) ? ["files", "activity"] : ["files", "monitor", "terminal", ...(s.info.hasSystemd ? (["services"] as Tab[]) : []), "activity"];
      const open = orderTabs([...fixed, ...s.toolTabs.map((t) => `tool:${t}`)], useTabOrder.getState().order);
      return { toolTabs, tab: tabAfterClose(open, visitsOf(sessionId), closed) as Tab };
    });
  },

  async openFile(sessionId, path, line) {
    // Opening a file shows the editor again if it was hidden.
    usePanes.getState().show("files");
    const s = get().sessions[sessionId];
    if (!s) return;
    set({ gotoLine: line ? { sid: sessionId, path, line } : null });
    // From a tool tab (nginx, sshd, …) the editor opens beside it, so the user stays there.
    const show = (cur: SessionState): Partial<SessionState> => (cur.tab.startsWith("tool:") ? { editorDock: cur.tab } : { tab: "files" });
    if (s.files.some((f) => f.path === path)) {
      get().patch(sessionId, (cur) => ({ activeFile: path, ...show(cur) }));
      return;
    }
    preloadEditor();
    try {
      // Checks run on the server, so only SSH servers get them.
      const [fc, validator] = await Promise.all([api.readFile(sessionId, path), isSsh(s) ? api.validatorFor(path) : Promise.resolve(null)]);
      const file: OpenFile = { path: fc.path, content: fc.content, original: fc.content, mtime: fc.mtime, writable: fc.writable, validator };
      get().patch(sessionId, (cur) => ({ files: [...cur.files, file], activeFile: file.path, ...show(cur) }));
    } catch (err) {
      set({ gotoLine: null });
      get().toast({ kind: "error", title: `Can't open ${path.split("/").pop()}`, body: asApiError(err).message });
    }
  },

  showFolder(sessionId, path) {
    // From a tool tab the folder opens beside it, so the user stays there.
    get().patch(sessionId, (cur) => (cur.tab.startsWith("tool:") ? { folderDock: { tab: cur.tab, path } } : { cwd: path, tab: "files" }));
  },

  setPrompt(prompt) {
    set({ prompt });
  },

  toast(t) {
    // Notifications are drawn by Sonner (components/Toasts.tsx); errors stay longer.
    // The bell in the sidebar keeps them; one you close or act on isn't "missed".
    const { add, seen, left } = useNotices.getState();
    const kept = add(t);
    const opts = {
      description: t.body && tr(t.body),
      duration: t.action ? 12000 : t.kind === "error" ? 9000 : 4500,
      action: t.action ? { label: tr(t.action.label), onClick: () => { seen(kept); t.action!.run(); } } : undefined,
      onDismiss: () => seen(kept),
      onAutoClose: () => left(kept),
    };
    const title = tr(t.title);
    const ask = t.kind === "error" && t.body && !t.action
      ? { cancel: { label: tr("Ask AI"), onClick: () => {
        seen(kept);
        void import("./lib/askAbout").then((m) => m.askAbout(get().active, { kind: "error", name: t.title, facts: [], log: t.body! }));
      } } }
      : {};
    if (t.kind === "success") sonner.success(title, opts);
    else if (t.kind === "error") sonner.error(title, { ...opts, ...ask });
    else sonner(title, opts);
  },

  dismiss(id) {
    sonner.dismiss(id);
  },

  setImportingSsh(importingSsh) {
    set({ importingSsh });
  },

  setEditing(editing, newServer) {
    set({ editing, newServer: newServer ?? null });
  },

  setFindingServers(findingServers) {
    set({ findingServers });
  },

  setPutOnline(putOnline) {
    set({ putOnline });
  },

  setNewWebsite(newWebsite, port, root, spa) {
    set({ newWebsite, newWebsitePort: newWebsite ? port ?? null : null, newWebsiteRoot: newWebsite ? root ?? null : null, newWebsiteSpa: !!newWebsite && !!spa });
  },

  showWorkspace(id) {
    set({ wsShown: id });
  },

  setGlobalView(globalView) {
    set({ globalView, wsShown: null });
  },
}));

/** May this lost server be connected again without asking? Only the one the user is looking at. */
function mayReconnect(sessionId: string): boolean {
  const st = useStore.getState();
  const s = st.sessions[sessionId];
  if (!s || s.needsUser || !windowSelected()) return false;
  const ws = st.wsShown ? useWorkspaces.getState().list.find((w) => w.id === st.wsShown) : null;
  return onScreen(st, s, ws ? profilesOf(ws) : []);
}

// A call that finds its connection gone reconnects quietly and is made again (lib/api.ts).
// A copy between two servers counts for both: the user started it from the one on screen.
// Once a server is marked as lost, only `watchLost` tries, however often its page asks.
setReconnector(async (sid, involved) => {
  const st = useStore.getState();
  if (st.sessions[sid]?.lost) return quiet.get(sid) ?? null;
  return involved.some(mayReconnect) && !st.sessions[sid]?.needsUser ? st.quietReconnect(sid) : null;
});

setNotConnectedHandler((sid) => {
  const s = useStore.getState().sessions[sid];
  if (s && !s.lost) useStore.getState().patch(sid, { lost: true });
});

/** Quiet reconnects under way, by the session they replace. */
const quiet = new Map<string, Promise<string | null>>();

async function reconnectQuietly(sessionId: string, waits: number[]): Promise<string | null> {
  const profileId = useStore.getState().sessions[sessionId]?.profile.id;
  if (!profileId) return null;
  for (const wait of waits) {
    if (wait) {
      await new Promise((r) => setTimeout(r, wait));
      // The user went elsewhere: `watchLost` goes on when they are back.
      if (!windowSelected()) return null;
    }
    if (!useStore.getState().sessions[sessionId]) return null; // closed or replaced meanwhile
    try {
      const info = await api.connect(profileId);
      if (!useStore.getState().sessions[sessionId]) {
        void api.disconnect(info.id).catch(() => {});
        return null;
      }
      takeOver(sessionId, info);
      return info.id;
    } catch (e) {
      // Something only the user can answer (a changed host key, a password): stop, and let the prompt ask.
      if (NEEDS_USER.includes(asApiError(e).kind)) {
        if (useStore.getState().sessions[sessionId]) useStore.getState().patch(sessionId, { needsUser: true });
        return null;
      }
    }
  }
  failedAt.set(sessionId, Date.now());
  return null;
}

/**
 * A new connection takes a lost one's place: same tab, folder, open files (with unsaved
 * edits), tool tabs, selections and graphs. Its terminals keep what they showed and start
 * a new shell (a tmux one picks its session up again). If the server's address was changed
 * in between it may be another machine, so files and terminals are not carried over.
 */
function takeOver(oldId: string, info: SessionInfo) {
  const kept = takeKept(`${oldId}:`);
  // Before the old id starts to mean the new session, or this would close the new one.
  // (One that another window made stays open there.)
  // Mosh terminals move over first: they don't need the old connection.
  const was = useStore.getState().sessions[oldId];
  const mosh = was?.terminals.some((t) => t.launch?.kind === "mosh") && sameMachine(was.info, info);
  if (!was?.attached) void (mosh ? api.adoptTerminals(oldId, info.id).catch(() => {}) : Promise.resolve()).then(() => api.disconnect(oldId)).catch(() => {});
  noteReplaced(oldId, info.id);
  useStore.setState((st) => {
    const cur = st.sessions[oldId];
    if (!cur) return {};
    const same = sameMachine(cur.info, info);
    if (same) moveMetrics(oldId, info.id);
    else forgetMetrics(oldId);
    const { [oldId]: _, ...sessions } = st.sessions;
    sessions[info.id] = {
      ...cur,
      info,
      profile: st.profiles.find((p) => p.id === cur.profile.id) ?? cur.profile,
      lost: false,
      needsUser: false,
      stale: false,
      // This window made the new connection, even if another one had made the old.
      attached: false,
      ...(same ? {} : { cwd: info.home, files: [], activeFile: null, terminals: [], activeTerminal: null, termLayout: null, folderDock: null, editorDock: null }),
    };
    return {
      sessions,
      order: st.order.map((id) => (id === oldId ? info.id : id)),
      active: st.active === oldId ? info.id : st.active,
      newWebsite: st.newWebsite === oldId ? info.id : st.newWebsite,
      putOnline: st.putOnline === oldId ? info.id : st.putOnline,
      reconnectAsk: st.reconnectAsk === oldId ? null : st.reconnectAsk,
      navBack: st.navBack.map((l) => movedLoc(l, oldId, info.id)),
      navFwd: st.navFwd.map((l) => movedLoc(l, oldId, info.id)),
    };
  });
  restoreKept(`${info.id}:`, kept);
}

const movedLoc = (l: Loc, from: string, to: string): Loc => (l && "sid" in l && l.sid === from ? { ...l, sid: to } : l);

/** When the last quiet tries for a session ran out. */
const failedAt = new Map<string, number>();
/** Lost servers on screen, by session: their next try, and how many failed. */
const waiting = new Map<string, { failed: number; timer: ReturnType<typeof setTimeout> }>();

/**
 * A lost server on screen is tried again until it answers, more and more rarely. One in the
 * background isn't: it is tried at once when the user comes back to it.
 */
function watchLost() {
  const st = useStore.getState();
  const wanted = Object.values(st.sessions).filter((s) => s.lost && !st.prompt && !st.connecting[s.profile.id] && mayReconnect(s.info.id)).map((s) => s.info.id);
  for (const [sid, w] of waiting) if (!wanted.includes(sid)) {
    clearTimeout(w.timer);
    waiting.delete(sid);
  }
  for (const sid of wanted) if (!waiting.has(sid)) {
    // The quick tries have only just failed: no point in another one right now.
    const again = Date.now() - (failedAt.get(sid) ?? 0) < 1000;
    failedAt.delete(sid);
    waiting.set(sid, { failed: again ? 1 : 0, timer: setTimeout(() => void tryLost(sid), again ? nextTry(1) * 1000 : 0) });
  }
}

async function tryLost(sid: string) {
  if (await useStore.getState().quietReconnect(sid, [0])) return;
  const w = waiting.get(sid);
  if (!w) return;
  w.failed++;
  clearTimeout(w.timer);
  w.timer = setTimeout(() => void tryLost(sid), nextTry(w.failed) * 1000);
}

if (typeof window !== "undefined") {
  useStore.subscribe((st, prev) => {
    if (st.sessions !== prev.sessions || st.active !== prev.active || st.globalView !== prev.globalView || st.wsShown !== prev.wsShown || st.prompt !== prev.prompt || st.connecting !== prev.connecting) watchLost();
  });
  onWindowSelected(watchLost);
  // The network is back: don't wait for the next try.
  window.addEventListener("online", () => {
    for (const w of waiting.values()) clearTimeout(w.timer);
    waiting.clear();
    failedAt.clear();
    watchLost();
  });
}

/** Tries for a quiet reconnect: at once, then after 3 and 10 seconds (a Mac waking up may need a moment for its network). */
const QUIET_RETRY_MS = [0, 3000, 10000];
/** Connection answers that need the user, so a quiet reconnect stops and the Reconnect prompt asks. */
const NEEDS_USER = ["UnknownHostKey", "HostKeyMismatch", "CredentialsRequired", "CodeRequired", "AuthFailed", "PresenceRequired"];

/** A freshly connected server's state: Files in its home folder. */
function newSession(info: SessionInfo, profile: Profile): SessionState {
  const st = useSettings.getState();
  return {
    uiKey: info.id,
    info,
    profile,
    // Only SSH servers have a Monitor and a Terminal; file-only connections open on Files.
    tab: info.protocol === "sftp" ? st.startTab ?? "files" : "files",
    cwd: startFolder(info.home, profile, st.filesStart, st.filesStartPath, lastFolder(profile.id)),
    files: [],
    activeFile: null,
    terminals: [],
    activeTerminal: null,
    lost: false,
    tools: null,
    // First visit: Docker opens by itself when the server has it, as before.
    toolTabs: info.protocol !== "sftp" ? [] : loadToolTabs(profile.id) ?? (info.dockerVersion ? ["docker"] : []),
  };
}

/** Where you were in a server, remembered between launches (lib/restore.ts). */
export interface SavedPlace {
  profileId: string;
  tab: Tab;
  cwd: string;
  toolTabs: string[];
  /** Shells that were open. Plain shells start again empty in their folder; tmux ones pick their session up. */
  terminals?: { cwd: string | null; root: boolean; launch?: TermLaunch }[];
  /** Files open in the editor (paths only, never their contents) and the one in front. */
  files?: string[];
  activeFile?: string | null;
}

// ---- back / forward ----

let navigating = false;

export function currentLoc(st: State = useStore.getState()): Loc {
  if (st.globalView) return { global: st.globalView };
  const s = st.active ? st.sessions[st.active] : undefined;
  if (st.active && s) return s.tab === "files" ? { sid: st.active, tab: s.tab, cwd: s.cwd } : { sid: st.active, tab: s.tab };
  return null;
}

export const sameLoc = (a: Loc, b: Loc) => JSON.stringify(a) === JSON.stringify(b);

/** A place can be returned to while its server is still connected. */
export function reachable(l: Loc): boolean {
  if (!l || "global" in l) return true;
  const s = useStore.getState().sessions[l.sid];
  // A closed tool tab is gone too.
  return !!s && (!l.tab.startsWith("tool:") || s.toolTabs.includes(l.tab.slice(5)));
}

/** Go to a place (a server's tab or a global page). */
export function goTo(l: Loc) {
  const st = useStore.getState();
  if (!l) useStore.setState({ globalView: null, active: null });
  else if ("global" in l) useStore.setState({ globalView: l.global });
  else {
    useStore.setState({ globalView: null, active: l.sid });
    st.patch(l.sid, l.cwd ? { tab: l.tab, cwd: l.cwd } : { tab: l.tab });
  }
}

// Every move the user makes (tab, server, global page) becomes a history entry.
useStore.subscribe((st, prev) => {
  if (navigating) return;
  const a = currentLoc(prev);
  const b = currentLoc(st);
  if (sameLoc(a, b)) return;
  movePage(a, b);
  useStore.setState({ navBack: [...st.navBack, a].slice(-50), navFwd: [] });
});

function handleConnectError(profileId: string, e: ApiError, opts?: ConnectOpts) {
  const { setPrompt, toast } = useStore.getState();
  // Keep typed secrets for the retry; a fingerprint confirmation is single-use.
  const carried: ConnectOpts = { secret: opts?.secret, hopSecrets: opts?.hopSecrets, codes: opts?.codes, remember: opts?.remember };
  switch (e.kind) {
    case "UnknownHostKey":
      setPrompt({ type: "hostkey", profileId, ...e.data, opts: carried });
      break;
    case "HostKeyMismatch":
      setPrompt({ type: "mismatch", profileId, ...e.data });
      break;
    case "CodeRequired": {
      // A refused or missing code is never sent again.
      const id: string = e.data.profileId ?? profileId;
      const codes = { ...carried.codes };
      const securityKey = !!e.data.securityKey;
      delete codes[securityKey ? `pin:${id}` : id];
      setPrompt({ type: "code", securityKey, profileId, forProfileId: id, question: e.data.question, user: e.data.user, host: e.data.host, opts: { ...carried, codes },
        error: !e.data.rejected ? undefined : securityKey ? "That isn't the PIN of this security key. After several wrong PINs the key locks itself." : "The server didn't accept that. A code works once, so wait for a new one; if it keeps failing, check the password too." });
      break;
    }
    case "CredentialsRequired":
      setPrompt({ type: "credentials", profileId, forProfileId: e.data.profileId ?? profileId, what: e.data.what, user: e.data.user, host: e.data.host, opts: carried,
        error: e.data.rejected ? "That passphrase doesn't open this key. Try again." : undefined });
      break;
    case "AuthFailed": {
      const hopId: string = e.data?.profileId ?? profileId;
      const p = useStore.getState().profiles.find((x) => x.id === hopId);
      if (p && canRetryPassword(p.authMethod, p.protocol ?? "sftp", e.data?.detail)) {
        // Drop the rejected secret, keep the ones for other hops.
        const hopSecrets = { ...carried.hopSecrets };
        delete hopSecrets[hopId];
        setPrompt({
          type: "credentials",
          profileId,
          forProfileId: hopId,
          what: p.protocol === "s3" ? "Secret access key" : "Password",
          user: p.username,
          host: p.host,
          error: p.protocol === "s3" ? "These keys weren't accepted. Check both, then try again." : `${p.host} didn't accept this password for “${p.username}”. Check the username too.`,
          opts: { ...carried, hopSecrets, secret: hopId === profileId ? undefined : carried.secret },
        });
      } else setPrompt({ type: "failed", profileId, forProfileId: hopId, error: e });
      break;
    }
    case "PresenceRequired":
      toast({ kind: "error", title: "Saved credentials are locked", body: e.message });
      break;
    default:
      setPrompt({ type: "failed", profileId, forProfileId: e.data?.profileId ?? profileId, error: e });
  }
}

/** Several values at once: redraws only when one of these changes (`useStore()` alone redraws on every change anywhere). */
export const useStoreKeys = <K extends keyof State>(...keys: K[]): Pick<State, K> =>
  useStore(useShallow((s) => Object.fromEntries(keys.map((k) => [k, s[k]])) as Pick<State, K>));

export const useActiveSession = () => useStore((s) => (s.active ? s.sessions[s.active] : undefined));

// Every tab shown, per connection, so closing one goes back to where you were.
useStore.subscribe((st, prev) => {
  for (const [id, sess] of Object.entries(st.sessions)) {
    if (prev.sessions[id]?.tab !== sess.tab || !prev.sessions[id]) noteVisit(id, sess.tab);
  }
  for (const id of Object.keys(prev.sessions)) if (!st.sessions[id]) forgetVisits(id);
});

// Going to a server or a page leaves the workspace (it keeps running, hidden).
useStore.subscribe((st, prev) => {
  if (st.wsShown && (st.active !== prev.active || st.globalView !== prev.globalView)) useStore.setState({ wsShown: null });
});
