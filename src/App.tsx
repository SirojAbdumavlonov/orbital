import { ShortcutSheet } from "./components/Shortcuts";
import { PanelRightClose } from "lucide-react";
import { CheckupView } from "./views/CheckupView";
import { UpdatesView } from "./views/UpdatesView";
import { CleanupView } from "./views/CleanupView";
import { AgentView } from "./views/AgentView";
import { useEffect, useRef, useState } from "react";
import { Modal } from "./components/ui";
import { useNavigationGestures } from "./lib/navigation";
import { CommandMenu } from "./components/CommandMenu";
import { NewWebsiteDialog } from "./views/NewWebsite";
import { FolderPanel } from "./components/FolderPanel";
import { Prompts } from "./components/Prompts";
import { ProfileDialog } from "./components/ProfileDialog";
import { SshImportDialog } from "./components/SshImportDialog";
import { ServerHeader, useMetricsPoller } from "./components/ServerHeader";
import { NavButtons, Sidebar } from "./components/Sidebar";
import { Toasts } from "./components/Toasts";
import { ConfirmHost } from "./components/ui";
import { Welcome } from "./components/Welcome";
import { SessionState, useStore } from "./store";
import { ActivityView } from "./views/ActivityView";
import { DockerView } from "./views/DockerView";
import { DomainsView } from "./views/DomainsView";
import { EditorPane, FilesView } from "./views/FilesView";
import { KnownHostsView } from "./views/KnownHostsView";
import { SettingsView } from "./views/SettingsView";
import { useApplyTheme, useSettings } from "./lib/settings";
import { usePanelResizing } from "./lib/resize";
import { useUpdateChecks } from "./lib/updates";
import { useStatsPings } from "./lib/stats";
import { StatsPrompt } from "./components/StatsPrompt";
import { HelpView } from "./views/HelpView";
import { BackupsView } from "./views/BackupsView";
import { NotesView } from "./views/NotesView";
import { StacksView } from "./views/StacksView";
import { LoginsView } from "./views/LoginsView";
import { LogSearchView } from "./views/LogSearchView";
import { FeedbackView } from "./views/FeedbackView";
import { ChangesView, useWhatsNewAnnounce, WhatsNewDialog } from "./components/WhatsNew";
import { isMac, isSidebarKey, mod } from "./lib/platform";
import { isPaneKey, usePanes } from "./lib/panes";
import { useFailedPolling } from "./lib/health";
import { useHistoryMigration } from "./lib/metricHistory";
import { useRememberFolders } from "./lib/startFolder";
import { ContextMenuHost } from "./components/ContextMenu";
import { isMainWindow, start as windowStart } from "./lib/windows";
import { useZoom } from "./lib/zoom";
import { useFleetUpdates } from "./lib/fleet";
import { useSessionRestore } from "./lib/restore";
import { useUptimeAlerts } from "./lib/uptime";
import { UptimeView } from "./views/UptimeView";
import { MonitorView } from "./views/MonitorView";
import { NginxView } from "./views/NginxView";
import { ToolView } from "./views/ToolView";
import { CertbotView } from "./views/CertbotView";
import { Fail2banView } from "./views/Fail2banView";
import { FirewallView } from "./views/FirewallView";
import { PortsView } from "./views/PortsView";
import { SshdView } from "./views/SshdView";
import { DatabaseView, RedisView } from "./views/DatabaseView";
import { ApacheView, HaproxyView } from "./views/WebServerViews";
import { UsersView } from "./views/UsersView";
import { SshKeysView } from "./views/SshKeysView";
import { SecurityAuditView } from "./views/SecurityAuditView";
import { SystemView } from "./views/SystemView";
import { Tooltips } from "./components/Tooltips";
import { DemoBanner } from "./components/DemoBanner";
import { isDemoSite } from "./lib/platform";
import { useGlide } from "./lib/glide";
import { useGuideTracking } from "./lib/guide";
import { KernelView } from "./views/KernelView";
import { ProcessesView } from "./views/ProcessesView";
import { DisksView } from "./views/DisksView";
import { PackagesView } from "./views/PackagesView";
import { TlsView } from "./views/TlsView";
import { SnippetsView } from "./views/SnippetsView";
import { RecordingsView } from "./views/RecordingsView";
import { CronView } from "./views/CronView";
import { DeployView } from "./views/DeployView";
import { LogsView } from "./views/LogsView";
import { TunnelsView } from "./views/TunnelsView";
import { NetworkView } from "./views/NetworkView";
import { ServicesView } from "./views/ServicesView";
import { TerminalView } from "./views/TerminalView";

const GLOBAL_TITLES = {
  tls: ["Certificate check", "Any TLS server's certificate, checked from this computer"],
  recordings: ["Terminal recordings", "What terminals showed, saved on this computer: play back, save, delete"],
  activity: ["Activity log", "Every change across all servers, hash-chained so tampering is detectable"],
  snippets: ["Snippets", "Saved commands, run on one server or many at once"],
  uptime: ["Uptime", "Websites and ports checked from this computer, with a notification when one goes down"],
  knownHosts: ["Security", "Saved credentials and the host identities you've verified"],
  settings: ["Settings", "Preferences for Orbital on this computer"],
  domains: ["Domains", "DNS records at your provider, and whether the world sees them yet"],
  changes: ["Changes", "What's new and fixed in each version of Orbital"],
  help: ["Help", "Getting started, common tasks and what to do when something goes wrong"],
  feedback: ["Feedback", "Report a problem, suggest an idea or tell us what works"],
} as const;

/** Software with a screen of its own; everything else gets the generic tool tab. */
const TOOL_VIEWS: Record<string, (p: { s: SessionState }) => JSX.Element> = {
  checkup: CheckupView,
  updates: UpdatesView,
  cleanup: CleanupView,
  agent: AgentView,
  docker: DockerView,
  nginx: NginxView,
  ufw: FirewallView,
  fail2ban: Fail2banView,
  certbot: CertbotView,
  sshd: SshdView,
  ports: PortsView,
  postgresql: ({ s }) => <DatabaseView s={s} toolId="postgresql" />,
  mysql: ({ s }) => <DatabaseView s={s} toolId="mysql" />,
  mongodb: ({ s }) => <DatabaseView s={s} toolId="mongodb" />,
  redis: RedisView,
  apache: ApacheView,
  haproxy: HaproxyView,
  users: UsersView,
  sshkeys: SshKeysView,
  secaudit: SecurityAuditView,
  kernel: KernelView,
  system: SystemView,
  processes: ProcessesView,
  disks: DisksView,
  packages: PackagesView,
  cron: CronView,
  deploy: DeployView,
  logs: LogsView,
  tunnels: TunnelsView,
  network: NetworkView,
  backups: BackupsView,
  notes: NotesView,
  stacks: StacksView,
  logins: LoginsView,
  logsearch: LogSearchView,
};

function ToolTab({ s, id }: { s: SessionState; id: string }) {
  const patch = useStore((x) => x.patch);
  const View = TOOL_VIEWS[id];
  const view = View ? <View key={id} s={s} /> : <ToolView key={id} s={s} toolId={id} />;
  // Files and folders opened from this tab show beside it, so the user stays on the tab.
  const editor = s.editorDock === s.tab && s.files.length > 0;
  const folder = s.folderDock?.tab === s.tab ? s.folderDock.path : null;
  const docked = editor || !!folder;
  // Same tree with or without the panel, so opening it doesn't reload the view.
  return (
    <div className={`with-dock ${docked ? "docked" : ""}`}>
      <div className="dock-main">{view}</div>
      {docked && <div className={`dock ${folder && editor ? "dock-both" : ""}`}>
        {folder && <FolderPanel s={s} path={folder} />}
        {editor && <>
          <div className="dock-head">
            <span className="faint">Editor</span>
            <span className="spacer" />
            <button className="btn ghost" onClick={() => patch(s.info.id, { tab: "files", editorDock: null })}>Open in Files</button>
            <button className="icon-btn" aria-label="Close the editor panel" title="Close the editor panel (files stay open in Files)" onClick={() => patch(s.info.id, { editorDock: null })}><PanelRightClose size={15} /></button>
          </div>
          <EditorPane s={s} />
        </>}
      </div>}
    </div>
  );
}

/** After connection settings of a connected server change: reconnect now, or later from the header. */
function ReconnectPrompt() {
  const { reconnectAsk, sessions, setReconnectAsk, reconnect } = useStore();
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
function Workspace({ s, visible }: { s: SessionState; visible: boolean }) {
  useMetricsPoller(s, visible);
  const paneHidden = usePanes((p) => p.hidden.includes(s.tab));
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
    <div ref={ref} className={`main ${paneHidden ? "pane-hidden" : ""}`} style={{ display: visible ? "flex" : "none" }}>
      <ServerHeader s={s} hasPane={hasPane} />
      <div className="view" style={{ display: s.tab === "files" ? "flex" : "none" }}><FilesView s={s} /></div>
      <div className="view" style={{ display: s.tab === "terminal" ? "flex" : "none" }}><TerminalView s={s} /></div>
      {visible && s.tab === "services" && <ServicesView s={s} />}
      {visible && s.tab.startsWith("tool:") && <ToolTab s={s} id={s.tab.slice(5)} />}
      {visible && s.tab === "monitor" && <MonitorView s={s} />}
      {visible && s.tab === "activity" && <ActivityView profileId={s.profile.id} />}
    </div>
  );
}

/** What runs once for the whole app, in the main window only: update checks, statistics,
 *  what's new, uptime alerts, moving old history, and saving/restoring the open servers. */
function MainWindowJobs() {
  useUpdateChecks();
  useStatsPings();
  useWhatsNewAnnounce();
  useUptimeAlerts();
  useHistoryMigration();
  useGuideTracking();
  const profilesLoaded = useStore((x) => x.profilesLoaded);
  useSessionRestore(profilesLoaded);
  return null;
}

export default function App() {
  const { loadProfiles, order, sessions, active, globalView, setEditing, setGlobalView, newWebsite } = useStore();
  useNavigationGestures();
  useApplyTheme();
  const sidebarHidden = useSettings((x) => x.sidebarHidden);
  usePanelResizing();
  useZoom();
  useGlide();
  useFailedPolling();
  useRememberFolders((f) => useStore.subscribe(f));
  useFleetUpdates();

  useEffect(() => {
    // A window opened for a server: show it (same connection), or connect to it here.
    void loadProfiles().then(() => {
      if (windowStart.attach) void useStore.getState().attachSession(windowStart.attach, windowStart.tab);
      else if (windowStart.connect) void useStore.getState().connect(windowStart.connect);
    });
    const keys = (e: KeyboardEvent) => {
      // Ctrl shortcuts (Windows) mean something in a shell; the terminal keeps them.
      if ((e.target as Element | null)?.closest?.(".xterm")) return;
      // ⌃⌘S (Ctrl+Shift+S on Windows) hides and shows the sidebar, as in Finder.
      if (isSidebarKey(e)) {
        e.preventDefault();
        const st = useSettings.getState();
        st.set({ sidebarHidden: !st.sidebarHidden });
      }
      if (isPaneKey(e, isMac)) {
        const st = useStore.getState();
        const sess = st.active && !st.globalView ? st.sessions[st.active] : null;
        if (sess) {
          e.preventDefault();
          usePanes.getState().toggle(sess.tab);
        }
      }
      if (mod(e) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === "n") {
        e.preventDefault();
        setEditing("new");
      }
    };
    window.addEventListener("keydown", keys);
    return () => window.removeEventListener("keydown", keys);
  }, []);

  const showWorkspace = !globalView && active;
  return (
    <>
    <div className={`app ${sidebarHidden ? "no-sidebar" : ""}`}>
      <Sidebar />
      <NavButtons />
      {globalView && (
        <div className="main">
          <header className="header">
            <div className="header-top drag" data-tauri-drag-region>
              <div className="header-title" data-tauri-drag-region>
                <strong>{GLOBAL_TITLES[globalView][0]}</strong>
                <small>{GLOBAL_TITLES[globalView][1]}</small>
              </div>
              <button className="btn" style={{ marginLeft: "auto" }} onClick={() => setGlobalView(null)}>Close</button>
            </div>
          </header>
          {globalView === "activity" ? <ActivityView /> : globalView === "uptime" ? <UptimeView /> : globalView === "snippets" ? <SnippetsView /> : globalView === "settings" ? <SettingsView /> : globalView === "domains" ? <DomainsView /> : globalView === "changes" ? <ChangesView /> : globalView === "help" ? <HelpView /> : globalView === "recordings" ? <RecordingsView /> : globalView === "tls" ? <TlsView /> : globalView === "feedback" ? <FeedbackView /> : <KnownHostsView />}
        </div>
      )}
      {order.map((id) => <Workspace key={id} s={sessions[id]} visible={!!showWorkspace && id === active} />)}
      {!globalView && !active && <div className="main"><Welcome /></div>}
      <ProfileDialog />
      <SshImportDialog />
      <Prompts />
      <ReconnectPrompt />
      <ConfirmHost />
      {newWebsite && sessions[newWebsite] && <NewWebsiteDialog sid={newWebsite} />}
    </div>
    {/* Outside the grid: these draw floating layers, not columns. */}
    {isMainWindow && <MainWindowJobs />}
    <Toasts />
    <CommandMenu />
    <ContextMenuHost />
    <Tooltips />
    {isDemoSite && <DemoBanner />}
    <ShortcutSheet />
    <StatsPrompt />
    <WhatsNewDialog />
    </>
  );
}
