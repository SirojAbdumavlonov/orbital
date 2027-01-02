import { useTermFull } from "./lib/termFull";
import { useDomainWatch } from "./lib/domainWatch";
import { closing } from "./lib/closing";
import { ShortcutSheet } from "./components/Shortcuts";
import { ArrowLeft, PanelRightClose } from "lucide-react";
import { type JSX, memo, useEffect, useRef, useState } from "react";
import { Modal } from "./components/ui";
import { useNavigationGestures } from "./lib/navigation";
import { useSidebarFold } from "./lib/sidebarFold";
import { SwipeChip } from "./components/SwipeChip";
import { CommandMenu } from "./components/CommandMenu";
import { FolderPanel } from "./components/FolderPanel";
import { Prompts } from "./components/Prompts";
import { ProfileDialog } from "./components/ProfileDialog";
import { FindServersDialog } from "./components/FindServersDialog";
import { SshImportDialog } from "./components/SshImportDialog";
import { ServerHeader, tabName, useMetricsPoller } from "./components/ServerHeader";
import { NavButtons, Sidebar } from "./components/Sidebar";
import { Toasts } from "./components/Toasts";
import { ConfirmHost } from "./components/ui";
import { Welcome } from "./components/Welcome";
import { SessionState, useStore, useStoreKeys } from "./store";
import { EditorPane, FilesView } from "./views/FilesView";
import { useApplyTheme, useSettings } from "./lib/settings";
import { usePanelResizing } from "./lib/resize";
import { useUpdateChecks } from "./lib/updates";
import { useStatsPings, useViewCounts } from "./lib/stats";
import { countUse } from "./lib/usageCounts";
import { ChangesView, useWhatsNewAnnounce, WhatsNewDialog } from "./components/WhatsNew";
import { isShortcut, shellKey } from "./lib/keymap";
import { paneHidden, usePanes } from "./lib/panes";
import { useWorkspaces } from "./lib/workspaces";
import { PaneKey, PaneShow } from "./components/PaneClose";
import { FindBar } from "./components/FindBar";
import { useFailedPolling } from "./lib/health";
import { useWatchSync } from "./lib/watchSync";
import { useHistoryMigration } from "./lib/metricHistory";
import { useRememberFolders } from "./lib/startFolder";
import { ContextMenuHost } from "./components/ContextMenu";
import { isMainWindow, start as windowStart } from "./lib/windows";
import { useZoom } from "./lib/zoom";
import { useHideSecretsSync } from "./lib/recordingSync";
import { useFleetUpdates } from "./lib/fleet";
import { useSessionRestore } from "./lib/restore";
import { watchStrayErrors } from "./lib/strayErrors";
import { useUptimeAlerts } from "./lib/uptime";
import { useAgentRequestWatch } from "./lib/agentAccess";
import { AgentApproval } from "./components/AgentApproval";
import { Tooltips } from "./components/Tooltips";
import { DemoBanner } from "./components/DemoBanner";
import { WatcherNotice } from "./components/WatcherNotice";
import { useAiSessionWatch } from "./lib/aiSessions";
import { useWatcherUpdateJobs } from "./lib/watcherUpdates";
import { isDemoSite } from "./lib/platform";
import { useGlide } from "./lib/glide";
import { useRowKeys } from "./lib/rowKeys";
import { useExitFade } from "./lib/exitFade";
import { useMakeRoom } from "./lib/makeRoom";
import { useCloseGuard } from "./lib/closeGuard";
import { useAppLock } from "./lib/appLock";
import { AppLock } from "./components/AppLock";
import { SecurityKeyTouch } from "./components/SecurityKeyTouch";
import { useAiPanel, useAskAi } from "./lib/askAi";
import { lazyView } from "./lib/lazyView";
import { ToolHint } from "./components/ToolHint";
import { TourOverlay } from "./components/TourOverlay";
import { useTour } from "./lib/tour";
import { CrashGuard } from "./components/CrashGuard";
import { useGuideTracking } from "./lib/guide";

// Pages load the first time they're shown. Import a page here only like this:
// one static import anywhere puts it back into what every launch loads.
const AiPanel = lazyView(() => import("./components/AiPanel").then((m) => m.AiPanel), <aside className="ai-panel" />);
const WorkspaceView = lazyView(() => import("./views/WorkspaceView").then((m) => m.WorkspaceView));
const SudoView = lazyView(() => import("./views/SudoView").then((m) => m.SudoView));
const LogsTool = lazyView(() => import("./views/LogsTool").then((m) => m.LogsTool));
const ActivityView = lazyView(() => import("./views/ActivityView").then((m) => m.ActivityView));
const AgentView = lazyView(() => import("./views/AgentView").then((m) => m.AgentView));
const ServerAlertsView = lazyView(() => import("./views/ServerAlertsView").then((m) => m.ServerAlertsView));
const ApacheView = lazyView(() => import("./views/WebServerViews").then((m) => m.ApacheView));
const BackupsView = lazyView(() => import("./views/BackupsView").then((m) => m.BackupsView));
const CertbotView = lazyView(() => import("./views/CertbotView").then((m) => m.CertbotView));
const CheckupView = lazyView(() => import("./views/CheckupView").then((m) => m.CheckupView));
const FirewalldView = lazyView(() => import("./views/FirewalldView").then((m) => m.FirewalldView));
const CleanupView = lazyView(() => import("./views/CleanupView").then((m) => m.CleanupView));
const CronView = lazyView(() => import("./views/CronView").then((m) => m.CronView));
const DatabaseView = lazyView(() => import("./views/DatabaseView").then((m) => m.DatabaseView));
const DeployView = lazyView(() => import("./views/DeployView").then((m) => m.DeployView));
const CompareServersView = lazyView(() => import("./views/CompareServersView").then((m) => m.CompareServersView));
const WhyDownView = lazyView(() => import("./views/WhyDownView").then((m) => m.WhyDownView));
const AiSessionsView = lazyView(() => import("./views/AiSessionsView").then((m) => m.AiSessionsView));
const StatusPageView = lazyView(() => import("./views/StatusPageView").then((m) => m.StatusPageView));
const ConfigHistoryView = lazyView(() => import("./views/ConfigHistoryView").then((m) => m.ConfigHistoryView));
const DisksView = lazyView(() => import("./views/DisksView").then((m) => m.DisksView));
const DockerView = lazyView(() => import("./views/DockerView").then((m) => m.DockerView));
const PodmanView = lazyView(() => import("./views/PodmanView").then((m) => m.PodmanView));
const DomainsView = lazyView(() => import("./views/DomainsView").then((m) => m.DomainsView));
const Fail2banView = lazyView(() => import("./views/Fail2banView").then((m) => m.Fail2banView));
const AskAiDialog = lazyView(() => import("./components/AskAiDialog").then((m) => m.AskAiDialog), null);
const FeedbackView = lazyView(() => import("./views/FeedbackView").then((m) => m.FeedbackView));
const FirewallView = lazyView(() => import("./views/FirewallView").then((m) => m.FirewallView));
const HaproxyView = lazyView(() => import("./views/WebServerViews").then((m) => m.HaproxyView));
const HandbookView = lazyView(() => import("./views/HandbookView").then((m) => m.HandbookView));
const HelpView = lazyView(() => import("./views/HelpView").then((m) => m.HelpView));
const KernelView = lazyView(() => import("./views/KernelView").then((m) => m.KernelView));
const KnownHostsView = lazyView(() => import("./views/KnownHostsView").then((m) => m.KnownHostsView));
const RequestsView = lazyView(() => import("./views/RequestsView").then((m) => m.RequestsView));
const LoginsView = lazyView(() => import("./views/LoginsView").then((m) => m.LoginsView));
const MonitorView = lazyView(() => import("./views/MonitorView").then((m) => m.MonitorView));
const NetworkView = lazyView(() => import("./views/NetworkView").then((m) => m.NetworkView));
const PutOnlineDialog = lazyView(() => import("./views/PutOnline").then((m) => m.PutOnlineDialog), null);
const NewWebsiteDialog = lazyView(() => import("./views/NewWebsite").then((m) => m.NewWebsiteDialog), null);
const NginxView = lazyView(() => import("./views/NginxView").then((m) => m.NginxView));
const NotesView = lazyView(() => import("./views/NotesView").then((m) => m.NotesView));
const PackagesView = lazyView(() => import("./views/PackagesView").then((m) => m.PackagesView));
const PortsView = lazyView(() => import("./views/PortsView").then((m) => m.PortsView));
const ProcessesView = lazyView(() => import("./views/ProcessesView").then((m) => m.ProcessesView));
const RecordingsView = lazyView(() => import("./views/RecordingsView").then((m) => m.RecordingsView));
const CachesView = lazyView(() => import("./views/CachesView").then((m) => m.CachesView));
const SecurityAuditView = lazyView(() => import("./views/SecurityAuditView").then((m) => m.SecurityAuditView));
const ServicesView = lazyView(() => import("./views/ServicesView").then((m) => m.ServicesView));
const SettingsView = lazyView(() => import("./views/SettingsView").then((m) => m.SettingsView));
const SnippetsView = lazyView(() => import("./views/SnippetsView").then((m) => m.SnippetsView));
const SshKeysView = lazyView(() => import("./views/SshKeysView").then((m) => m.SshKeysView));
const SshdView = lazyView(() => import("./views/SshdView").then((m) => m.SshdView));
const StacksView = lazyView(() => import("./views/StacksView").then((m) => m.StacksView));
const SystemView = lazyView(() => import("./views/SystemView").then((m) => m.SystemView));
const TerminalView = lazyView(() => import("./views/TerminalView").then((m) => m.TerminalView));
const TlsView = lazyView(() => import("./views/TlsView").then((m) => m.TlsView));
const ToolView = lazyView(() => import("./views/ToolView").then((m) => m.ToolView));
const TunnelsView = lazyView(() => import("./views/TunnelsView").then((m) => m.TunnelsView));
const UpdatesView = lazyView(() => import("./views/UpdatesView").then((m) => m.UpdatesView));
const UptimeView = lazyView(() => import("./views/UptimeView").then((m) => m.UptimeView));
const SetupView = lazyView(() => import("./views/SetupView").then((m) => m.SetupView));
const TimelineView = lazyView(() => import("./views/TimelineView").then((m) => m.TimelineView));
const UsersView = lazyView(() => import("./views/UsersView").then((m) => m.UsersView));

const GLOBAL_TITLES = {
  tls: ["Certificate check", "Any TLS server's certificate, checked from this computer"],
  recordings: ["Terminal recordings", "What terminals showed, saved on this computer: play back, save, delete"],
  activity: ["Activity log", "Every change across all servers, hash-chained so tampering is detectable"],
  snippets: ["Snippets", "Saved commands, run on one server or many at once"],
  uptime: ["Uptime", "Websites and ports checked from this computer, with a notification when one goes down"],
  knownHosts: ["Security", "Saved credentials and the host identities you've verified"],
  settings: ["Settings", "Preferences for Orbital on this computer"],
  domains: ["Domains", "Every domain in one place: where it is registered, when it expires, and its DNS records"],
  changes: ["Changes", "What's new and fixed in each version of Orbital"],
  handbook: ["Handbook", "Short guided tours: Orbital points at the real buttons and explains each step"],
  help: ["Help", "Getting started, common tasks and what to do when something goes wrong"],
  feedback: ["Feedback", "Report a problem, suggest an idea or tell us what works"],
} as const;

/** Software with a screen of its own; everything else gets the generic tool tab. */
const TOOL_VIEWS: Record<string, (p: { s: SessionState }) => JSX.Element> = {
  setup: SetupView,
  timeline: TimelineView,
  checkup: CheckupView,
  updates: UpdatesView,
  cleanup: CleanupView,
  agent: AgentView,
  alerts: ServerAlertsView,
  docker: DockerView,
  podman: PodmanView,
  nginx: NginxView,
  ufw: FirewallView,
  firewalld: FirewalldView,
  fail2ban: Fail2banView,
  certbot: CertbotView,
  sshd: SshdView,
  ports: PortsView,
  postgresql: ({ s }) => <DatabaseView s={s} toolId="postgresql" />,
  mysql: ({ s }) => <DatabaseView s={s} toolId="mysql" />,
  mongodb: ({ s }) => <DatabaseView s={s} toolId="mongodb" />,
  caches: CachesView,
  redis: ({ s }) => <CachesView s={s} initial="redis" />,
  memcached: ({ s }) => <CachesView s={s} initial="memcached" />,
  apache: ApacheView,
  haproxy: HaproxyView,
  users: UsersView,
  sudo: SudoView,
  sshkeys: SshKeysView,
  secaudit: SecurityAuditView,
  kernel: KernelView,
  system: SystemView,
  processes: ProcessesView,
  disks: DisksView,
  confighistory: ConfigHistoryView,
  compare: CompareServersView,
  whydown: WhyDownView,
  statuspage: StatusPageView,
  aisessions: AiSessionsView,
  packages: PackagesView,
  cron: CronView,
  deploy: DeployView,
  logs: LogsTool,
  tunnels: TunnelsView,
  network: NetworkView,
  backups: BackupsView,
  notes: NotesView,
  stacks: StacksView,
  logins: LoginsView,
  requests: RequestsView,
};

const EDITS_KEPT = "Files you have open keep their unsaved edits.";

function ToolTab({ s, id }: { s: SessionState; id: string }) {
  const patch = useStore((x) => x.patch);
  const View = TOOL_VIEWS[id];
  const view = (
    <CrashGuard key={id} name={tabName(id, s.tools?.find((t) => t.id === id))} note="Text you were typing on this page may be lost.">
      {View ? <View s={s} /> : <ToolView s={s} toolId={id} />}
    </CrashGuard>
  );
  // Files and folders opened from this tab show beside it, so the user stays on the tab.
  const editor = s.editorDock === s.tab && s.files.length > 0;
  const folder = s.folderDock?.tab === s.tab ? s.folderDock.path : null;
  const docked = editor || !!folder;
  // Same tree with or without the panel, so opening it doesn't reload the view.
  return (
    <div className={`with-dock ${docked ? "docked" : ""}`}>
      <div className="dock-main"><CrashGuard name="Tip" layer onDismiss={() => {}}><ToolHint id={id} /></CrashGuard>{view}</div>
      {docked && <div className={`dock ${folder && editor ? "dock-both" : ""}`}>
        {folder && <CrashGuard name="Folder panel"><FolderPanel s={s} path={folder} /></CrashGuard>}
        {editor && <>
          <div className="dock-head">
            <span className="faint">Editor</span>
            <span className="spacer" />
            <button className="btn ghost" onClick={() => patch(s.info.id, { tab: "files", editorDock: null })}>Open in Files</button>
            <button className="icon-btn" aria-label="Close the editor panel" title="Close the editor panel (files stay open in Files)" onClick={() => patch(s.info.id, { editorDock: null })}><PanelRightClose size={15} /></button>
          </div>
          <CrashGuard name="Editor" note={EDITS_KEPT}><EditorPane s={s} /></CrashGuard>
        </>}
      </div>}
    </div>
  );
}

/** After connection settings of a connected server change: reconnect now, or later from the header. */
function ReconnectPrompt() {
  const { reconnectAsk, sessions, setReconnectAsk, reconnect } = useStoreKeys("reconnectAsk", "sessions", "setReconnectAsk", "reconnect");
  const s = reconnectAsk ? sessions[reconnectAsk] : null;
  if (!s) return null;
  const busy = s.terminals.length > 0;
  return (
    <Modal title="Reconnect to apply the changes?" onClose={() => setReconnectAsk(null)}
      footer={<>
        <button className="btn" onClick={() => setReconnectAsk(null)}>Later</button>
        <button className="btn primary" autoFocus onClick={() => reconnect(s.info.id)}>Reconnect now</button>
      </>}>
      <p className="muted" style={{ margin: 0 }}>
        The connection settings of <b>{s.profile.name}</b> changed. The open connection still uses the old ones (for example the sudo setting), so they take effect after reconnecting.
        {busy && <> Open terminals will close.</>}
      </p>
    </Modal>
  );
}

/** One mounted workspace per open server. Files and terminals stay alive when hidden. */
const Workspace = memo(WorkspaceBody);

/** How long a server's heavy pages (header, Files) stay built after you leave it, for a quick return. */
const WARM_MS = 45_000;

/** True while the server is shown, and for a while after; then its pages are taken down (what they keep
 *  lives in the store and in `useKept`, so coming back looks the same). With 100 servers connected, only
 *  the one in use and the ones just left are drawn. */
function useWarm(visible: boolean): boolean {
  const [warm, setWarm] = useState(visible);
  useEffect(() => {
    if (visible) { setWarm(true); return; }
    const t = window.setTimeout(() => setWarm(false), WARM_MS);
    return () => clearTimeout(t);
  }, [visible]);
  return visible || warm;
}

function WorkspaceBody({ s, visible }: { s: SessionState; visible: boolean }) {
  useMetricsPoller(s, visible);
  const warm = useWarm(visible);
  const tabPaneHidden = usePanes((p) => paneHidden(p, s.tab));
  // Leaving a tab (or this server) closes its side panel; it opens again when something is picked.
  // (Files keeps its editor: the open files live there.)
  useEffect(() => { const tab = s.tab; return () => { if (tab !== "files") usePanes.getState().hide(tab); }; }, [s.tab, visible]);
  // Whether this tab has a right-hand pane to hide (some tool tabs are one page).
  const ref = useRef<HTMLDivElement>(null);
  const [hasPane, setHasPane] = useState(false);
  useEffect(() => {
    const el = ref.current;
    if (!el || !visible) return;
    const look = () => setHasPane(s.tab === "files" || !!el.querySelector(".split > .drawer"));
    look();
    let frame = 0;
    const mo = new MutationObserver(() => { cancelAnimationFrame(frame); frame = requestAnimationFrame(look); });
    mo.observe(el, { childList: true, subtree: true });
    return () => { mo.disconnect(); cancelAnimationFrame(frame); };
  }, [visible, s.tab]);
  return (
    <PaneKey.Provider value={s.tab}>
    <div
      ref={ref}
      className={`main ${tabPaneHidden ? "pane-hidden" : ""}`}
      style={{ display: visible ? "flex" : "none" }}
      // Picking a row brings a hidden panel back, to show what was picked.
      onClickCapture={(e) => { if (s.tab !== "files" && (e.target as Element).closest?.("tr.click")) usePanes.getState().show(s.tab); }}
    >
      {warm && <CrashGuard name="Server header" wrap={(m) => m}><ServerHeader key={s.info.id} s={s} hasPane={hasPane} /></CrashGuard>}
      {warm && <div className="view" style={{ display: s.tab === "files" ? "flex" : "none" }}><CrashGuard name="Files" note={EDITS_KEPT}><FilesView key={s.info.id} s={s} /></CrashGuard></div>}
      {/* No key: after a reconnect the terminals stay on screen and start new shells.
          On its own, so no other page's crash can close the shells. */}
      {(warm || s.terminals.length > 0) && <div className="view" style={{ display: s.tab === "terminal" ? "flex" : "none" }}><CrashGuard name="Terminal" note="This server's terminals on this page closed; tmux sessions keep running on the server."><TerminalView s={s} /></CrashGuard></div>}
      {visible && s.tab === "services" && <CrashGuard name="Services"><ServicesView key={s.info.id} s={s} /></CrashGuard>}
      {visible && s.tab.startsWith("tool:") && <ToolTab key={s.info.id} s={s} id={s.tab.slice(5)} />}
      {visible && s.tab === "monitor" && <CrashGuard name="Monitor"><MonitorView key={s.info.id} s={s} /></CrashGuard>}
      {visible && s.tab === "activity" && <CrashGuard name="Activity"><ActivityView profileId={s.profile.id} /></CrashGuard>}
    </div>
    </PaneKey.Provider>
  );
}

/** What runs once for the whole app, in the main window only: update checks, statistics,
 *  what's new, uptime alerts, moving old history, and saving/restoring the open servers. */
function MainWindowJobs() {
  useUpdateChecks();
  useStatsPings();
  useWhatsNewAnnounce();
  useUptimeAlerts();
  useAgentRequestWatch();
  useHistoryMigration();
  useGuideTracking();
  useWatchSync();
  useWatcherUpdateJobs();
  useDomainWatch();
  useAiSessionWatch();
  const profilesLoaded = useStore((x) => x.profilesLoaded);
  useSessionRestore(profilesLoaded);
  return null;
}

export default function App() {
  const { loadProfiles, order, sessions, active, globalView, setEditing, setGlobalView, newWebsite, putOnline } = useStoreKeys("loadProfiles", "order", "sessions", "active", "globalView", "setEditing", "setGlobalView", "newWebsite", "putOnline");
  useNavigationGestures();
  useEffect(() => { watchStrayErrors((title, body) => { countUse("crashes", "background"); useStore.getState().toast({ kind: "error", title, body }); }); }, []);
  useApplyTheme();
  const sidebarHidden = useSettings((x) => x.sidebarHidden);
  useSidebarFold(sidebarHidden);
  // Terminal full screen applies only while a server's terminal page is what's shown.
  const termFullOn = useTermFull((x) => x.on);
  const onGlobalPage = useStore((x) => !!x.globalView);
  const onTerminalTab = useStore((x) => (x.active ? x.sessions[x.active]?.tab === "terminal" : false));
  const termFull = termFullOn && !onGlobalPage && onTerminalTab;
  usePanelResizing();
  useZoom();
  useHideSecretsSync();
  useGlide();
  useRowKeys();
  useExitFade();
  useMakeRoom();
  useCloseGuard();
  const locked = useAppLock();
  useFailedPolling();
  useRememberFolders((f) => useStore.subscribe(f));
  useFleetUpdates();
  useViewCounts();

  useEffect(() => {
    // A window opened for a server: show it (same connection), or connect to it here.
    void loadProfiles().then(() => {
      if (windowStart.attach) void useStore.getState().attachSession(windowStart.attach, windowStart.tab);
      else if (windowStart.connect) void useStore.getState().connect(windowStart.connect);
      else if (windowStart.page) useStore.getState().setGlobalView(windowStart.page);
    });
    const keys = (e: KeyboardEvent) => {
      // Ctrl shortcuts (Windows) mean something in a shell; the terminal keeps them.
      if (shellKey(e)) return;
      if (isShortcut(e, "sidebar")) {
        e.preventDefault();
        const st = useSettings.getState();
        st.set({ sidebarHidden: !st.sidebarHidden });
      }
      if (isShortcut(e, "pane")) {
        const st = useStore.getState();
        const sess = st.active && !st.globalView ? st.sessions[st.active] : null;
        if (sess) {
          e.preventDefault();
          usePanes.getState().toggle(sess.tab);
        }
      }
      if (isShortcut(e, "newServer")) {
        e.preventDefault();
        setEditing("new");
      }
      if (isShortcut(e, "newTerminal")) {
        const st = useStore.getState();
        const sess = st.active && !st.globalView && !st.wsShown ? st.sessions[st.active] : null;
        if (!sess || sess.lost || (sess.info.protocol ?? "sftp") !== "sftp" || document.querySelector("[role=dialog]")) return;
        e.preventDefault();
        st.openTerminal(sess.info.id, null);
        st.setTab(sess.info.id, "terminal");
      }
    };
    // Terminal full screen is caught before the terminal sees the key, so it never types a newline.
    const fullKey = (e: KeyboardEvent) => {
      if (!isShortcut(e, "termFull")) return;
      const st = useStore.getState();
      if (st.globalView || !st.active || st.sessions[st.active]?.tab !== "terminal") return;
      e.preventDefault();
      e.stopPropagation();
      useTermFull.getState().set(!useTermFull.getState().on);
    };
    window.addEventListener("keydown", fullKey, true);
    window.addEventListener("keydown", keys);
    return () => { window.removeEventListener("keydown", keys); window.removeEventListener("keydown", fullKey, true); };
  }, []);

  useEffect(() => { const key = globalView ? `page:${globalView}` : null; return () => { if (key) usePanes.getState().hide(key); }; }, [globalView]);
  const pagePaneHidden = usePanes((p) => !!globalView && paneHidden(p, `page:${globalView}`));
  const asking = useAskAi((x) => !!x.subject);
  const aiOpen = useAiPanel((x) => !!x.run);
  const wsShown = useStore((x) => x.wsShown);
  const openedWs = useWorkspaces((x) => x.opened);
  const showWorkspace = !globalView && !wsShown && active;
  return (
    <>
    <div className={`app ${aiOpen ? "with-ai" : ""} ${sidebarHidden ? "no-sidebar" : ""} ${termFull ? "term-full" : ""}`} data-tauri-drag-region>
      <CrashGuard name="Sidebar" wrap={(m) => <aside className="sidebar crashed-side">{m}</aside>}><Sidebar /></CrashGuard>
      <CrashGuard name="Back and forward buttons" layer><NavButtons /></CrashGuard>
      <CrashGuard name="Security key note" layer><SecurityKeyTouch /></CrashGuard>
      <CrashGuard name="Lock screen" layer><AppLock locked={locked} /></CrashGuard>
      <CrashGuard name="Guided tour" layer onDismiss={() => useTour.getState().stop()}><TourOverlay /></CrashGuard>
      {globalView && !wsShown && (
        <PaneKey.Provider value={`page:${globalView}`}>
        <div
          className={`main ${pagePaneHidden ? "pane-hidden" : ""}`}
          onClickCapture={(e) => { if ((e.target as Element).closest?.("tr.click")) usePanes.getState().show(`page:${globalView}`); }}
        >
          <header className="header">
            <div className="header-top drag" data-tauri-drag-region>
              <div className="header-title" data-tauri-drag-region>
                <strong>{GLOBAL_TITLES[globalView][0]}</strong>
                <small>{GLOBAL_TITLES[globalView][1]}</small>
              </div>
              <span style={{ marginLeft: "auto", marginRight: 8 }}><PaneShow tab={`page:${globalView}`} /></span>
              {globalView === "recordings" ? (
                <button className="btn" onClick={() => { const before = useStore.getState().globalView; useStore.getState().goBack(); if (useStore.getState().globalView === before) setGlobalView(null); }}><ArrowLeft size={13} /> Back</button>
              ) : (
                <button className="btn" onClick={() => closing(() => setGlobalView(null))}>Close</button>
              )}
            </div>
          </header>
          <CrashGuard key={globalView} name={GLOBAL_TITLES[globalView][0]} note="Text you were typing on this page may be lost.">
            {globalView === "activity" ? <ActivityView /> : globalView === "uptime" ? <UptimeView /> : globalView === "snippets" ? <SnippetsView /> : globalView === "settings" ? <SettingsView /> : globalView === "domains" ? <DomainsView /> : globalView === "changes" ? <ChangesView /> : globalView === "help" ? <HelpView /> : globalView === "handbook" ? <HandbookView /> : globalView === "recordings" ? <RecordingsView /> : globalView === "tls" ? <TlsView /> : globalView === "feedback" ? <FeedbackView /> : <KnownHostsView />}
          </CrashGuard>
        </div>
        </PaneKey.Provider>
      )}
      {order.map((id) => <Workspace key={sessions[id].uiKey} s={sessions[id]} visible={!!showWorkspace && id === active} />)}
      {openedWs.map((id) => <CrashGuard key={id} name="Workspace" note="The workspace's terminals on this page closed; tmux sessions keep running on the servers."><WorkspaceView id={id} visible={wsShown === id} /></CrashGuard>)}
      {!globalView && !active && !wsShown && <div className="main"><CrashGuard name="Home"><Welcome /></CrashGuard></div>}
      <CrashGuard name="Search on page" layer><FindBar /></CrashGuard>
      <CrashGuard name="Swipe arrow" layer><SwipeChip /></CrashGuard>
      <CrashGuard name="Server settings" layer onDismiss={() => setEditing(null)}><ProfileDialog /></CrashGuard>
      <CrashGuard name="Find my servers" layer><FindServersDialog /></CrashGuard>
      <CrashGuard name="SSH config import" layer><SshImportDialog /></CrashGuard>
      <CrashGuard name="Sign-in questions" layer><Prompts /></CrashGuard>
      <CrashGuard name="Reconnect question" layer><ReconnectPrompt /></CrashGuard>
      {aiOpen && <CrashGuard name="AI panel" wrap={(m) => <aside className="ai-panel">{m}</aside>}><AiPanel /></CrashGuard>}
      {asking && <CrashGuard name="Ask AI" layer onDismiss={() => useAskAi.getState().close()}><AskAiDialog /></CrashGuard>}
      <CrashGuard name="Confirmations" layer><ConfirmHost /></CrashGuard>
      {putOnline && sessions[putOnline] && <CrashGuard name="Put online" layer onDismiss={() => useStore.getState().setPutOnline(null)}><PutOnlineDialog sid={putOnline} /></CrashGuard>}
      {newWebsite && sessions[newWebsite] && <CrashGuard name="New website" layer onDismiss={() => useStore.getState().setNewWebsite(null)}><NewWebsiteDialog sid={newWebsite} /></CrashGuard>}
    </div>
    {/* Outside the grid: these draw floating layers, not columns. */}
    {isMainWindow && <MainWindowJobs />}
    {isMainWindow && <CrashGuard name="AI agent approval" layer><AgentApproval /></CrashGuard>}
    <CrashGuard name="Messages" layer><Toasts /></CrashGuard>
    <CrashGuard name="Search (⌘K)" layer><CommandMenu /></CrashGuard>
    <CrashGuard name="Right-click menu" layer><ContextMenuHost /></CrashGuard>
    <CrashGuard name="Tooltips" layer><Tooltips /></CrashGuard>
    {isMainWindow && <CrashGuard name="Server alerts update warning" layer><WatcherNotice /></CrashGuard>}
    {isDemoSite && <DemoBanner />}
    <CrashGuard name="Shortcuts" layer><ShortcutSheet /></CrashGuard>
    <CrashGuard name="What's new" layer><WhatsNewDialog /></CrashGuard>
    </>
  );
}
