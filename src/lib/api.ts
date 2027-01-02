// Typed bridge to the Rust engine. Types mirror orbital-core's serde output.
import { countError } from "./errorCounts";
import { countCommand, type UsageCounts } from "./usageCounts";
import { invoke as tauriInvoke, Channel } from "@tauri-apps/api/core";

/** Told about every call that found its server's connection gone and couldn't reconnect (the store marks it lost). */
let onNotConnected: ((sessionId: string) => void) | null = null;
export function setNotConnectedHandler(f: (sessionId: string) => void) {
  onNotConnected = f;
}

/**
 * Reconnects a server quietly (the store's `quietReconnect`): the new session id, or null
 * when it can't (no network, a password nobody saved, …) or shouldn't (not on screen).
 * `involved`: every server the call is about.
 */
type Reconnector = (sessionId: string, involved: string[]) => Promise<string | null>;
let reconnector: Reconnector | null = null;
export function setReconnector(f: Reconnector) {
  reconnector = f;
}

/** One reconnect per lost session, shared by every call that finds it gone at the same time. */
const reconnecting = new Map<string, Promise<string | null>>();
/** Old session id → its replacement, for calls that still use the old one. */
const replacedBy = new Map<string, string>();

/** The store replaced a session itself (Reconnect): calls still holding the old id go to the new one. */
export const noteReplaced = (from: string, to: string) => {
  replacedBy.set(from, to);
  for (const f of onReplaced) f();
};
/** Told whenever a lost server is connected again (transfers waiting for it go on). */
const onReplaced = new Set<() => void>();
export const whenReconnected = (f: () => void) => void onReplaced.add(f);
/** The session that stands for `sid` now. */
export function currentSession(sid: string): string {
  while (replacedBy.has(sid)) sid = replacedBy.get(sid)!;
  return sid;
}

/** Calls that are never repeated on a new connection: connecting itself, and terminals (they died with it). */
export const NO_RETRY = /^(connect|test_connection|disconnect|session_info|open_window|terminal_|open_terminal|close_terminal|resize_terminal|write_terminal|tmux_|start_ai_session)/;

const SESSION_ARGS = ["sessionId", "srcSessionId", "dstSessionId"] as const;

/** The same arguments, pointing at the new session. */
export function withSession(args: Record<string, unknown>, from: string, to: string): Record<string, unknown> {
  const out: Record<string, unknown> = { ...args };
  for (const k of SESSION_ARGS) if (out[k] === from) out[k] = to;
  return out;
}

/** Which of the call's servers was lost: the one the engine names (a copy has two), or the only one. Pure; tested. */
export function lostSession(e: unknown, args?: Record<string, unknown>): string | null {
  const ids = SESSION_ARGS.map((k) => args?.[k]).filter((x): x is string => typeof x === "string");
  const named = (e as { data?: { sessionId?: unknown } | null } | null)?.data?.sessionId;
  return ids.find((x) => x === named) ?? ids[0] ?? null;
}
const isNotConnected = (e: unknown) => !!e && typeof e === "object" && (e as { kind?: string }).kind === "NotConnected";

/**
 * Every backend call. When it finds its server's connection gone, Orbital
 * reconnects quietly if that server is on screen and makes the call once more on
 * the new connection, so a dropped connection goes unnoticed. Only when that
 * fails is the server marked as disconnected (its header offers Reconnect).
 */
async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  try {
    const r = await invokeReconnecting<T>(cmd, args);
    countCommand(cmd);
    return r;
  } catch (e) {
    // For the anonymous statistics: only the command's name and the kind of error.
    countError(cmd, (e as { kind?: unknown } | null)?.kind);
    throw e;
  }
}

async function invokeReconnecting<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  // A call made with the id of a session that was already replaced goes to its replacement.
  for (const k of SESSION_ARGS) {
    const was = args?.[k];
    if (typeof was === "string" && replacedBy.has(was)) args = withSession(args!, was, currentSession(was));
  }
  try {
    return await tauriInvoke<T>(cmd, args);
  } catch (e) {
    const sid = lostSession(e, args);
    if (!isNotConnected(e) || !sid || !args) throw e;
    if (!reconnector || NO_RETRY.test(cmd)) {
      onNotConnected?.(sid);
      throw e;
    }
    let job = reconnecting.get(sid);
    if (!job) {
      job = reconnector(sid, SESSION_ARGS.map((k) => args[k]).filter((x): x is string => typeof x === "string")).finally(() => reconnecting.delete(sid));
      reconnecting.set(sid, job);
    }
    const fresh = await job.catch(() => null);
    if (!fresh) {
      onNotConnected?.(sid);
      throw e;
    }
    replacedBy.set(sid, fresh);
    return await tauriInvoke<T>(cmd, withSession(args, sid, fresh));
  }
}

/** Addresses blocked for good in the firewall, from the Fail2ban tab. */
export interface BlockList {
  installed: boolean;
  active: boolean;
  addresses: string[];
}

export type AuthMethod = "password" | "key" | "agent";
export type SudoMode = "auto" | "never" | "noPassword" | "password";
export type SecretKind = "password" | "keyPassphrase" | "sudoPassword";

/** SFTP is the full SSH workbench; the others are file access only. */
export type Protocol = "sftp" | "ftp" | "ftps" | "webdav" | "webdavs" | "s3";

export interface Profile {
  id: string;
  name: string;
  host: string;
  port: number;
  username: string;
  authMethod: AuthMethod;
  keyPath: string | null;
  sudoMode: SudoMode;
  groupName: string | null;
  color: string | null;
  initialPath: string | null;
  /** Reach this server through another profile (ProxyJump / bastion). */
  jumpProfileId: string | null;
  protocol: Protocol;
  /** S3 region (e.g. us-east-1, auto for Cloudflare R2). */
  region: string | null;
  /** S3: address buckets as host/bucket instead of bucket.host. */
  pathStyle: boolean;
  createdAt: string;
  lastConnectedAt: string | null;
}

export type ProfileInput = Omit<Profile, "id" | "createdAt" | "lastConnectedAt" | "port" | "sudoMode" | "protocol" | "region" | "pathStyle"> & {
  port?: number;
  sudoMode?: SudoMode;
  protocol?: Protocol;
  region?: string | null;
  pathStyle?: boolean;
};

/** One host from ~/.ssh/config, as it would be saved (ssh_config::Candidate). */
export interface SshImportCandidate {
  key: string;
  name: string;
  aliases: string[];
  host: string;
  port: number;
  username: string;
  authMethod: AuthMethod;
  keyPath: string | null;
  /** Key of the candidate this one connects through. */
  jumpKey: string | null;
  /** Only here because another host jumps through it. */
  jumpOnly: boolean;
  importable: boolean;
  source: string | null;
  notes: SshImportNote[];
  /** A saved profile with the same host, port and user. */
  existingId: string | null;
  existingName: string | null;
}
export interface SshImportNote { level: "info" | "warn"; text: string }
export interface SshImportPreview { path: string; found: boolean; candidates: SshImportCandidate[]; notes: SshImportNote[] }
export interface SshImportReport { created: Profile[]; failed: { name: string; error: string }[] }

export interface SessionInfo {
  id: string;
  profileId: string;
  label: string;
  home: string;
  hasSystemd: boolean;
  dockerVersion: string | null;
  elevation: boolean;
  /** Jump hosts the session is tunnelled through, outermost first. */
  via: string[];
  connectedAt: string;
  protocol: Protocol;
}

export interface ConnectOpts {
  acceptFingerprint?: string;
  /** The endpoint the trust dialog showed that fingerprint for. */
  acceptHost?: string;
  acceptPort?: number;
  /** Secret typed for the server being connected to. */
  secret?: string;
  /** Secrets typed for jump hosts on the route, by profile id. */
  hopSecrets?: Record<string, string>;
  /** One-time codes typed for servers on the route, by profile id. */
  codes?: Record<string, string>;
  remember?: boolean;
}

export interface PresenceStatus {
  available: boolean;
  enabled: boolean;
}

export interface ApiError {
  kind:
    | "Ssh" | "Sftp" | "ConnectFailed" | "AuthFailed" | "UnknownHostKey" | "HostKeyMismatch" | "CredentialsRequired"
    | "CodeRequired"
    | "PresenceRequired" | "Secret" | "Db" | "InvalidInput" | "NotFound" | "Remote" | "PermissionDenied" | "Conflict"
    | "ValidationFailed" | "PreflightFailed" | "NotConnected" | "Io" | "Cancelled" | "Other";
  message: string;
  data: any;
}

// ---------- Explain this ----------

export interface AiSettings { provider: AiProvider | "local"; model: string; /** Of a model of your own. */ address: string | null }
export interface ExplainSubject {
  kind: "service" | "container" | "log" | "error" | "command" | "health" | "file" | "change" | "server";
  name: string;
  /** State, exit code and the like. Never environment variables. */
  facts: [string, string][];
  log: string;
}
/** An AI program on this computer that Orbital can open: the user's own, with its own sign-in. */
export interface AiProgram { id: "claude-code" | "codex" | "gemini"; name: string; path: string }
/** The text to review; `hidden` counts the private-looking values taken out. */
export interface ExplainPrepared { text: string; hidden: number; linesLeftOut: number; instructions: string }
export interface ExplainAnswer { answer: string; model: string; cutShort: boolean; sent: string }

export function asApiError(e: unknown): ApiError {
  if (e && typeof e === "object" && "kind" in e && "message" in e) return e as ApiError;
  return { kind: "Other", message: String(e), data: null };
}

export type EntryKind = "file" | "dir" | "symlink" | "other";
export interface FileEntry {
  name: string;
  path: string;
  kind: EntryKind;
  size: number;
  mode: string;
  modeOctal: number;
  mtime: number | null;
  owner: string | null;
  group: string | null;
  uid: number | null;
  gid: number | null;
  hidden: boolean;
}

/** What quick look shows of a file (fileops.rs `Peek`). */
export interface FilePeek { kind: "text" | "picture" | "bigPicture" | "other"; size: number; mime: string | null; data: string | null; start: string; end: string | null }
/** Something deleted in Files that can still be put back (trash.rs). `root`: it's in root's trash. */
export interface TrashRef { id: string; root: boolean }
export interface TrashItem extends TrashRef { path: string; dir: boolean; /** Unix seconds. */ deleted: number; bytes: number | null }
export interface SizeReport { folders: { path: string; bytes: number }[]; total: number | null; timedOut: boolean }

export interface FileContent {
  path: string;
  content: string;
  size: number;
  mtime: number | null;
  modeOctal: number;
  writable: boolean;
}

export interface Validator {
  name: string;
  command: string;
  stage: "preInstall" | "postInstall" | "local";
}

export interface SafeWriteReport {
  path: string;
  bytes: number;
  privileged: boolean;
  backupPath: string | null;
  validator: string | null;
  validatorOutput: string | null;
  newMtime: number | null;
  suggestedReload: string | null;
}

export interface ExecOutput {
  stdout: string;
  stderr: string;
  exitCode: number;
  durationMs: number;
}

export interface Disk {
  filesystem: string;
  fsType: string;
  mount: string;
  totalBytes: number;
  usedBytes: number;
  availableBytes: number;
  usedPercent: number;
}

export interface Proc {
  pid: number;
  user: string;
  cpuPercent: number;
  memPercent: number;
  rssKb: number;
  command: string;
}

/** Where the memory goes (bytes); used + buffCache + free = memTotal, like `free`. */
export interface MemoryDetail {
  /** RAM in the machine, when the server's /sys says. */
  installed: number | null;
  used: number;
  buffCache: number;
  free: number;
  buffers: number;
  pageCache: number;
  anon: number;
  shared: number;
  slabReclaimable: number;
  slabUnreclaimable: number;
  kernelStack: number;
  pageTables: number;
  dirty: number;
  committed: number;
  commitLimit: number;
  active: number;
  inactive: number;
  swapCached: number;
  hugePages: number;
}

export interface Metrics {
  hostname: string;
  osName: string;
  kernel: string;
  cpuModel: string;
  cores: number;
  load: [number, number, number];
  memTotal: number;
  memAvailable: number;
  memUsed: number;
  memCached: number;
  swapTotal: number;
  swapUsed: number;
  memory: MemoryDetail;
  uptimeSecs: number;
  disks: Disk[];
  net: { name: string; rxBytes: number; txBytes: number }[];
  processes: Proc[];
  cpuPercent: number | null;
  perCorePercent: number[];
  netRxPerSec: number | null;
  netTxPerSec: number | null;
  sampledAtMs: number;
}

export interface Service {
  unit: string;
  load: string;
  active: string;
  sub: string;
  description: string;
  unitFileState: string | null;
}

export interface ServiceDetail {
  unit: string;
  properties: Record<string, string>;
  logs: string;
}

export type ServiceAction = "start" | "stop" | "restart" | "reload" | "enable" | "disable";

export interface ActionReport {
  command: string;
  preflight: [string, string] | null;
  output: ExecOutput;
}

export interface Container {
  id: string;
  names: string;
  image: string;
  state: string;
  status: string;
  ports: string;
  createdAt: string;
  composeProject: string | null;
  composeService?: string | null;
}

export interface ContainerStats {
  id: string;
  name: string;
  cpuPercent: string;
  memUsage: string;
  memPercent: string;
  netIo: string;
  blockIo: string;
  pids: string;
}

export type ContainerAction = "start" | "stop" | "restart" | "pause" | "unpause" | "remove" | "forceRemove";

export type AuditCategory = "connection" | "file" | "config" | "service" | "docker" | "terminal" | "command" | "security" | "dns" | "uptime" | "notify" | "agent";

export type AgentLevel = "off" | "look" | "propose";
export interface AgentAccessState { enabled: boolean; running: boolean; error: string | null; port: number; token: string | null; levels: Record<string, AgentLevel> }
/** A change an AI agent wants to make and is waiting for an answer on. */
export interface AgentRequest {
  id: string; agent: string; server: string;
  kind: "restartService" | "reloadService" | "restartContainer" | "editConfig" | "updateApp" | "runCommand";
  target: string; reason: string; command: string | null; sudo: boolean; oldText: string | null; newText: string | null; expiresAt: number;
  /** For an update: the data copied first, and what isn't. */
  copied: string[]; notCopied: string[];
}

export interface CompareSection { id: string; title: string; same: number; rows: { name: string; left: string | null; right: string | null }[] }
export interface Diagnosis {
  host: string; up: boolean; answer: string;
  steps: { title: string; state: "ok" | "warn" | "bad"; detail: string }[];
  fix: { kind: "service" | "container"; name: string; action: "start" | "restart"; label: string } | null;
}
export interface BackupCheck { id: string; weekly: boolean; at: number | null; ok: boolean; detail: string }
export interface StatusSpec { title: string; checks: { name: string; url: string }[] }
export interface StatusPage { spec: StatusSpec | null; folder: string }
export interface AutoDeploy { on: boolean; healthUrl: string | null; telegram: boolean; lastAt: number | null; lastOk: boolean; lastMessage: string | null }

// ---------- monitoring history (metric_store.rs) ----------
/** One bucket of a server's history (Unix seconds; % for cpu, mem, disk; bytes/s for rx, tx). */
export interface MetricPoint { t: number; cpu: number | null; mem: number; disk: number | null; load: number; rx: number | null; tx: number | null; uptime: number | null }
export interface ProcSample { name: string; user: string; pid: number; cpu: number; mem: number; rssKb: number }
export interface Moment { t: number; procs: ProcSample[]; disks: { mount: string; used: number; total: number }[] }
/** One disk over a range: [time, bytes used] points, growth per day, when it fills (Unix seconds). */
export interface DiskSeries { mount: string; total: number; points: [number, number][]; perDay: number | null; fullAt: number | null }
/** From the server's own records (the incident timeline). */
export interface ServerEvent { t: number; kind: "boot" | "failed" | "service" | "oom" | "package" | "signin" | "file"; bad: boolean; title: string; detail: string }
/** From the server's own sign-in, sudo and account records (Activity → This server). */
export interface HostEvent { t: number; kind: "signin" | "failed" | "sudo" | "su" | "account" | "cron" | "keys"; bad: boolean; user: string; address: string; title: string; detail: string; key: string | null }
export interface HostLog { events: HostEvent[]; source: string; partial: boolean }
/** Something that happened on a server: "restart", or the audit category of a change Orbital made. */
export interface MetricEvent { t: number; kind: string; action: string; target: string | null; ok: boolean }
export interface UptimeRangePoint { t: number; latencyMs: number | null; down: number; total: number }
export interface UptimeRange { checkId: string; checks: number; upPercent: number | null; avgLatencyMs: number | null; points: UptimeRangePoint[] }

// ---------- alerts elsewhere (notify.rs) ----------
export type AlertKind = "health" | "uptime" | "jobs";
export interface AlertOut { kind: AlertKind; level: "bad" | "ok" | "warn"; title: string; body: string }
export type SmtpSecurity = "startTls" | "tls" | "none";
export type ChannelConfig =
  | { kind: "telegram"; chatId: string; chatName: string }
  | { kind: "email"; host: string; port: number; security: SmtpSecurity; username: string; from: string; to: string[] }
  | { kind: "agent"; profileId: string; server: string };
export interface QuietHours { from: string; to: string }
export interface NotifyChannel { id: string; name: string; enabled: boolean; events: AlertKind[]; config: ChannelConfig; quiet: QuietHours | null; createdAt: string }
/** `secret` is the bot token or SMTP password; empty keeps the saved one when editing. */
export interface NotifyChannelInput { name: string; enabled: boolean; events: AlertKind[]; config: ChannelConfig; secret: string; quiet: QuietHours | null }
export interface TelegramChat { id: string; name: string; kind: string }
export interface TelegramBot { username: string; chats: TelegramChat[] }
export interface SendResult { channelId: string; channel: string; ok: boolean; error: string | null }
export interface AuditEvent {
  seq: number;
  id: string;
  ts: string;
  profileId: string | null;
  server: string | null;
  actor: string;
  category: AuditCategory;
  action: string;
  target: string | null;
  command: string | null;
  outcome: "success" | "failure" | "denied";
  exitCode: number | null;
  durationMs: number | null;
  details: any;
  prevHash: string;
  hash: string;
}

export interface KnownHost {
  host: string;
  port: number;
  algorithm: string;
  fingerprint: string;
  addedAt: string;
}

export interface ToolPath {
  path: string;
  isDir: boolean;
}

/** Well-known server software found on a host. */
export interface DetectedTool {
  id: string;
  name: string;
  category: string;
  running: boolean;
  binary: string | null;
  unit: string | null;
  unitState: string | null;
  paths: ToolPath[];
  /** Installed on the server itself (binary, unit or a host process). */
  onHost: boolean;
  /** Running containers whose image is this program. */
  containers: string[];
}

export interface NginxLocation {
  path: string;
  proxyPass: string | null;
  root: string | null;
  line: number;
}

export interface NginxSite {
  file: string;
  line: number;
  serverNames: string[];
  listens: string[];
  ssl: boolean;
  sslCertificate: string | null;
  root: string | null;
  redirect: string | null;
  locations: NginxLocation[];
}

export interface NginxUpstream {
  name: string;
  servers: string[];
  file: string;
  line: number;
}

export interface NginxConfig {
  testOk: boolean;
  testOutput: string;
  files: { path: string; lines: number }[];
  sites: NginxSite[];
  upstreams: NginxUpstream[];
}

export interface TransferReport {
  files: number;
  dirs: number;
  bytes: number;
  skipped: number;
}

// ---------- uptime checks (run from this Mac) ----------

export type CheckKind = "http" | "tcp";
export type CheckState = "unknown" | "up" | "down";

export interface CheckInput {
  name: string;
  kind: CheckKind;
  /** A URL (http) or host:port (tcp). */
  target: string;
  expectedStatus?: number | null;
  contains?: string | null;
  intervalMinutes: 1 | 5 | 15;
  paused?: boolean;
  /** Send its alerts to notification channels (default yes). */
  alerts?: boolean;
  /** One more alert when it has been down for an hour. */
  remindHour?: boolean;
}

export interface Check {
  id: string;
  name: string;
  kind: CheckKind;
  target: string;
  expectedStatus: number;
  contains: string | null;
  intervalMinutes: 1 | 5 | 15;
  paused: boolean;
  createdAt: string;
  alerts?: boolean;
  remindHour?: boolean;
}

export interface CheckResult {
  at: string;
  up: boolean;
  latencyMs: number | null;
  statusCode: number | null;
  error: string | null;
  certExpires: string | null;
  /** Set when the TLS certificate expires within 14 days. */
  warning: string | null;
}

export interface StateChange {
  at: string;
  up: boolean;
  error: string | null;
}

export interface CheckStatus {
  check: Check;
  state: CheckState;
  last: CheckResult | null;
  /** Latest results, oldest first. */
  recent: CheckResult[];
  uptime24h: number | null;
  uptime7d: number | null;
  lastError: StateChange | null;
  since: string | null;
  /** Newest first. */
  changes: StateChange[];
}

export type UptimeEvent =
  | { type: "result"; checkId: string; result: CheckResult }
  | { type: "changed"; checkId: string; name: string; target: string; change: "wentDown" | "recovered"; error: string | null }
  | { type: "certWarning"; checkId: string; name: string; message: string };

// ---------- port forwarding, live logs, deploys ----------

export interface TunnelInfo {
  id: string;
  sessionId: string;
  localPort: number;
  remoteHost: string;
  remotePort: number;
  openConnections: number;
  totalConnections: number;
  bytes: number;
  label: string | null;
  /** A SOCKS5 proxy: each connection names its destination (remoteHost/remotePort unused). */
  socks?: boolean;
  /** Why the server refused the last connection (null while it works). */
  lastError: string | null;
}

// ---------- Docker images and volumes, System, service limits ----------

export interface DockerImage { id: string; reference: string | null; size: number; created: string; usedBy: string[]; running: boolean }
export interface DockerVolume { name: string; driver: string; mountpoint: string; created: string; size: number | null; usedBy: string[]; project: string | null }
export interface DockerNetwork { id: string; name: string; driver: string; scope: string; project: string | null; usedBy: string[]; builtin: boolean }
export interface DockerStorage { installed: boolean; images: DockerImage[]; volumes: DockerVolume[]; networks?: DockerNetwork[]; buildCache: number | null; error: string | null }
export interface ContainerLimits { memoryMb?: number | null; cpus?: number | null; restart?: string | null; maxRetries?: number | null }
export interface ContainerLimitsState { limits: ContainerLimits; composeProject: string | null }
export type RebootWhen = { kind: "inMinutes"; minutes: number } | { kind: "at"; time: string };
export type ImageAction =
  | { kind: "pull"; reference: string }
  | { kind: "remove"; id: string }
  | { kind: "pruneDangling" }
  | { kind: "pruneUnused" }
  | { kind: "pruneBuildCache" }
  | { kind: "removeNetwork"; name: string }
  | { kind: "pruneNetworks" };
/** What one Prune removes (images.rs `PruneChoice`); never volumes. */
export interface PruneChoice { containers: boolean; images: "none" | "untagged" | "unused"; networks: boolean; buildCache: boolean; olderHours: number | null }
export interface PruneResult { reclaimed: number; failed: string[]; storage: DockerStorage }
export interface ImageResult { output: string; reclaimed: number | null; storage: DockerStorage }

export interface SystemSettings {
  hostname: string;
  hostsHasName: boolean;
  timezone: string | null;
  timedatectl: boolean;
  ntp: boolean | null;
  synchronized: boolean | null;
  syncService: string | null;
  now: number;
  /** Server clock minus this computer's, in seconds. */
  skewSecs: number | null;
  timezones: string[];
  /** A restart or shutdown already scheduled. */
  scheduled: { at: number; mode: string } | null;
}

export interface ServiceLimits {
  restart?: string | null;
  restartSec?: number | null;
  memoryMax?: string | null;
  cpuQuota?: string | null;
  tasksMax?: number | null;
  nofile?: number | null;
  nice?: number | null;
}
export interface LimitsState { unit: string; ours: ServiceLimits; effective: [string, string][]; otherDropins: string[]; active: boolean }

export interface SiteProbe { url: string; status: number | null; error: string | null }
export interface SiteTest { configOk: boolean; configOutput: string; server: SiteProbe; internet: SiteProbe }

export interface InstallOption { id: string; name: string; category: string; hint: string; apt: string[]; dnf: string[] }

export type MoveMode = "copy" | "move";
export interface MountCopy { source: string; volume: string | null; dest: string }
export interface PortMap { hostIp: string; hostPort: number | null; container: string }
export interface EnvVar { key: string; value: string | null; secret: boolean }
export interface MovePlan { name: string; image: string; imageId: string; repoDigest: string | null; running: boolean; runArgs: string[]; envCount: number; hostPorts: number[]; copies: MountCopy[]; network: string | null; notes: string[]; ports: PortMap[]; args: string[]; envVars: EnvVar[]; hints: string[]; ties: MoveTie[] }
/** A setting that may only make sense on the old server. */
export interface MoveTie { kind: "source-address" | "private-address" | "public-address" | "limit" | "extra-host"; what: string; found: string | null; key: string | null; arg: number | null; advice: string }
/** Changes made in the Move dialog. */
export interface MoveOptions { ports?: PortMap[]; args?: string[]; envSet?: Record<string, string>; envRemove?: string[]; drop?: string[] }
export interface MovePreview { plan: MovePlan; clashes: { noDocker: boolean; name: boolean; ports: number[]; paths: string[] }; target: string }

// ---------- sign-ins and log search ----------
export interface LoginSession { user: string; tty: string; from: string; when: string }
export interface Count { key: string; count: number }
export interface LoginsReport { now: LoginSession[]; recent: LoginSession[]; failed: number; topAddresses: Count[]; topUsers: Count[]; source: string }
export interface TrafficRequest { time: string; ts: number | null; ip: string; user: string; host: string; method: string; path: string; protocol: string; status: number; bytes: number; referer: string; agent: string; durationMs: number | null; upstream: string; upstreamStatus: string; source: string; raw: string }
export interface TrafficConnection { local: string; localPort: number; remote: string; remotePort: number; direction: "in" | "out"; process: string; name: string; loopback: boolean }
export interface TrafficSource { path: string; host: string; lines: number }
export interface TrafficReport { requests: TrafficRequest[]; connections: TrafficConnection[]; sources: TrafficSource[]; truncated: boolean; nginx: boolean; siteLogging: boolean }
export interface SeenName { name: string; kind: "tls" | "http"; direction: "in" | "out"; count: number; addresses: string[]; sample: string; last: number | null }
export interface CaptureReport { names: SeenName[]; packets: number; seconds: number; problem: string }
export type SearchSource = "journal" | "files";
export interface LogSearch { hits: { file: string; line: string }[]; truncated: boolean; total: number }

// ---------- Docker Compose stacks ----------
export interface Stack { name: string; status: string; files: string[]; running: boolean; ours: boolean }
export type StackAction = "up" | "pullUp" | "restart" | "down" | "logs";
/** A ready-made app (apps.rs): installed as a stack on 127.0.0.1:port. */
/** Docker and its CLI plugins; `source`: "docker-ce" (Docker's own repository), "docker.io", "moby-engine" or "". */
export interface DockerPlugins { docker: boolean; compose: boolean; buildx: boolean; source: string; version: string }
export interface AppOption { id: string; name: string; category: string; hint: string; port: number; firstSteps: string; memoryMb: number; images: string[] }
export interface AppInstalled { name: string; app: string; port: number; started: boolean; output: string; shown: { label: string; value: string }[]; firstSteps: string }

// ---------- services made by Orbital ----------
export type RestartPolicy = "always" | "onFailure" | "no";
export interface ServiceSpec { name: string; description: string; command: string; workdir: string | null; user: string | null; restart: RestartPolicy; env: [string, string][]; envFile?: string | null }

// ---------- scheduled backups ----------
export type BackupSource = { kind: "folder"; path: string } | { kind: "database"; engine: DbKind; name: string; container?: string | null };
export interface BackupSchedule { every: "hour" | "day" | "week" | "month"; weekday: number; hour: number; minute: number; monthday?: number }
export interface BackupJob { id: string; name: string; source: BackupSource; schedule: BackupSchedule; keep: number; /** Where backups go; none: /var/backups/orbital/<id>. */ dir?: string | null; /** Also copied to S3-compatible storage. */ offsite?: Offsite | null }
export interface Offsite { storage: string; name: string; bucket: string; folder: string }
export interface BackupFile { path: string; bytes: number; at: number }
export interface BackupStatus { job: BackupJob; files: BackupFile[]; lastRun: number | null; lastError: string | null; scheduled: boolean }
export type RestoreTo = "copy" | "original";

// ---------- nginx routes ----------
export type RouteTarget =
  | { kind: "app"; host: string; port: number; keepPrefix: boolean; websockets: boolean }
  | { kind: "folder"; dir: string }
  | { kind: "redirect"; to: string; code: number };
export interface Route { path: string; exact: boolean; target: RouteTarget }
export type RouteChange = { op: "add"; route: Route } | { op: "replace"; spec: string; route: Route } | { op: "remove"; spec: string };
export interface RouteInfo { spec: string; line: number; route: Route | null; summary: string; text: string }
export interface RoutesView { file: string; line: number; routes: RouteInfo[] }
export interface RouteChangeReport { file: string; before: string; after: string; applied: boolean; backupPath: string | null; reloaded: boolean; reloadOutput: string }

export type FeedbackKind = "problem" | "idea" | "praise" | "other";
export interface FeedbackInput { kind: FeedbackKind; about: string; message: string; contact: string }

export interface ExportChoice { servers: boolean; snippets: boolean; uptime: boolean }
export interface Imported { servers: number; snippets: number; uptime: number; skipped: number; ids: Record<string, string>; local: Record<string, string>; problems: string[] }
export interface SshLogin { pid: number; user: string; tty: string; secs: number | null; from: string | null }
export interface PortUse { port: number; connections: number; peers: string[]; process: string | null }
export interface Connections { ssh: SshLogin[]; ports: PortUse[]; outgoing: number }
export interface TunnelInterface { name: string; kind: string; up: boolean }
export interface TunnelPeer { kind: "wireguard" | "openvpn" | "ipsec"; name: string; key: string | null; remote: string | null; allowedIps: string | null; sinceSecs: number | null; up: boolean; rx: number | null; tx: number | null }
export interface Tunnels { interfaces: TunnelInterface[]; peers: TunnelPeer[] }
export interface SudoLine { file: string; who: string; text: string; noPassword: boolean; ours: boolean }
export interface SudoReport { rules: SudoLine[]; login: string; loginGroups: string[]; readable: boolean }
export interface DockerFinding { container: string; level: "high" | "medium" | "low"; title: string; detail: string }
export interface AutoUpdates { manager: string; installed: boolean; enabled: boolean; reboot: boolean; rebootTime: string }
export interface NetInterface { name: string; up: boolean; mac: string; mtu: number; addresses: string[] }
export interface NetInfo { interfaces: NetInterface[]; routes: { to: string; via: string; interface: string }[]; dns: string[] }
export interface StatsState { available: boolean; enabled: boolean; details: boolean; name: string }
/** Counted by the UI, every name from a fixed list (the engine's `stats::Usage`). */
export interface StatsUsage extends UsageCounts { lastSession?: string; language: string; theme: string; settings: string[] }

export type NetCheck = "ping" | "dns" | "port" | "http" | "trace";
export interface NetResult { ok: boolean; summary: string; output: string; command: string }

export type LogSource = { type: "file"; path: string } | { type: "unit"; unit: string } | { type: "container"; id: string };
export type LogMessage = { type: "data"; text: string } | { type: "end"; code: number | null };

export type RestartKind = "none" | "service" | "compose" | "command";
export interface AppInput { name: string; path: string; branch: string; build: string; restartKind: RestartKind; restartTarget: string | null; /** The folder on this computer it is copied from, when it has no repository. */ localFolder?: string | null }
export interface App extends AppInput { id: string; profileId: string; createdAt: string }
export interface Commit { id: string; short: string; author: string; when: string; subject: string }
export interface Checkout { head: string | null; branch: string | null; remote: string | null; dirty: string[]; recent: Commit[] }
export interface DeployRecord {
  id: string;
  appId: string;
  kind: "deploy" | "rollback";
  startedAt: string;
  finishedAt: string | null;
  fromCommit: string | null;
  toCommit: string | null;
  outcome: "running" | "success" | "failure";
  summary: string | null;
}
export type DeployEvent =
  | { type: "step"; name: string }
  | { type: "output"; text: string }
  | { type: "stepEnd"; ok: boolean; code: number | null }
  | { type: "done"; ok: boolean; record: DeployRecord };

// ---------- put my project online (orbital_core::project) ----------
export type ProjectKind = "service" | "docker" | "compose" | "pages";
/** One way to run a project, as Orbital suggests it. */
export interface ProjectWay {
  kind: ProjectKind;
  title: string;
  build: string;
  start: string;
  port: number | null;
  innerPort: number | null;
  output: string;
  node: number | null;
  needs: { id: string; title: string }[];
  warnings: string[];
  blocker: string | null;
}
export interface ProjectSetting { name: string; example: string; value: string }
export interface ProjectPlan {
  dir: string;
  ways: ProjectWay[];
  settings: ProjectSetting[];
  envTracked: boolean;
  folders: string[];
  branch: string | null;
  user: string;
  /** A swap file to offer, in MB, when memory is short for a build. */
  swapMb: number | null;
  memoryMb: number | null;
}
export interface ProjectRead { plan: ProjectPlan; unknown: string | null }
export interface ProjectKey { public: string; url: string; page: string | null }
export interface ProjectSpec {
  name: string;
  sub: string;
  kind: ProjectKind;
  build: string;
  start: string;
  port: number | null;
  innerPort: number | null;
  output: string;
  node: number | null;
  needs: string[];
  swapMb: number | null;
  env: [string, string][];
  branch: string | null;
  localFolder: string | null;
}
export interface ProjectStarted {
  ok: boolean;
  failed: string | null;
  output: string;
  appId: string | null;
  unit: string | null;
  port: number | null;
  moved: boolean;
  open: boolean;
  http: number | null;
  root: string | null;
}

// ---------- scheduled jobs ----------

export interface CronJob {
  source: "user" | "system";
  user: string;
  file: string | null;
  line: number;
  schedule: string;
  command: string;
  note: string | null;
  paused: boolean;
  description: string;
  nextRuns: string[];
  lastRun: string | null;
  /** How that run failed ("exit 3", "signal 9"); only known when cron records it. */
  lastFailed: string | null;
  raw: string;
}

export interface CronReport {
  jobs: CronJob[];
  timers: { unit: string; activates: string; calendar: string | null; next: string | null; last: string | null; description: string | null }[];
  periodic: { period: string; path: string }[];
  serverNow: string | null;
  timezone: string | null;
  complete: boolean;
  /** Whether cron records which jobs failed: it does, it can but isn't asked to, or it can't. */
  failures: "on" | "off" | "none";
}

export type CronChange =
  | { type: "add"; schedule: string; command: string; note: string | null }
  | { type: "update"; raw: string; schedule: string; command: string; note: string | null }
  | { type: "delete"; raw: string }
  | { type: "pause"; raw: string }
  | { type: "resume"; raw: string };

export interface CronPreview { description: string; nextRuns: string[]; error: string | null }

// ---------- resource usage ----------

export interface DiskUsage {
  path: string;
  total: number;
  entries: { name: string; path: string; bytes: number; isDir: boolean }[];
  fsSize: number | null;
  fsUsed: number | null;
  fsFree: number | null;
  mount: string | null;
  partial: boolean;
}

export interface UsageGroup { name: string; processes: number; cpu: number; rssBytes: number }
export interface ProcessReport {
  cores: number;
  method: "sampled" | "ps";
  processes: { pid: number; user: string; command: string; cpu: number; memPercent: number; rssBytes: number; unit: string | null }[];
  byProgram: UsageGroup[];
  byService: UsageGroup[];
  byUser: UsageGroup[];
}

// ---------- user accounts ----------

export interface UserKey {
  user: string;
  line: string;
  algorithm: string;
  comment: string;
  fingerprint: string | null;
  options: string | null;
  weak: string | null;
  also: string[];
}
export interface KeyAudit {
  keys: UserKey[];
  complete: boolean;
}
export interface Holds {
  supported: boolean;
  names: string[];
}
export interface HostEntry {
  line: string;
  address: string;
  names: string[];
  fixed: boolean;
}
export interface BootTime {
  summary: string | null;
  slowest: { unit: string; time: string }[];
}

export interface UserAccount {
  /** YYYY-MM-DD after which the account can't sign in. */
  expires?: string | null;
  name: string;
  uid: number;
  gid: number;
  primaryGroup: string | null;
  groups: string[];
  fullName: string;
  home: string;
  shell: string;
  system: boolean;
  admin: boolean;
  passwordStatus: string | null;
  passwordChanged: string | null;
  sshKeys: number | null;
  canLogin: boolean;
}

export interface UsersReport {
  users: UserAccount[];
  groups: { name: string; gid: number; members: string[] }[];
  shells: string[];
  uidMin: number;
  adminGroup: string | null;
  complete: boolean;
}

export interface NewUser {
  name: string;
  fullName: string | null;
  shell: string | null;
  createHome: boolean;
  home: string | null;
  primaryGroup: string | null;
  groups: string[];
  uid: number | null;
  expires: string | null;
  system: boolean;
  sshKeys: string[];
  mustChangePassword: boolean;
}

export type UserChange =
  | { type: "groups"; groups: string[] }
  | { type: "shell"; shell: string }
  | { type: "fullName"; fullName: string }
  | { type: "expire"; date: string | null }
  | { type: "forcePasswordChange" }
  | { type: "lock" }
  | { type: "unlock" }
  | { type: "password"; mustChange: boolean }
  | { type: "addKey"; key: string }
  | { type: "delete"; removeHome: boolean };

// ---------- Apache, HAProxy ----------

export interface ApacheStatus {
  testOk: boolean;
  testOutput: string;
  vhosts: { serverName: string; aliases: string[]; port: number; file: string; line: number }[];
  modules: string[];
  serverRoot: string | null;
  documentRoot: string | null;
  managesSites: boolean;
  sites: { name: string; file: string; enabled: boolean }[];
}

export interface HaServer { name: string; address: string; options: string; status: string | null; sessions: number | null; check: string | null }
export interface HaSection {
  kind: "frontend" | "backend" | "listen";
  name: string;
  line: number;
  binds: string[];
  mode: string | null;
  balance: string | null;
  defaultBackend: string | null;
  useBackends: string[];
  servers: HaServer[];
  status: string | null;
}
export interface HaproxyStatus { configFile: string; testOk: boolean; testOutput: string; sections: HaSection[]; socket: string | null }
export type HaServerState = "ready" | "drain" | "maint";

// ---------- databases ----------

export type DbKind = "postgres" | "mysql" | "mongo";
export type BackupFormat = "native" | "sqlGz";

export interface DbInfo {
  name: string;
  sizeBytes: number | null;
  connections: number | null;
  tables: number | null;
  system: boolean;
}

export interface DbServer {
  version: string | null;
  databases: DbInfo[];
  connections: number | null;
  maxConnections: number | null;
  error: string | null;
}

export interface RedisInfo {
  version: string | null;
  role: string | null;
  uptimeSecs: number | null;
  connectedClients: number | null;
  usedMemory: number | null;
  maxMemory: number | null;
  evictionPolicy: string | null;
  hits: number | null;
  misses: number | null;
  lastSave: number | null;
  lastSaveOk: boolean | null;
  aofEnabled: boolean | null;
  configFile: string | null;
  keyspace: { db: number; keys: number; expires: number }[];
  error: string | null;
}

export interface RedisSettings { settings: { key: string; value: string }[]; passwordSet: boolean | null; configFile: string | null; error: string | null }
export interface MemcachedInfo {
  version: string | null; port: number | null; uptimeSecs: number | null; threads: number | null; connections: number | null; items: number | null;
  bytes: number | null; limitBytes: number | null; hits: number | null; misses: number | null; evictions: number | null; configFile: string | null; error: string | null;
}

export type RedisAction = "snapshot" | "flushAll" | { flushDb: number };

// ---------- server details ----------

export interface SystemInfo {
  hostname: string | null;
  fqdn: string | null;
  os: string | null;
  kernel: string | null;
  arch: string | null;
  virtualization: string | null;
  vendor: string | null;
  product: string | null;
  cpuThreads: number | null;
  bootTime: string | null;
  timezone: string | null;
  addresses: { interface: string; address: string }[];
  gateway: string | null;
  dns: string[];
  usersLoggedIn: number | null;
  processes: number | null;
  failedUnits: string[];
  updates: number | null;
  securityUpdates: number | null;
  rebootRequired: boolean;
  packageManager: string | null;
  securityModule: string | null;
}

// ---------- docker compose ----------

export type ComposeAction = "up" | "restart" | "pull";

export interface ComposeTarget {
  project: string;
  files: string[];
  workingDir: string | null;
  service: string | null;
}

// ---------- open ports ----------

export interface ListeningPort {
  protocol: "tcp" | "udp";
  address: string;
  port: number;
  /** all interfaces, this server only, or one specific address */
  scope: "all" | "local" | "address";
  process: string | null;
  pid: number | null;
  unit: string | null;
  /** What the firewall does with traffic from the internet; null with no active firewall or for local ports. */
  firewall: "open" | "blocked" | "restricted" | "docker" | null;
}

export interface PortsReport {
  ports: ListeningPort[];
  source: string;
  complete: boolean;
  firewallActive: boolean;
}

// ---------- ufw ----------

export interface UfwRule {
  number: number;
  to: string;
  action: "ALLOW" | "DENY" | "REJECT" | "LIMIT";
  direction: "IN" | "OUT" | "FWD";
  from: string;
  v6: boolean;
  comment: string | null;
  raw: string;
}

export interface UfwStatus {
  active: boolean;
  defaultIncoming: string | null;
  defaultOutgoing: string | null;
  logging: string | null;
  rules: UfwRule[];
  added: string[];
  apps: string[];
}

export interface UfwRuleInput {
  action: "allow" | "deny" | "reject" | "limit";
  direction: "in" | "out";
  port: string | null;
  protocol: "any" | "tcp" | "udp";
  address: string | null;
  app: string | null;
  comment: string | null;
}

export type UfwRuleRef = Pick<UfwRule, "number" | "raw">;

// ---------- firewalld ----------

export interface FirewalldZone {
  name: string;
  /** `default` and `%%REJECT%%` refuse what no rule matches, `DROP`, `ACCEPT`. */
  target: string;
  interfaces: string[];
  sources: string[];
  services: string[];
  ports: string[];
  richRules: string[];
}

export interface FirewalldStatus {
  active: boolean;
  defaultZone: string;
  zones: FirewalldZone[];
  servicePorts: Record<string, string[]>;
  services: string[];
  /** The zone this SSH connection comes through. */
  zone: string;
  outsideZone: string;
}

export interface FirewalldRule {
  zone: string;
  action: "allow" | "drop" | "reject";
  service: string | null;
  port: string | null;
  protocol: "tcp" | "udp" | "both";
  address: string | null;
}

export interface FirewalldItem {
  kind: "service" | "port" | "rich";
  value: string;
}

// ---------- fail2ban ----------

export interface Jail {
  name: string;
  currentlyFailed: number;
  totalFailed: number;
  currentlyBanned: number;
  totalBanned: number;
  banned: string[];
  watching: string[];
  bantime: string | null;
  findtime: string | null;
  maxretry: string | null;
  ignoreIp: string[];
}

/** Fail2ban → Protection: `maxRetry` failures within `findTimeMins` ban for `banTimeMins` (-1 = for good). */
export interface SshProtection {
  maxRetry: number; findTimeMins: number; banTimeMins: number; increment: boolean; ignoreSelf: boolean; recidive: boolean; ignore: string[];
  /** Slow attacks: `slowMaxRetry` failures within `slowFindTimeMins` also ban (jail sshd-slow). */
  slow: boolean; slowMaxRetry: number; slowFindTimeMins: number; slowBanTimeMins: number;
}
/** A jail's limits (Fail2ban → More jails): `maxRetry` failures within `findTimeMins` ban for `banTimeMins` (-1 = for good). */
export interface JailSetting { name: string; enabled: boolean; maxRetry: number; findTimeMins: number; banTimeMins: number }
export interface JailOption { name: string; label: string; hint: string; available: boolean; log: string; setting: JailSetting | null }
export interface Fail2banStatus {
  version: string | null;
  running: boolean;
  error: string | null;
  jails: Jail[];
  clientIp: string | null;
}

// ---------- new website ----------

export type SiteKind = { kind: "static"; root: string; spa?: boolean } | { kind: "proxy"; port: number };
export interface WebsiteInput { domain: string; includeWww: boolean; site: SiteKind }
export type SiteLayout = "sitesAvailable" | "confD";
export interface WebsitePlan {
  domain: string;
  names: string[];
  layout: SiteLayout;
  file: string;
  enabledLink: string | null;
  root: string | null;
  rootExists: boolean;
  content: string;
  /** Why it can't be created as it stands. Empty: good to go. */
  blockers: string[];
  /** nginx is broken by its default site pointing at deleted certificates; turning it off repairs it. */
  defaultOffFixes: boolean;
  defaultMissing: string[];
  /** Enabled files that break nginx (deleted certificate, dangling link). */
  brokenSites: BrokenSite[];
}
export interface BrokenSite { file: string; link: boolean; missing: string[]; dangling: boolean; stock: boolean }
export interface WebsiteReport { plan: WebsitePlan; write: SafeWriteReport; rootCreated: boolean; reloaded: boolean; reloadOutput: string }

// ---------- certbot ----------

export interface Certificate {
  name: string;
  domains: string[];
  expires: string | null;
  daysLeft: number | null;
  valid: boolean;
  keyType: string | null;
  certificatePath: string | null;
  privateKeyPath: string | null;
  status: string;
  /** How a renewal proves the names: nginx, webroot, dns-cloudflare, manual, … */
  authenticator?: string | null;
  /** Something reloads the web server after a renewal. */
  reloads?: boolean;
}

export interface CertbotStatus {
  version: string | null;
  certificates: Certificate[];
  autoRenew: { via: string; active: boolean; nextRun: string | null } | null;
  plugins: string[];
  error: string | null;
  /** Another certbot run holds the lock; the list is unavailable for now. */
  busy: boolean;
  /** Providers whose DNS token is on the server already. */
  dnsTokens: DnsProvider[];
}

export type DnsProvider = "cloudflare" | "digitalocean" | "linode";

/** A certificate proved by a DNS record, wildcards included. */
export interface DnsIssueRequest {
  domains: string[];
  email: string | null;
  provider: DnsProvider;
  staging: boolean;
  agreeTos: boolean;
  /** Change this certificate to exactly these names. */
  certName?: string | null;
}

export type CertMethod = "nginx" | "apache" | "webroot" | "standalone";

export interface IssueRequest {
  domains: string[];
  email: string | null;
  method: CertMethod;
  webroot: string | null;
  redirect: boolean;
  staging: boolean;
  agreeTos: boolean;
  /** Change this certificate to exactly these names. */
  certName?: string | null;
}

export type RenewMode = "dryRun" | "renew" | "force";

// ---------- sshd ----------

export interface SshdCheck {
  id: string;
  title: string;
  level: "bad" | "warn" | "ok" | "info";
  setting: string;
  value: string;
  advice: string;
}

export interface SshdReport {
  version: string | null;
  testOk: boolean;
  testOutput: string;
  readable: boolean;
  checks: SshdCheck[];
  settings: Record<string, string>;
  configFiles: string[];
  sessions: { user: string; tty: string; since: string; from: string | null }[];
}

// ---------- config history ----------
export interface FolderDiff {
  onlyA: { path: string; size: number }[];
  onlyB: { path: string; size: number }[];
  differ: { path: string; aSize: number; bSize: number; aMtime: number; bMtime: number }[];
  same: number;
  truncated: boolean;
}

export interface ConfigVersion { path: string; size: number; stamp: string }
export interface ConfigFile { path: string; versions: ConfigVersion[] }
export interface ConfigHistory { files: ConfigFile[]; truncated: boolean }

// ---------- processes, disks, packages, TLS inspector, timers ----------

export interface Proc { pid: number; ppid: number; user: string; nice: number; state: string; cpu: number; mem: number; rssBytes: number; elapsedSecs: number; name: string; args: string }
export interface ProcDetail { pid: number; threads: number | null; swapBytes: number | null; openFiles: number | null; cwd: string | null; exe: string | null; unit: string | null; listening: string[]; maxFiles: string | null }
export type ProcSignal = "TERM" | "KILL" | "HUP" | "INT" | "STOP" | "CONT" | "USR1" | "USR2";
export interface BlockDevice { name: string; kind: string; size: number; fstype: string | null; mountpoint: string | null; model: string | null; rotational: boolean; parent: string | null; healthy: boolean | null }
export interface DiskFilesystem { source: string; fstype: string; mountpoint: string; size: number; used: number; inodes: number | null; inodesUsed: number | null }
export interface FstabEntry { source: string; mountpoint: string; fstype: string; options: string; mounted: boolean }
export interface DiskReport { devices: BlockDevice[]; filesystems: DiskFilesystem[]; fstab: FstabEntry[]; smartMissing: boolean; warnings: string[] }
export interface Package { name: string; version: string; size: number | null; summary: string }
export interface FoundPackage { name: string; summary: string; installed: boolean }
export type PkgAction = "install" | "remove";
export interface PkgPlan { install: string[]; remove: string[]; text: string; essential: string[] }
export interface CertInfo { subject: string; commonName: string | null; issuer: string; names: string[]; notBefore: number; notAfter: number; daysLeft: number; serial: string; key: string; selfSigned: boolean }
export interface TlsReport { host: string; port: number; address: string | null; trusted: boolean; problem: string | null; protocol: string | null; cipher: string | null; chain: CertInfo[] }
export interface TimerSpec { name: string; description: string; command: string; user: string | null; schedule: string; persistent: boolean }
export interface ScheduleCheck { normalized: string; next: string }

// ---------- kernel tuning, SSH hardening, security audit, SQL console, recordings ----------

export interface KernelSetting {
  key: string; group: string; title: string; why: string; recommended: string;
  cmp: "eq" | "atLeast" | "atMost"; onlyWith: string | null;
  /** What the kernel uses now; null when this kernel doesn't have it. */
  current: string | null;
  /** The value in Orbital's file, if it sets this key. */
  ours: string | null;
  ok: boolean;
}
export interface KernelReport { settings: KernelSetting[]; custom: Record<string, string>; customCurrent: Record<string, string>; fileExists: boolean; file: string }
export interface HardenState { includesDropins: boolean; current: Record<string, string>; dropin: string }
export interface HardenResult { state: HardenState; notInEffect: [string, string][] }
export type AuditLevel = "bad" | "warn" | "info" | "ok";
export interface AuditFinding { id: string; level: AuditLevel; title: string; detail: string; items: string[] }
export interface AuditReport { findings: AuditFinding[]; partial: boolean }
export interface SqlResult { columns: string[]; rows: (string | null)[][]; text: string | null; error: string | null; truncated: boolean; durationMs: number }
export interface RecordingInfo { name: string; title: string; started: number; seconds: number; bytes: number; width: number; height: number }

// ---------- snippets ----------

export interface Snippet { id: string; name: string; command: string; description: string | null; sudo: boolean; params: string[]; createdAt: string; updatedAt: string }
export interface SnippetInput { name: string; command: string; description: string | null; sudo: boolean }
export interface SnippetRun { sessionId: string; server: string; command: string; output: ExecOutput | null; error: string | null; /** Refused as the login user; sudo is allowed there. */ needsSudo: boolean }

// ---------- SSH keys ----------

export interface LocalKey { name: string; path: string; algorithm: string; comment: string; fingerprint: string; publicLine: string; encrypted: boolean }
export interface AuthorizedKey { line: string; options: string | null; algorithm: string; comment: string; fingerprint: string | null; onThisComputer: boolean }
export interface AuthorizedKeys { user: string; path: string; keys: AuthorizedKey[]; missing: boolean }

// ---------- DNS ----------

export interface DomainFound { registrar: string | null; expires: string | null; nameservers: string[]; checkedAt: string; error: string | null }
export interface Domain { id: string; name: string; registrar: string | null; loginUrl: string | null; expires: string | null; notes: string | null; found: DomainFound; dnsHost: string | null }
export interface DomainInput { name: string; registrar: string | null; loginUrl: string | null; expires: string | null; notes: string | null }
export type DnsType = "A" | "AAAA" | "CNAME" | "TXT" | "MX";

export interface CloudflareAccount { id: string; name: string; createdAt: string }
/** A domain at Cloudflare. `status`: active, or pending until its nameservers are switched. */
export interface DnsZone { id: string; name: string; status: string; nameServers: string[] }
export interface DnsRecord {
  id: string;
  name: string;
  /** May be a type Orbital only lists (SRV, NS, …). */
  type: string;
  content: string;
  /** Seconds; 1 is automatic. */
  ttl: number;
  proxied: boolean;
  proxiable: boolean;
  priority: number | null;
  comment: string | null;
}
export interface DnsRecordInput { type: DnsType; name: string; content: string; ttl: number; proxied: boolean; priority: number | null }

export interface ResolverAnswer { resolver: string; status: string; values: string[]; ok: boolean; error: string | null; /** Seconds the resolver keeps serving this answer. */ ttl?: number | null }
export interface DnsCheck { name: string; type: DnsType; expected: string[]; answers: ResolverAnswer[]; verified: boolean; checkedAt: string }

export type TermMessage = { type: "data"; data: string } | { type: "exit"; code: number | null } | { type: "quiet"; on: boolean };

// ---------- system updates ----------

export interface Upgradable {
  name: string;
  current: string | null;
  available: string;
  security: boolean;
}

export interface UpdatesReport {
  manager: "apt" | "dnf" | "yum" | null;
  packages: Upgradable[];
  rebootRequired: boolean;
  /** Unix seconds of the last package-list refresh, when known. */
  refreshedAt: number | null;
}

// ---------- Server alerts (a watcher on the server sends Telegram alerts itself) ----------

export interface WatchChecks { disk: boolean; memory: boolean; load: boolean; services: boolean; containers: boolean; restart: boolean; certificates: boolean; backups: boolean; configs: boolean; logins: boolean; weberrors: boolean; cron: boolean }
/** What updating a server's watcher after an Orbital update did (`note` is the Activity log line). */
export interface WatchAutoUpdate { installed: boolean; updated: boolean; from: string | null; to: string; note: string | null; error: string | null }
export interface WatchThresholds { diskWarn: number; diskBad: number; memWarn: number; memBad: number; loadWarn: number; loadBad: number }
/** The bot token comes from the Telegram channel (Settings → Notifications); it goes to the server only. */
export interface WatchSetup { channelId: string; checks: WatchChecks; thresholds: WatchThresholds ; interval: number }
export interface WatchDelivery {
  /** "ok", "retrying" or "stopped". */
  state: string;
  /** stopped: blocked, deactivated, removed, not_started, forbidden, token, chat; retrying: rate, timeout, dns, tls, network, server. */
  reason: string | null;
  words: string | null;
  /** Unix seconds, server clock. */
  since: number | null;
  nextTry: number | null;
}
export interface WatchProblem { key: string; level: string; text: string; alerted: boolean }
export interface WatchStatus {
  /** Minutes between checks. */
  interval: number;
  installed: boolean;
  scheduler: string | null;
  /** The timer or cron line is on (false = paused). */
  active: boolean;
  lastResult: string | null;
  version: string | null;
  latestVersion: string;
  updateAvailable: boolean;
  server: string | null;
  channel: string | null;
  /** The Telegram channel (Settings → Notifications) it was set up with. */
  channelId: string | null;
  /** The Telegram chat it messages (watchers before 1.5.1 don't say). */
  chatId?: string | null;
  checks: WatchChecks | null;
  thresholds: WatchThresholds | null;
  /** Problems the owner chose to ignore (keys like "cert:old.example.com"). */
  ignore: string[];
  /** Time of the daily summary ("HH:MM", server time), or null. */
  daily: string | null;
  configError: string | null;
  /** Whether the server's cron records failed jobs (watchers before 1.6.0 don't say). */
  cronLog?: string | null;
  delivery: WatchDelivery;
  outbox: number;
  held: number;
  dropped: number;
  /** Unix seconds by the server's clock; `now` is the same clock. */
  lastRun: number | null;
  lastSent: number | null;
  now: number | null;
  checkErrors: [string, string][];
  problems: WatchProblem[];
  /** JSON lines from its log (no token). */
  recent: string[];
  broken: string | null;
}
export interface WatchInstalled { status: WatchStatus; testError: string | null }

// ---------- AI agent (Telegram bot on the server) ----------

export type AiProvider = "claude" | "openai";
/** The Telegram agent also takes services that speak OpenAI's API. */
export type AgentProvider = AiProvider | "deepseek" | "grok" | "mistral" | "gemini" | "openrouter" | /** Buttons only, no AI. */ "none";

/** Typed once; the token and key go to the server only (root-only file), never kept in Orbital. */
export interface AgentSetup {
  telegramToken: string;
  provider: AgentProvider;
  apiKey: string;
  model: string | null;
  alerts: boolean;
}

export interface AgentStatus {
  installed: boolean;
  running: boolean;
  version: string | null;
  provider: string | null;
  model: string | null;
  bot: string | null;
  alerts: boolean;
  pairCodeActive: boolean;
  owner: string | null;
  pairedAt: number | null;
  alerting: string[];
  /** JSON lines from the agent's activity log. */
  recent: string[];
  updateAvailable: boolean;
  /** Time of the daily summary ("09:00", server time), or null when off. */
  dailyReport: string | null;
  /** The agent version this Orbital installs. */
  latestVersion: string;
  /** Telegram refuses messages to the owner (bot blocked, account deleted): alerts wait until they write to the bot again. */
  ownerBlocked: string | null;
}

export interface AiModel {
  id: string;
  name: string;
}

/** What Check found: the bot's @name and the models the key can use (newest first). */
export interface AgentCheck {
  bot: string;
  models: AiModel[];
}

export interface PairCode {
  code: string;
  expires: number;
  bot: string | null;
}

// ---------- find files ----------

export interface FoundFile {
  path: string;
  dir: boolean;
}

export interface TextMatch {
  path: string;
  line: number;
  text: string;
}

export interface TextReport {
  matches: TextMatch[];
  /** More lines matched than were returned (500). */
  truncated: boolean;
  /** Stopped after a while: some files weren't read. */
  timedOut: boolean;
}

/** What an image is: its version, build date and where it says its code is. */
export interface ImageFacts { id: string; version: string | null; created: string | null; source: string | null }
export interface UpdateData { path: string; label: string; bytes: number | null; problem: string | null; sharedWith: string[] }
/** What updating a Compose service would touch. `next` is the downloaded new version. */
export interface UpdateLook {
  project: string; service: string; services: string[]; image: string;
  now: ImageFacts; next: ImageFacts | null;
  data: UpdateData[]; free: number;
  blocked: string | null; needsExport: boolean; warnings: string[];
}
export interface UpdateNotes {
  page: string | null;
  notes: { version: string; date: string | null; text: string }[];
  breaking: string[]; major: boolean; problem: string | null;
}
export interface SafeUpdate {
  id: string; project: string; service: string; image: string;
  from: string | null; to: string | null; at: number; skipped: string[];
  stage: "running" | "done" | "undone" | "unchanged" | "stuck" | "interrupted";
  events: { at: number; phase: string; detail: string }[];
  log: string; bytes: number;
}

export interface ImageUpdate {
  /** The container's full id. */
  container: string;
  image: string;
  /** `downloaded`: the newer image is on the server, but the container still runs the old one. */
  state: "current" | "newer" | "downloaded" | "pinned" | "local" | "unknown";
  detail: string | null;
}

export interface FindReport {
  files: FoundFile[];
  /** More matched than were returned (200). */
  truncated: boolean;
}

// ---------- disk cleanup ----------

export interface CleanupItem {
  id: string;
  title: string;
  detail: string;
  bytes: number | null;
}

// ---------- terminals: what they run ----------

/** A login shell, a tmux session (created or reattached by name), or a shell inside a Docker container. */
/** SFTP-only accounts on a server (Users tab). */
export interface SftpState { includesDropins: boolean; enabled: boolean; users: string[]; passwordLogin: boolean | null }

export type TermLaunch = { kind: "shell" } | { kind: "tmux"; session: string; /** Only this window of it (tmux's own number). */ window?: number; /** That window's name, for its tab. */ name?: string } | { kind: "container"; id: string } | { kind: "mosh" };

/** A server Orbital found but has not saved (findservers.rs). */
export interface FoundServer { name: string; host: string | null; also: string[]; online: boolean; detail: string }
export interface Tailnet { installed: boolean; running: boolean; servers: FoundServer[] }

/** An AI coding program running in tmux on a server. */
export type AiState = "working" | "waiting" | "ready" | "ended";
export interface AiSession { pane: string; session: string; window: number; program: string; name: string; ours: boolean; state: AiState; folder: string; title: string | null; created: number | null; screen: string[] }
export interface ServerAi { id: string; name: string; installed: boolean; takesTask: boolean; install: string }
export interface AiSetup { tmux: boolean; programs: ServerAi[]; folders: string[] }

export interface TmuxWindow { id: number; index: number; name: string; active: boolean }

export interface TmuxSession {
  open: TmuxWindow[];
  name: string;
  windows: number;
  attached: boolean;
  created: number | null;
}

// ---------- job progress (orbital_core::progress) ----------

/** What a long operation reports while it runs. */
export type ProgressEvent =
  | { type: "step"; text: string }
  | { type: "line"; text: string }
  | { type: "transfer"; files: number; bytes: number; current: string };
/** A progress listener. The channel's id is written onto it: it is the job's id, which `cancelJob` stops. */
export type OnProgress = ((e: ProgressEvent) => void) & { jobId?: number };

/** Long commands always take a progress channel; it is only listened to when someone wants it. */
function progressChannel(onProgress?: OnProgress) {
  const ch = new Channel<ProgressEvent>();
  if (onProgress) {
    ch.onmessage = onProgress;
    onProgress.jobId = ch.id;
  }
  return ch;
}

export interface ProxyConfig {
  kind: "socks5" | "http";
  host: string;
  port: number;
}

export interface SharedCredential {
  id: string;
  name: string;
  username: string;
  authMethod: "password" | "key";
  keyPath: string | null;
  servers: string[];
  hasSecret: boolean;
}

export interface SharedCredentialInput {
  id?: string;
  name: string;
  username: string;
  authMethod: "password" | "key";
  keyPath?: string | null;
  secret?: string | null;
}

export const api = {
  /** Files and folders whose names contain `query`, below `dir` (skips .git and node_modules). */
  findFiles: (sessionId: string, dir: string, query: string) => invoke<FindReport>("find_files", { sessionId, dir, query }),
  searchText: (sessionId: string, dir: string, text: string, matchCase: boolean) => invoke<TextReport>("search_text", { sessionId, dir, text, matchCase }),
  /** Unpacks into `dest`, a folder that must not exist yet. */
  extractArchive: (sessionId: string, archive: string, dest: string, onProgress?: OnProgress) =>
    invoke<void>("extract_archive", { sessionId, archive, dest, progress: progressChannel(onProgress) }),
  /** Packs entries of `dir` into the new `archive` (.tar.gz or .zip). */
  compress: (sessionId: string, dir: string, names: string[], archive: string, onProgress?: OnProgress) =>
    invoke<void>("compress", { sessionId, dir, names, archive, progress: progressChannel(onProgress) }),
  /** Fails with PreflightFailed when it could cost the user their access. */
  chown: (sessionId: string, path: string, owner: string | null, group: string | null, recursive: boolean, force: boolean) =>
    invoke<void>("chown", { sessionId, path, owner, group, recursive, force }),
  safeUpdateLook: (sessionId: string, project: string, service: string) => invoke<UpdateLook>("safe_update_look", { sessionId, project, service }),
  /** Downloads the new image beside the one in use; a job. The app isn't touched. */
  safeUpdateDownload: (sessionId: string, project: string, service: string, onProgress?: OnProgress) =>
    invoke<UpdateLook>("safe_update_download", { sessionId, project, service, progress: progressChannel(onProgress) }),
  updateNotes: (image: string, from: ImageFacts, to: ImageFacts) => invoke<UpdateNotes>("update_notes", { image, from, to }),
  /** Copies the data, updates, watches, and undoes it when the new version fails; a job that goes on without the app. */
  safeUpdate: (sessionId: string, project: string, service: string, skip: string[], onProgress?: OnProgress) =>
    invoke<SafeUpdate>("safe_update", { sessionId, project, service, skip, progress: progressChannel(onProgress) }),
  safeUpdates: (sessionId: string) => invoke<SafeUpdate[]>("safe_updates", { sessionId }),
  safeUpdateBack: (sessionId: string, id: string, onProgress?: OnProgress) =>
    invoke<SafeUpdate>("safe_update_back", { sessionId, id, progress: progressChannel(onProgress) }),
  safeUpdateForget: (sessionId: string, id: string) => invoke<void>("safe_update_forget", { sessionId, id }),
  /** Asks each image's registry whether its tag moved on; downloads nothing. */
  imageUpdates: (sessionId: string) => invoke<ImageUpdate[]>("image_updates", { sessionId }),
  /** A folder as one .tar.gz, streamed into `localPath`; a job (progress, stoppable). */
  dockerVersion: (sessionId: string) => invoke<string | null>("docker_version", { sessionId }),
  /** nginx -t, a request on the server, and one from this computer. */
  websiteTest: (sessionId: string, domain: string, https: boolean) => invoke<SiteTest>("website_test", { sessionId, domain, https }),
  /** Remove a site's nginx file (backed up; put back if nginx -t fails), optionally its certificate and folder; a job. Returns the backup path. */
  removeWebsite: (sessionId: string, file: string, certificate: string | null, root: string | null, onProgress?: OnProgress) =>
    invoke<string>("remove_website", { sessionId, file, certificate, root, progress: progressChannel(onProgress) }),
  installOptions: () => invoke<InstallOption[]>("install_options"),
  /** Install supported software from the server's package repositories and start it; a job. */
  installSoftware: (sessionId: string, id: string, force: boolean, onProgress?: OnProgress) =>
    invoke<ExecOutput>("install_software", { sessionId, id, force, progress: progressChannel(onProgress) }),
  /** What moving a container to `to` would do, and what's in the way there. */
  movePreview: (sessionId: string, id: string, to: string, options: MoveOptions | null = null) => invoke<MovePreview>("move_preview", { sessionId, id, to, options }),
  /** Recreate a container on another server (image, volumes, files, network, options); a job. */
  moveContainer: (sessionId: string, id: string, to: string, mode: MoveMode, force: boolean, options: MoveOptions | null, onProgress?: OnProgress) =>
    invoke<MovePlan>("move_container", { sessionId, id, to, mode, force, options, progress: progressChannel(onProgress) }),
  downloadFolder: (sessionId: string, remotePath: string, localPath: string, onProgress?: OnProgress) =>
    invoke<number>("download_folder", { sessionId, remotePath, localPath, progress: progressChannel(onProgress) }),
  watchStatus: (sessionId: string) => invoke<WatchStatus>("watch_status", { sessionId }),
  watchInstall: (sessionId: string, setup: WatchSetup, onProgress?: OnProgress) => invoke<WatchInstalled>("watch_install", { sessionId, setup, progress: progressChannel(onProgress) }),
  /** A test message from the server; true when sending had stopped and starts again. */
  watchTest: (sessionId: string) => invoke<boolean>("watch_test", { sessionId }),
  /** New warning limits for an installed watcher, without reinstalling it. */
  watchSetLimits: (sessionId: string, limits: WatchThresholds) => invoke<void>("watch_set_limits", { sessionId, limits }),
  watchSetActive: (sessionId: string, on: boolean) => invoke<WatchStatus>("watch_set_active", { sessionId, on }),
  watchUpdate: (sessionId: string, onProgress?: OnProgress) => invoke<WatchStatus>("watch_update", { sessionId, progress: progressChannel(onProgress) }),
  watchRemove: (sessionId: string) => invoke<void>("watch_remove", { sessionId }),
  /** After an Orbital update: update this server's watcher if it's older; `opened`: Orbital opened the connection for it. */
  watchAutoUpdate: (sessionId: string, opened: boolean, onProgress?: OnProgress) => invoke<WatchAutoUpdate>("watch_auto_update", { sessionId, opened, progress: progressChannel(onProgress) }),
  /** No connection could be opened for that update: written to the Activity log; returns the line. */
  watchUpdateMissed: (profileId: string, reason: string) => invoke<string>("watch_update_missed", { profileId, reason }),
  watchLatestVersion: () => invoke<string>("watch_latest_version"),
  /** No more messages about one problem (true), or watch it again (false). */
  watchIgnore: (sessionId: string, key: string, ignore: boolean) => invoke<WatchStatus>("watch_ignore", { sessionId, key, ignore }),
  watchSetDaily: (sessionId: string, time: string | null) => invoke<WatchStatus>("watch_set_daily", { sessionId, time }),
  agentStatus: (sessionId: string) => invoke<AgentStatus>("agent_status", { sessionId }),
  /** Checks the bot token with Telegram and the AI key with its provider; returns the bot's @name. */
  agentCheck: (setup: AgentSetup) => invoke<AgentCheck>("agent_check", { setup }),
  agentInstall: (sessionId: string, setup: AgentSetup, onProgress?: OnProgress) => invoke<PairCode>("agent_install", { sessionId, setup, progress: progressChannel(onProgress) }),
  agentPairCode: (sessionId: string) => invoke<PairCode>("agent_pair_code", { sessionId }),
  agentUpdate: (sessionId: string, onProgress?: OnProgress) => invoke<void>("agent_update", { sessionId, progress: progressChannel(onProgress) }),
  agentSetRunning: (sessionId: string, on: boolean) => invoke<void>("agent_set_running", { sessionId, on }),
  agentSetAlerts: (sessionId: string, on: boolean) => invoke<void>("agent_set_alerts", { sessionId, on }),
  agentRemove: (sessionId: string) => invoke<void>("agent_remove", { sessionId }),
  /** The models the agent's key can use (listed by the agent on the server; Orbital doesn't keep the key). */
  agentModels: (sessionId: string) => invoke<AiModel[]>("agent_models", { sessionId }),
  /** Switch the agent's model; it applies from the next message. */
  agentSetModel: (sessionId: string, model: string) => invoke<void>("agent_set_model", { sessionId, model }),
  /** The agent messages the paired account; returns who it reached. */
  agentTest: (sessionId: string) => invoke<string | null>("agent_test", { sessionId }),
  /** Daily summary at "HH:MM" (server time), or null for off. */
  agentSetDaily: (sessionId: string, time: string | null) => invoke<void>("agent_set_daily", { sessionId, time }),
  cleanupScan: (sessionId: string) => invoke<CleanupItem[]>("cleanup_scan", { sessionId }),
  cleanupRun: (sessionId: string, id: string, onProgress?: OnProgress) => invoke<CleanupItem[]>("cleanup_run", { sessionId, id, progress: progressChannel(onProgress) }),
  /** SIGTERM (or SIGKILL with force). PID 1 and sshd are refused. */
  stopProcess: (sessionId: string, pid: number, force: boolean) => invoke<void>("stop_process", { sessionId, pid, force }),
  updates: (sessionId: string) => invoke<UpdatesReport>("updates", { sessionId }),
  refreshUpdates: (sessionId: string, onProgress?: OnProgress) => invoke<UpdatesReport>("refresh_updates", { sessionId, progress: progressChannel(onProgress) }),
  /** Every update (`packages` null), or only these packages. */
  installUpdates: (sessionId: string, packages: string[] | null, onProgress?: OnProgress) => invoke<ExecOutput>("install_updates", { sessionId, packages, progress: progressChannel(onProgress) }),
  /** What updating just these would really change (nothing is installed). */
  updatePlan: (sessionId: string, packages: string[]) => invoke<{ install: string[]; remove: string[]; text: string }>("update_plan", { sessionId, packages }),
  /** Reboots the server; the connection drops a few seconds later. */
  rebootServer: (sessionId: string) => invoke<void>("reboot_server", { sessionId }),
  /** Stop a running job (see OnProgress.jobId). False when it already finished. */
  cancelJob: (id: number) => invoke<boolean>("cancel_job", { id }),
  /** A system notification (for jobs that finish while Orbital is in the background). */
  notify: (title: string, body: string) => invoke<void>("notify", { title, body }),
  listProfiles: () => invoke<Profile[]>("list_profiles"),
  /** Every server's tags, by profile id. */
  profileTags: () => invoke<Record<string, string[]>>("profile_tags"),
  setProfileTags: (id: string, tags: string[]) => invoke<string[]>("set_profile_tags", { id, tags }),
  profileProxies: () => invoke<Record<string, ProxyConfig>>("profile_proxies"),
  setProfileProxy: (id: string, proxy: ProxyConfig | null) => invoke<ProxyConfig | null>("set_profile_proxy", { id, proxy }),
  agentForwards: () => invoke<string[]>("agent_forwards"),
  setAgentForward: (id: string, on: boolean) => invoke<void>("set_agent_forward", { id, on }),
  duplicateProfile: (id: string) => invoke<Profile>("duplicate_profile", { id }),
  credentials: () => invoke<SharedCredential[]>("credentials"),
  saveCredential: (input: SharedCredentialInput) => invoke<SharedCredential>("save_credential", { input }),
  deleteCredential: (id: string) => invoke<void>("delete_credential", { id }),
  credentialLinks: () => invoke<Record<string, string>>("credential_links"),
  agentAccessWatch: (onEvent: (r: AgentRequest[]) => void) => {
    const ch = new Channel<AgentRequest[]>();
    ch.onmessage = onEvent;
    return invoke<void>("agent_access_watch", { onEvent: ch });
  },
  aiPrograms: () => invoke<AiProgram[]>("ai_programs"),
  /** Opens it connected to Orbital; then written to, resized and closed like a terminal. */
  openAiProgram: (id: string, question: string, cols: number, rows: number, onEvent: (m: TermMessage) => void) => {
    const ch = new Channel<TermMessage>();
    ch.onmessage = onEvent;
    return invoke<string>("open_ai_program", { id, question, cols, rows, onEvent: ch });
  },
  /** Adds Orbital to the program's own settings, for using it outside Orbital. */
  connectAiProgram: (id: string) => invoke<void>("connect_ai_program", { id }),
  agentAccessState: () => invoke<AgentAccessState>("agent_access_state"),
  setAgentAccess: (enabled: boolean) => invoke<AgentAccessState>("set_agent_access", { enabled }),
  setAgentLevel: (profileId: string, level: AgentLevel) => invoke<AgentAccessState>("set_agent_level", { profileId, level }),
  answerAgentRequest: (id: string, approve: boolean) => invoke<boolean>("answer_agent_request", { id, approve }),
  useCredential: (profileId: string, credentialId: string | null) =>
    invoke<void>("use_credential", { profileId, credentialId }),
  createProfile: (input: ProfileInput) => invoke<Profile>("create_profile", { input }),
  updateProfile: (id: string, input: ProfileInput) => invoke<Profile>("update_profile", { id, input }),
  deleteProfile: (id: string) => invoke<void>("delete_profile", { id }),
  /** Hosts in `path` (`~/…` works), or in ~/.ssh/config when it's null. */
  sshConfigPreview: (path: string | null = null) => invoke<SshImportPreview>("ssh_config_preview", { path }),
  importSshConfig: (path: string | null, keys: string[]) => invoke<SshImportReport>("import_ssh_config", { path, keys }),
  setSecret: (profileId: string, kind: SecretKind, value: string | null) =>
    invoke<void>("set_secret", { profileId, kind, value }),
  hasSecret: (profileId: string, kind: SecretKind) => invoke<boolean>("has_secret", { profileId, kind }),
  revealKnownHosts: () => invoke<KnownHost[]>("reveal_known_hosts"),
  knownHosts: () => invoke<KnownHost[]>("known_hosts"),
  forgetHost: (host: string, port: number) => invoke<void>("forget_host", { host, port }),

  presenceStatus: () => invoke<PresenceStatus>("presence_status"),
  lockConfig: (idleMinutes: number, onSleep: boolean, canVerify: boolean) => invoke<void>("lock_config", { idleMinutes, onSleep, canVerify }),
  lockActivity: () => invoke<void>("lock_activity"),
  lockStatus: () => invoke<boolean>("lock_status"),
  lockNow: () => invoke<void>("lock_now"),
  unlockApp: () => invoke<void>("unlock_app"),
  setPresenceGate: (enabled: boolean) => invoke<PresenceStatus>("set_presence_gate", { enabled }),

  connect: (profileId: string, opts?: ConnectOpts) => invoke<SessionInfo>("connect", { profileId, opts }),
  /** Try settings that aren't saved (`profileId`: the server being edited). Saves nothing but a host key confirmed in `opts`. */
  testConnection: (profileId: string | null, input: ProfileInput, opts?: ConnectOpts) =>
    invoke<{ ms: number; via: string[] }>("test_connection", { profileId, input, opts }),
  aiSettings: () => invoke<AiSettings | null>("ai_settings"),
  aiModels: () => invoke<{ id: string; name: string }[]>("ai_models"),
  /** Checks the key with its provider (free), then saves it. */
  saveAiKey: (provider: AiProvider, key: string, model: string | null) => invoke<AiSettings>("save_ai_key", { provider, key, model }),
  localAiModels: (address: string) => invoke<{ id: string; name: string }[]>("local_ai_models", { address }),
  saveLocalAi: (address: string, model: string | null) => invoke<AiSettings>("save_local_ai", { address, model }),
  setAiModel: (model: string) => invoke<AiSettings>("set_ai_model", { model }),
  removeAiKey: () => invoke<void>("remove_ai_key"),
  /** The text to review. Sends nothing. */
  explainPreview: (subject: ExplainSubject) => invoke<ExplainPrepared>("explain_preview", { subject }),
  /** Sends the reviewed text to the AI provider; a job, so it can be stopped. */
  explain: (text: string, onProgress?: OnProgress) => invoke<ExplainAnswer>("explain", { text, progress: progressChannel(onProgress) }),
  disconnect: (sessionId: string) => invoke<void>("disconnect", { sessionId }),

  listDir: (sessionId: string, path: string) => invoke<FileEntry[]>("list_dir", { sessionId, path }),
  readFile: (sessionId: string, path: string) => invoke<FileContent>("read_file", { sessionId, path }),
  writeFile: (sessionId: string, path: string, content: string, expectedMtime?: number | null) =>
    invoke<number | null>("write_file", { sessionId, path, content, expectedMtime }),
  safeWrite: (a: { sessionId: string; path: string; content: string; validate: boolean; privileged: boolean; expectedMtime?: number | null }) =>
    invoke<SafeWriteReport>("safe_write", a),
  validatorFor: (path: string) => invoke<Validator | null>("validator_for", { path }),
  compareFolders: (aSessionId: string, aDir: string, bSessionId: string, bDir: string) =>
    invoke<FolderDiff>("compare_folders", { aSessionId, aDir, bSessionId, bDir }),
  compareServers: (left: string, right: string) => invoke<CompareSection[]>("compare_servers", { left, right }),
  diagnoseSite: (sessionId: string, address: string) => invoke<Diagnosis>("diagnose_site", { sessionId, address }),
  backupChecks: (sessionId: string) => invoke<BackupCheck[]>("backup_checks", { sessionId }),
  setBackupCheckWeekly: (sessionId: string, id: string, weekly: boolean) => invoke<void>("set_backup_check_weekly", { sessionId, id, weekly }),
  statusPage: (sessionId: string) => invoke<StatusPage>("status_page", { sessionId }),
  statusPageSave: (sessionId: string, spec: StatusSpec) => invoke<StatusPage>("status_page_save", { sessionId, spec }),
  statusPageRemove: (sessionId: string) => invoke<void>("status_page_remove", { sessionId }),
  autoDeploy: (sessionId: string, appId: string) => invoke<AutoDeploy>("auto_deploy", { sessionId, appId }),
  autoDeployOn: (sessionId: string, appId: string, input: { healthUrl: string | null; channelId: string | null }) => invoke<AutoDeploy>("auto_deploy_on", { sessionId, appId, input }),
  autoDeployOff: (sessionId: string, appId: string) => invoke<void>("auto_deploy_off", { sessionId, appId }),
  configHistory: (sessionId: string) => invoke<ConfigHistory>("config_history", { sessionId }),
  readBackup: (sessionId: string, path: string, backup: string, privileged: boolean) => invoke<string>("read_backup", { sessionId, path, backup, privileged }),
  /** Put a backup back through safe save (validated; the current version is kept as a backup). */
  restoreBackup: (sessionId: string, path: string, backup: string, privileged: boolean) => invoke<SafeWriteReport>("restore_backup", { sessionId, path, backup, privileged }),
  listBackups: (sessionId: string, path: string, privileged: boolean) =>
    invoke<string[]>("list_backups", { sessionId, path, privileged }),
  mkdir: (sessionId: string, path: string) => invoke<void>("mkdir", { sessionId, path }),
  createFile: (sessionId: string, path: string) => invoke<void>("create_file", { sessionId, path }),
  rename: (sessionId: string, from: string, to: string) => invoke<void>("rename", { sessionId, from, to }),
  remove: (sessionId: string, path: string, recursive: boolean) => invoke<void>("remove", { sessionId, path, recursive }),
  chmod: (sessionId: string, path: string, mode: number) => invoke<void>("chmod", { sessionId, path, mode }),
  upload: (sessionId: string, localPath: string, remotePath: string, onProgress?: OnProgress) =>
    invoke<number>("upload", { sessionId, localPath, remotePath, progress: progressChannel(onProgress) }),
  download: (sessionId: string, remotePath: string, localPath: string, onProgress?: OnProgress) =>
    invoke<number>("download", { sessionId, remotePath, localPath, progress: progressChannel(onProgress) }),

  /** Enabled nginx files that break the configuration (read-only). */
  nginxBrokenSites: (sessionId: string) => invoke<BrokenSite[]>("nginx_broken_sites", { sessionId }),
  /** Turn a site off by removing its sites-enabled link (its file is kept); put back if nginx still fails. */
  disableSite: (sessionId: string, link: string, onProgress?: OnProgress) => invoke<string>("disable_site", { sessionId, link, progress: progressChannel(onProgress) }),
  /** Turn nginx's default site off by its sites-enabled link (the file isn't touched); put back if nginx still fails. */
  disableDefaultSite: (sessionId: string, onProgress?: OnProgress) => invoke<string>("disable_default_site", { sessionId, progress: progressChannel(onProgress) }),
  /** Paste on the same server: copy a file or folder to another place there (cp, sudo when refused). */
  peekFile: (sessionId: string, path: string) => invoke<FilePeek>("peek_file", { sessionId, path }),
  folderSizes: (sessionId: string, dir: string) => invoke<SizeReport>("folder_sizes", { sessionId, dir }),
  /** Never replaces anything at the new place. */
  moveWithin: (sessionId: string, from: string, to: string, onProgress?: OnProgress) =>
    invoke<void>("move_within", { sessionId, from, to, progress: progressChannel(onProgress) }),
  /** Deletes to the server's trash, kept 30 days. PreflightFailed with check "trash" when it is on another disk. */
  trash: (sessionId: string, path: string) => invoke<TrashRef>("trash", { sessionId, path }),
  trashList: (sessionId: string) => invoke<TrashItem[]>("trash_list", { sessionId }),
  /** Never replaces what is at `path` by now. */
  trashRestore: (sessionId: string, item: TrashRef, path: string) => invoke<void>("trash_restore", { sessionId, item: { id: item.id, root: item.root }, path }),
  trashEmpty: (sessionId: string, items: TrashRef[]) => invoke<void>("trash_empty", { sessionId, items: items.map(({ id, root }) => ({ id, root })) }),
  freeLocalPaths: (dir: string, names: string[]) => invoke<string[]>("free_local_paths", { dir, names }),
  copyWithin: (sessionId: string, from: string, to: string, onProgress?: OnProgress) =>
    invoke<void>("copy_within", { sessionId, from, to, progress: progressChannel(onProgress) }),
  /** What this computer's clipboard holds: copied files, text, or an image saved as a temporary PNG. */
  clipboardText: () => invoke<string | null>("clipboard_text"),
  clipboardWrite: (text: string) => invoke<boolean>("clipboard_write", { text }),
  clipboardRead: () => invoke<{ files: string[]; text: string | null; image: string | null; native: boolean }>("clipboard_read"),

  /** Copy a file or folder from one connected server to another (streamed through this computer). */
  copyBetween: (a: { srcSessionId: string; srcPath: string; dstSessionId: string; dstPath: string; overwrite: boolean }, onProgress?: OnProgress) =>
    invoke<TransferReport>("copy_between", { ...a, progress: progressChannel(onProgress) }),

  detectTools: (sessionId: string) => invoke<DetectedTool[]>("detect_tools", { sessionId }),
  nginxConfig: (sessionId: string) => invoke<NginxConfig>("nginx_config", { sessionId }),
  websitePlan: (sessionId: string, input: WebsiteInput) => invoke<WebsitePlan>("website_plan", { sessionId, input }),
  createWebsite: (sessionId: string, input: WebsiteInput, onProgress?: OnProgress) =>
    invoke<WebsiteReport>("create_website", { sessionId, input, progress: progressChannel(onProgress) }),
  listeningPorts: (sessionId: string) => invoke<PortsReport>("listening_ports", { sessionId }),
  sshdReport: (sessionId: string) => invoke<SshdReport>("sshd_report", { sessionId }),

  /** Firewall changes are refused (PreflightFailed) when they would block this SSH connection, unless `force`. */
  ufwStatus: (sessionId: string) => invoke<UfwStatus>("ufw_status", { sessionId }),
  ufwAdd: (sessionId: string, rule: UfwRuleInput, force = false) => invoke<UfwStatus>("ufw_add", { sessionId, rule, force }),
  ufwUpdate: (sessionId: string, old: UfwRuleRef[], rule: UfwRuleInput, force = false) =>
    invoke<UfwStatus>("ufw_update", { sessionId, old, rule, force }),
  ufwDelete: (sessionId: string, rules: UfwRuleRef[], force = false) => invoke<UfwStatus>("ufw_delete", { sessionId, rules, force }),
  ufwSetEnabled: (sessionId: string, enabled: boolean, force = false) =>
    invoke<UfwStatus>("ufw_set_enabled", { sessionId, enabled, force }),
  firewalldStatus: (sessionId: string) => invoke<FirewalldStatus>("firewalld_status", { sessionId }),
  firewalldAdd: (sessionId: string, rule: FirewalldRule, force = false) => invoke<FirewalldStatus>("firewalld_add", { sessionId, rule, force }),
  firewalldRemove: (sessionId: string, zone: string, item: FirewalldItem, force = false) =>
    invoke<FirewalldStatus>("firewalld_remove", { sessionId, zone, item, force }),
  firewalldSetEnabled: (sessionId: string, enabled: boolean, force = false) =>
    invoke<FirewalldStatus>("firewalld_set_enabled", { sessionId, enabled, force }),

  fail2banStatus: (sessionId: string) => invoke<Fail2banStatus>("fail2ban_status", { sessionId }),
  fail2banUnban: (sessionId: string, jail: string | null, ip: string) => invoke<Fail2banStatus>("fail2ban_unban", { sessionId, jail, ip }),
  fail2banBan: (sessionId: string, jail: string, ip: string) => invoke<Fail2banStatus>("fail2ban_ban", { sessionId, jail, ip }),
  /** Orbital's permanent blocks and whether the server's firewall can enforce them. */
  blockedAddresses: (sessionId: string) => invoke<BlockList>("blocked_addresses", { sessionId }),
  blockAddress: (sessionId: string, ip: string) => invoke<BlockList>("block_address", { sessionId, ip }),
  unblockAddress: (sessionId: string, ip: string) => invoke<BlockList>("unblock_address", { sessionId, ip }),
  fail2banJailOptions: (sessionId: string) => invoke<JailOption[]>("fail2ban_jail_options", { sessionId }),
  fail2banSetJails: (sessionId: string, settings: JailSetting[], onProgress?: OnProgress) =>
    invoke<Fail2banStatus>("fail2ban_set_jails", { sessionId, settings, progress: progressChannel(onProgress) }),
  /** The SSH limits Orbital wrote, or null when it hasn't. */
  fail2banProtection: (sessionId: string) => invoke<SshProtection | null>("fail2ban_protection", { sessionId }),
  fail2banProtect: (sessionId: string, protection: SshProtection, force: boolean, onProgress?: OnProgress) =>
    invoke<Fail2banStatus>("fail2ban_protect", { sessionId, protection, force, progress: progressChannel(onProgress) }),

  certbotStatus: (sessionId: string) => invoke<CertbotStatus>("certbot_status", { sessionId }),
  certbotIssue: (sessionId: string, request: IssueRequest, onProgress?: OnProgress) =>
    invoke<ExecOutput>("certbot_issue", { sessionId, request, progress: progressChannel(onProgress) }),
  /** `token` goes to a root-only file on the server (certbot renews with it); null uses the one there. */
  certbotIssueDns: (sessionId: string, request: DnsIssueRequest, token: string | null, onProgress?: OnProgress) =>
    invoke<ExecOutput>("certbot_issue_dns", { sessionId, request, token, progress: progressChannel(onProgress) }),
  certbotRenew: (sessionId: string, name: string | null, mode: RenewMode, onProgress?: OnProgress) =>
    invoke<ExecOutput>("certbot_renew", { sessionId, name, mode, progress: progressChannel(onProgress) }),
  /** Turn HTTPS on in the nginx sites this certificate covers and that don't have it. */
  certbotInstall: (sessionId: string, name: string, redirect: boolean, onProgress?: OnProgress) =>
    invoke<ExecOutput>("certbot_install", { sessionId, name, redirect, progress: progressChannel(onProgress) }),
  /** Reload the web server after renewals, and turn certbot's timer on. */
  certbotFixRenewal: (sessionId: string) => invoke<ExecOutput>("certbot_fix_renewal", { sessionId }),
  certbotDelete: (sessionId: string, name: string, force = false, onProgress?: OnProgress) =>
    invoke<ExecOutput>("certbot_delete", { sessionId, name, force, progress: progressChannel(onProgress) }),

  /** Forward 127.0.0.1:localPort on this computer to remoteHost:remotePort as the server sees it. */
  openTunnel: (sessionId: string, remoteHost: string, remotePort: number, localPort: number | null, label: string | null) =>
    invoke<TunnelInfo>("open_tunnel", { sessionId, remoteHost, remotePort, localPort, label }),
  closeTunnel: (id: string) => invoke<void>("close_tunnel", { id }),
  listTunnels: () => invoke<TunnelInfo[]>("list_tunnels"),
  tunnelCheck: (id: string) => invoke<string>("tunnel_check", { id }),
  logFiles: (sessionId: string) => invoke<{ path: string; size: number }[]>("log_files", { sessionId }),
  followLogs: (sessionId: string, source: LogSource, lines: number, onEvent: (m: LogMessage) => void) => {
    const ch = new Channel<LogMessage>();
    ch.onmessage = onEvent;
    return invoke<string>("follow_logs", { sessionId, source, lines, onEvent: ch });
  },
  stopLogs: (id: string) => invoke<void>("stop_logs", { id }),
  listApps: (profileId: string) => invoke<App[]>("list_apps", { profileId }),
  saveApp: (profileId: string, id: string | null, input: AppInput) => invoke<App>("save_app", { profileId, id, input }),
  deleteApp: (id: string) => invoke<void>("delete_app", { id }),
  deployHistory: (appId: string) => invoke<DeployRecord[]>("deploy_history", { appId }),
  deployLog: (runId: string) => invoke<string>("deploy_log", { runId }),
  appCheckout: (sessionId: string, appId: string) => invoke<Checkout>("app_checkout", { sessionId, appId }),
  runDeploy: (sessionId: string, appId: string, rollbackTo: string | null, onEvent: (e: DeployEvent) => void) => {
    const ch = new Channel<DeployEvent>();
    ch.onmessage = onEvent;
    return invoke<DeployRecord>("run_deploy", { sessionId, appId, rollbackTo, onEvent: ch });
  },
  /** Puts a project's code into /srv/<name>, from a git address or a folder here; `key` is set when the repository needs one. */
  projectFetch: (sessionId: string, a: { name: string; url: string | null; branch: string | null; withKey: boolean; folder: string | null }, onProgress?: OnProgress) =>
    invoke<{ key: ProjectKey | null }>("project_fetch", { sessionId, ...a, progress: progressChannel(onProgress) }),
  projectRead: (sessionId: string, name: string, sub: string, folder: string | null) => invoke<ProjectRead>("project_read", { sessionId, name, sub, folder }),
  /** Installs, builds, starts and checks it. A failed step is in the answer, not an error. */
  projectStart: (sessionId: string, spec: ProjectSpec, onEvent: (e: DeployEvent) => void) => {
    const ch = new Channel<DeployEvent>();
    ch.onmessage = onEvent;
    return invoke<ProjectStarted>("project_start", { sessionId, spec, onEvent: ch });
  },
  cronReport: (sessionId: string) => invoke<CronReport>("cron_report", { sessionId }),
  /** Changes a user's crontab through `crontab -u USER -`; the change names the line it replaces. */
  cronChange: (sessionId: string, user: string, change: CronChange) => invoke<CronReport>("cron_change", { sessionId, user, change }),
  cronRecordFailures: (sessionId: string) => invoke<CronReport>("cron_record_failures", { sessionId }),
  cronRun: (sessionId: string, user: string, command: string) => invoke<ExecOutput>("cron_run", { sessionId, user, command }),
  cronPreview: (schedule: string, serverNow: string) => invoke<CronPreview>("cron_preview", { schedule, serverNow }),
  diskUsage: (sessionId: string, path: string) => invoke<DiskUsage>("disk_usage", { sessionId, path }),
  processUsage: (sessionId: string) => invoke<ProcessReport>("process_usage", { sessionId }),
  listUsers: (sessionId: string) => invoke<UsersReport>("list_users", { sessionId }),
  /** The password, when given, goes to chpasswd over stdin on the server. */
  sftpState: (sessionId: string) => invoke<SftpState>("sftp_state", { sessionId }),
  createSftpUser: (sessionId: string, name: string, password: string | null, key: string | null) => invoke<SftpState>("create_sftp_user", { sessionId, name, password, key }),
  removeSftpUser: (sessionId: string, name: string, deleteFiles: boolean) => invoke<SftpState>("remove_sftp_user", { sessionId, name, deleteFiles }),
  createUser: (sessionId: string, user: NewUser, password: string | null) => invoke<UsersReport>("create_user", { sessionId, user, password }),
  changeUser: (sessionId: string, name: string, change: UserChange, password: string | null = null, force = false) =>
    invoke<UsersReport>("change_user", { sessionId, name, change, password, force }),
  apacheStatus: (sessionId: string, container: string | null = null) => invoke<ApacheStatus>("apache_status", { sessionId, container }),
  /** a2ensite / a2dissite, undone if configtest fails. */
  apacheSite: (sessionId: string, name: string, enable: boolean) => invoke<ApacheStatus>("apache_site", { sessionId, name, enable }),
  haproxyStatus: (sessionId: string) => invoke<HaproxyStatus>("haproxy_status", { sessionId }),
  haproxyServerState: (sessionId: string, backend: string, server: string, state: HaServerState) =>
    invoke<HaproxyStatus>("haproxy_server_state", { sessionId, backend, server, state }),
  listDatabases: (sessionId: string, kind: DbKind, container: string | null = null) => invoke<DbServer>("list_databases", { sessionId, kind, container }),
  /** Dump on the server, download to `localPath`, remove the server copy. Returns bytes downloaded. */
  backupDatabase: (sessionId: string, kind: DbKind, name: string, format: BackupFormat, localPath: string, onProgress?: OnProgress) =>
    invoke<number>("backup_database", { sessionId, kind, name, format, localPath, progress: progressChannel(onProgress) }),
  redisInfo: (sessionId: string, container: string | null = null) => invoke<RedisInfo>("redis_info", { sessionId, container }),
  redisSettings: (sessionId: string, container: string | null = null) => invoke<RedisSettings>("redis_settings", { sessionId, container }),
  memcachedInfo: (sessionId: string, container: string | null = null) => invoke<MemcachedInfo>("memcached_info", { sessionId, container }),
  memcachedFlush: (sessionId: string, container: string | null = null) => invoke<MemcachedInfo>("memcached_flush", { sessionId, container }),
  redisAction: (sessionId: string, action: RedisAction, container: string | null = null) => invoke<RedisInfo>("redis_action", { sessionId, action, container }),
  systemInfo: (sessionId: string) => invoke<SystemInfo>("system_info", { sessionId }),
  metrics: (sessionId: string) => invoke<Metrics>("metrics", { sessionId }),
  stacks: (sessionId: string) => invoke<Stack[]>("stacks", { sessionId }),
  hostLog: (sessionId: string, hours: number) => invoke<HostLog>("host_log", { sessionId, hours }),
  logins: (sessionId: string) => invoke<LoginsReport>("logins", { sessionId }),
  traffic: (sessionId: string) => invoke<TrafficReport>("traffic", { sessionId }),
  enableRequestLogging: (sessionId: string) => invoke<void>("enable_request_logging", { sessionId }),
  disableRequestLogging: (sessionId: string) => invoke<void>("disable_request_logging", { sessionId }),
  captureDomains: (sessionId: string, seconds: number, onProgress?: OnProgress) => invoke<CaptureReport>("capture_domains", { sessionId, seconds, progress: progressChannel(onProgress) }),
  searchLogs: (sessionId: string, term: string, hours: number, source: SearchSource) => invoke<LogSearch>("search_logs", { sessionId, term, hours, source }),
  /** A new stack in /opt/stacks/<name>/compose.yaml (checked by docker compose config); deployed with `deploy`. */
  createStack: (sessionId: string, name: string, content: string, deploy: boolean, onProgress?: OnProgress) =>
    invoke<ExecOutput | null>("create_stack", { sessionId, name, content, deploy, progress: progressChannel(onProgress) }),
  appOptions: () => invoke<AppOption[]>("app_options"),
  dockerPlugins: (sessionId: string) => invoke<DockerPlugins>("docker_plugins", { sessionId }),
  /** Install Docker Compose and Buildx with the packages that match how Docker was installed. */
  installDockerPlugins: (sessionId: string, onProgress?: OnProgress) => invoke<DockerPlugins>("install_docker_plugins", { sessionId, progress: progressChannel(onProgress) }),
  /** Install a ready-made app as stack `name` on 127.0.0.1:`port`; generated passwords come back once in `shown`. */
  installApp: (sessionId: string, app: string, name: string, port: number, force: boolean, onProgress?: OnProgress) =>
    invoke<AppInstalled>("install_app", { sessionId, app, name, port, force, progress: progressChannel(onProgress) }),
  stackAction: (sessionId: string, name: string, file: string, action: StackAction, onProgress?: OnProgress) =>
    invoke<ExecOutput>("stack_action", { sessionId, name, file, action, progress: progressChannel(onProgress) }),
  /** Add a swap file of this many MB (refused when swap is already on or the disk is short). Returns the swap size in bytes. */
  addSwap: (sessionId: string, mb: number, onProgress?: OnProgress) => invoke<number>("add_swap", { sessionId, mb, progress: progressChannel(onProgress) }),
  /** Turn a command into a running systemd service; returns [running, systemctl output]. */
  createService: (sessionId: string, spec: ServiceSpec, onProgress?: OnProgress) => invoke<[boolean, string]>("create_service", { sessionId, spec, progress: progressChannel(onProgress) }),
  removeService: (sessionId: string, name: string) => invoke<void>("remove_service", { sessionId, name }),
  backupJobs: (sessionId: string) => invoke<BackupStatus[]>("backup_jobs", { sessionId }),
  saveBackupJob: (sessionId: string, job: BackupJob, onProgress?: OnProgress) => invoke<BackupJob>("save_backup_job", { sessionId, job, progress: progressChannel(onProgress) }),
  deleteBackupJob: (sessionId: string, id: string, files: boolean) => invoke<void>("delete_backup_job", { sessionId, id, files }),
  runBackup: (sessionId: string, id: string, onProgress?: OnProgress) => invoke<string>("run_backup", { sessionId, id, progress: progressChannel(onProgress) }),
  testBackupRestore: (sessionId: string, id: string, onProgress?: OnProgress) => invoke<string>("test_backup_restore", { sessionId, id, progress: progressChannel(onProgress) }),
  restoreScheduledBackup: (sessionId: string, id: string, file: string, to: RestoreTo, onProgress?: OnProgress) =>
    invoke<string>("restore_scheduled_backup", { sessionId, id, file, to, progress: progressChannel(onProgress) }),
  /** A server block's routes (location blocks), from its real file. */
  nginxRoutes: (sessionId: string, file: string, line: number) => invoke<RoutesView>("nginx_routes", { sessionId, file, line }),
  /** Preview (apply false) or make a route change: safe save with nginx -t, then reload. */
  nginxRouteChange: (sessionId: string, file: string, line: number, change: RouteChange, apply: boolean, onProgress?: OnProgress) =>
    invoke<RouteChangeReport>("nginx_route_change", { sessionId, file, line, change, apply, progress: progressChannel(onProgress) }),
  /** Services systemd reports as failed (for the health dot and the overview). */
  failedUnits: (sessionId: string) => invoke<string[]>("failed_units", { sessionId }),
  listServices: (sessionId: string) => invoke<Service[]>("list_services", { sessionId }),
  /** Ping, DNS, a TCP port, HTTP(S) or traceroute, run on the server. */
  netCheck: (sessionId: string, check: NetCheck, target: string, port: number | null) => invoke<NetResult>("net_check", { sessionId, check, target, port }),
  /** A unit's journal; since/until are Unix seconds. */
  unitLogs: (sessionId: string, unit: string, tail = 400, since: number | null = null, until: number | null = null) =>
    invoke<string>("unit_logs", { sessionId, unit, tail, since, until }),
  serviceDetail: (sessionId: string, unit: string) => invoke<ServiceDetail>("service_detail", { sessionId, unit }),
  serviceAction: (sessionId: string, unit: string, action: ServiceAction, onProgress?: OnProgress) =>
    invoke<ActionReport>("service_action", { sessionId, unit, action, progress: progressChannel(onProgress) }),
  listContainers: (sessionId: string) => invoke<Container[]>("list_containers", { sessionId }),
  containerStats: (sessionId: string) => invoke<ContainerStats[]>("container_stats", { sessionId }),
  inspectContainer: (sessionId: string, id: string) => invoke<any>("inspect_container", { sessionId, id }),
  /** The last `tail` lines; with since/until (ISO times) the last `tail` written between them. */
  containerLogs: (sessionId: string, id: string, tail = 500, since: string | null = null, until: string | null = null) =>
    invoke<string>("container_logs", { sessionId, id, tail, since, until }),
  containerAction: (sessionId: string, id: string, action: ContainerAction, onProgress?: OnProgress) =>
    invoke<ExecOutput>("container_action", { sessionId, id, action, progress: progressChannel(onProgress) }),
  /** docker compose up -d / restart / pull for a project or one service; returns Compose's output. */
  composeAction: (sessionId: string, target: ComposeTarget, action: ComposeAction, onProgress?: OnProgress) =>
    invoke<ExecOutput>("compose_action", { sessionId, target, action, progress: progressChannel(onProgress) }),
  /** The server's shell history, newest first (root's for root terminals), for terminal suggestions. */
  shellHistory: (sessionId: string, root: boolean) => invoke<string[]>("shell_history", { sessionId, root }),
  runCommand: (sessionId: string, command: string, privileged: boolean) =>
    invoke<ExecOutput>("run_command", { sessionId, command, privileged }),

  openTerminal: (sessionId: string, cols: number, rows: number, cwd: string | null, asRoot: boolean, onEvent: (m: TermMessage) => void, launch: TermLaunch = { kind: "shell" }, record = false) => {
    const ch = new Channel<TermMessage>();
    ch.onmessage = onEvent;
    return invoke<string>("open_terminal", { sessionId, cols, rows, cwd, asRoot, launch, record, onEvent: ch });
  },
  /** Start or stop recording an open terminal (output only). */
  setHideSecrets: (on: boolean) => invoke<void>("set_hide_secrets", { on }),
  terminalRecord: (terminalId: string, on: boolean) => invoke<void>("terminal_record", { terminalId, on }),
  /** A forwarded desktop, in this computer's own VNC or RDP viewer. */
  openDesktop: (port: number, rdp: boolean) => invoke<void>("open_desktop", { port, rdp }),
  tailnetServers: () => invoke<Tailnet>("tailnet_servers"),
  /** null when that server isn't a Proxmox one. */
  proxmoxGuests: (sessionId: string) => invoke<FoundServer[] | null>("proxmox_guests", { sessionId }),
  aiSetup: (sessionId: string) => invoke<AiSetup>("ai_setup", { sessionId }),
  aiSessions: (sessionId: string) => invoke<AiSession[]>("ai_sessions", { sessionId }),
  startAiSession: (sessionId: string, program: string, folder: string, task: string) => invoke<AiSession>("start_ai_session", { sessionId, program, folder, task }),
  stopAiSession: (sessionId: string, pane: string, session: string) => invoke<AiSession[]>("stop_ai_session", { sessionId, pane, session }),
  /** tmux sessions on the server, to reattach (root's for root terminals). */
  terminalLimit: (sessionId: string) => invoke<number>("terminal_limit", { sessionId }),
  /** After a reconnect: Mosh terminals of the old connection go on under the new one. */
  adoptTerminals: (old: string, next: string) => invoke<string[]>("adopt_terminals", { old, new: next }),
  tmuxNewWindow: (sessionId: string, session: string, root: boolean) => invoke<TmuxWindow>("tmux_new_window", { sessionId, session, root }),
  tmuxSessions: (sessionId: string, root: boolean) => invoke<TmuxSession[]>("tmux_sessions", { sessionId, root }),
  terminalWrite: (terminalId: string, data: string) => invoke<void>("terminal_write", { terminalId, data }),
  terminalResize: (terminalId: string, cols: number, rows: number) => invoke<void>("terminal_resize", { terminalId, cols, rows }),
  terminalClose: (terminalId: string) => invoke<void>("terminal_close", { terminalId }),

  processes: (sessionId: string) => invoke<Proc[]>("processes", { sessionId }),
  processDetail: (sessionId: string, pid: number) => invoke<ProcDetail>("process_detail", { sessionId, pid }),
  signalProcess: (sessionId: string, pid: number, signal: ProcSignal) => invoke<void>("signal_process", { sessionId, pid, signal }),
  reniceProcess: (sessionId: string, pid: number, nice: number) => invoke<void>("renice_process", { sessionId, pid, nice }),
  diskReport: (sessionId: string) => invoke<DiskReport>("disk_report", { sessionId }),
  installedPackages: (sessionId: string) => invoke<Package[]>("installed_packages", { sessionId }),
  searchPackages: (sessionId: string, term: string) => invoke<FoundPackage[]>("search_packages", { sessionId, term }),
  packagePlan: (sessionId: string, name: string, action: PkgAction) => invoke<PkgPlan>("package_plan", { sessionId, name, action }),
  /** Install or remove one package; a job. Removing what the server needs is refused unless forced. */
  packageChange: (sessionId: string, name: string, action: PkgAction, force: boolean, onProgress?: OnProgress) =>
    invoke<ExecOutput>("package_change", { sessionId, name, action, force, progress: progressChannel(onProgress) }),
  tlsInspect: (host: string, port: number) => invoke<TlsReport>("tls_inspect", { host, port }),
  checkSchedule: (sessionId: string, schedule: string) => invoke<ScheduleCheck>("check_schedule", { sessionId, schedule }),
  createTimer: (sessionId: string, spec: TimerSpec, onProgress?: OnProgress) => invoke<string>("create_timer", { sessionId, spec, progress: progressChannel(onProgress) }),
  removeTimer: (sessionId: string, name: string) => invoke<void>("remove_timer", { sessionId, name }),
  kernelReport: (sessionId: string) => invoke<KernelReport>("kernel_report", { sessionId }),
  /** Write Orbital's sysctl file with exactly these values (empty removes it) and load it; a job. */
  kernelApply: (sessionId: string, values: Record<string, string>, onProgress?: OnProgress) =>
    invoke<KernelReport>("kernel_apply", { sessionId, values, progress: progressChannel(onProgress) }),
  dockerStorage: (sessionId: string) => invoke<DockerStorage>("docker_storage", { sessionId }),
  /** Pull, remove or prune images; a job. */
  imageAction: (sessionId: string, action: ImageAction, onProgress?: OnProgress) =>
    invoke<ImageResult>("image_action", { sessionId, action, progress: progressChannel(onProgress) }),
  /** Stopped containers, images, networks and build cache in one go; a job. */
  dockerPrune: (sessionId: string, choice: PruneChoice, onProgress?: OnProgress) =>
    invoke<PruneResult>("docker_prune", { sessionId, choice, progress: progressChannel(onProgress) }),
  /** Delete one volume and its data; refused while a container uses it. */
  removeVolume: (sessionId: string, name: string) => invoke<DockerStorage>("remove_volume", { sessionId, name }),
  systemSettings: (sessionId: string) => invoke<SystemSettings>("system_settings", { sessionId }),
  setHostname: (sessionId: string, name: string) => invoke<SystemSettings>("set_hostname", { sessionId, name }),
  setTimezone: (sessionId: string, timezone: string) => invoke<SystemSettings>("set_timezone", { sessionId, timezone }),
  setTimeSync: (sessionId: string, on: boolean) => invoke<SystemSettings>("set_time_sync", { sessionId, on }),
  /** A SOCKS5 proxy on 127.0.0.1 through this server (1080 when free). */
  openSocksProxy: (sessionId: string, localPort: number | null, label: string | null) =>
    invoke<TunnelInfo>("open_socks_proxy", { sessionId, localPort, label }),
  containerLimits: (sessionId: string, id: string) => invoke<ContainerLimitsState>("container_limits", { sessionId, id }),
  /** docker update: memory/CPU caps and restart policy, live. */
  setContainerLimits: (sessionId: string, id: string, limits: ContainerLimits) => invoke<ContainerLimitsState>("set_container_limits", { sessionId, id, limits }),
  scheduleReboot: (sessionId: string, when: RebootWhen, message: string) => invoke<SystemSettings>("schedule_reboot", { sessionId, when, message }),
  cancelReboot: (sessionId: string) => invoke<SystemSettings>("cancel_reboot", { sessionId }),
  serviceLimits: (sessionId: string, unit: string) => invoke<LimitsState>("service_limits", { sessionId, unit }),
  /** Write Orbital's limits drop-in (empty removes it); sshd needs force. A job. */
  setServiceLimits: (sessionId: string, unit: string, limits: ServiceLimits, restart: boolean, force: boolean, onProgress?: OnProgress) =>
    invoke<LimitsState>("set_service_limits", { sessionId, unit, limits, restart, force, progress: progressChannel(onProgress) }),
  hardenState: (sessionId: string) => invoke<HardenState>("harden_state", { sessionId }),
  /** Write Orbital's sshd drop-in with exactly these settings (empty removes it), test and reload sshd. */
  hardenSsh: (sessionId: string, choices: Record<string, string>, force: boolean) => invoke<HardenResult>("harden_ssh", { sessionId, choices, force }),
  securityAudit: (sessionId: string, onProgress?: OnProgress) => invoke<AuditReport>("security_audit", { sessionId, progress: progressChannel(onProgress) }),
  sqlQuery: (sessionId: string, kind: DbKind, container: string | null, db: string, query: string, readOnly: boolean) =>
    invoke<SqlResult>("sql_query", { sessionId, kind, container, db, query, readOnly }),
  recordings: () => invoke<RecordingInfo[]>("recordings"),
  readRecording: (name: string) => invoke<string>("read_recording", { name }),
  deleteRecording: (name: string) => invoke<void>("delete_recording", { name }),
  snippets: () => invoke<Snippet[]>("snippets"),
  saveSnippet: (id: string | null, input: SnippetInput) => invoke<Snippet>("save_snippet", { id, input }),
  deleteSnippet: (id: string) => invoke<void>("delete_snippet", { id }),
  addExampleSnippets: () => invoke<Snippet[]>("add_example_snippets"),
  runSnippet: (id: string, sessionIds: string[], values: Record<string, string>, withSudo = false) => invoke<SnippetRun[]>("run_snippet", { id, sessionIds, values, withSudo }),
  localSshKeys: () => invoke<LocalKey[]>("local_ssh_keys"),
  /** Makes a key pair in the plugged-in security key; `verify` asks for its PIN at every sign-in. */
  generateSecurityKey: (name: string, comment: string, pin: string | null, verify: boolean) => invoke<LocalKey>("generate_security_key", { name, comment, pin, verify }),
  generateSshKey: (name: string, comment: string, passphrase: string | null) => invoke<LocalKey>("generate_ssh_key", { name, comment, passphrase }),
  authorizedKeys: (sessionId: string) => invoke<AuthorizedKeys>("authorized_keys", { sessionId }),
  addAuthorizedKey: (sessionId: string, line: string) => invoke<AuthorizedKeys>("add_authorized_key", { sessionId, line }),
  removeAuthorizedKey: (sessionId: string, line: string, force: boolean) => invoke<AuthorizedKeys>("remove_authorized_key", { sessionId, line, force }),
  /** A server's history between two times (Unix seconds) in at most `max` buckets: [bucket seconds, points]. */
  serverEvents: (sessionId: string, hours: number) => invoke<{ events: ServerEvent[]; partial: boolean }>("server_events", { sessionId, hours }),
  metricHistory: (profileId: string, from: number, to: number, max: number) => invoke<[number, MetricPoint[]]>("metric_history", { profileId, from, to, max }),
  metricMoment: (profileId: string, t: number, within: number) => invoke<Moment | null>("metric_moment", { profileId, t, within }),
  diskHistory: (profileId: string, from: number, to: number, max: number) => invoke<DiskSeries[]>("disk_history", { profileId, from, to, max }),
  metricEvents: (profileId: string, from: number, to: number) => invoke<MetricEvent[]>("metric_events", { profileId, from, to }),
  importMetricHistory: (profileId: string, points: MetricPoint[]) => invoke<number>("import_metric_history", { profileId, points }),
  uptimeRange: (from: number, to: number, max: number) => invoke<UptimeRange[]>("uptime_range", { from, to, max }),
  /** An open session's details (for a second window on the same server). */
  sessionInfo: (sessionId: string) => invoke<SessionInfo>("session_info", { sessionId }),
  /** Another Orbital window: on an open server (`attach`), connecting to a saved one (`connect`), or empty. */
  openWindow: (w: { attach?: string | null; connect?: string | null; tab?: string | null; page?: string | null; title?: string; at?: { x: number; y: number } | null }) =>
    invoke<void>("open_window", { attach: w.attach ?? null, connect: w.connect ?? null, tab: w.tab ?? null, page: w.page ?? null, title: w.title ?? null, x: w.at?.x ?? null, y: w.at?.y ?? null }),
  notifyChannels: () => invoke<NotifyChannel[]>("notify_channels"),
  saveNotifyChannel: (id: string | null, input: NotifyChannelInput) => invoke<NotifyChannel>("save_notify_channel", { id, input }),
  deleteNotifyChannel: (id: string) => invoke<void>("delete_notify_channel", { id }),
  testNotifyChannel: (id: string) => invoke<void>("test_notify_channel", { id }),
  /** The bot's name and the chats that wrote to it (so the user can pick one). */
  telegramLookup: (token: string) => invoke<TelegramBot>("telegram_lookup", { token }),
  /** Pass an alert on to Telegram, email or the agent (whichever channels take it). */
  /** `skipChannels`: channels a server's own watcher already sends to (Server alerts). */
  sendAlert: (alert: AlertOut, skipChannels?: string[]) => invoke<SendResult[]>("send_alert", { alert, skipChannels: skipChannels ?? null }),
  domains: () => invoke<Domain[]>("domains"),
  addDomain: (input: DomainInput) => invoke<Domain>("add_domain", { input }),
  updateDomain: (id: string, input: DomainInput) => invoke<Domain>("update_domain", { id, input }),
  removeDomain: (id: string) => invoke<void>("remove_domain", { id }),
  refreshDomain: (id: string) => invoke<Domain>("refresh_domain", { id }),
  openDomainLogin: (id: string) => invoke<void>("open_domain_login", { id }),
  /** `label` ("A www.example.com") is only for the activity log. */
  /** What public resolvers answer for a name; `expected` empty means any answer. */
  /** Cloudflare's own token page, with the permissions Orbital needs chosen. */
  openCloudflareTokens: () => invoke<void>("open_cloudflare_tokens"),
  cloudflareAccounts: () => invoke<CloudflareAccount[]>("cloudflare_accounts"),
  addCloudflareAccount: (name: string, token: string) => invoke<CloudflareAccount>("add_cloudflare_account", { name, token }),
  removeCloudflareAccount: (id: string) => invoke<void>("remove_cloudflare_account", { id }),
  cloudflareZones: (accountId: string) => invoke<DnsZone[]>("cloudflare_zones", { accountId }),
  cloudflareRecords: (accountId: string, zoneId: string) => invoke<DnsRecord[]>("cloudflare_records", { accountId, zoneId }),
  createDnsRecord: (accountId: string, zoneId: string, zone: string, input: DnsRecordInput) =>
    invoke<DnsRecord>("create_dns_record", { accountId, zoneId, zone, input }),
  updateDnsRecord: (accountId: string, zoneId: string, zone: string, recordId: string, input: DnsRecordInput) =>
    invoke<DnsRecord>("update_dns_record", { accountId, zoneId, zone, recordId, input }),
  deleteDnsRecord: (accountId: string, zoneId: string, recordId: string, label: string) =>
    invoke<void>("delete_dns_record", { accountId, zoneId, recordId, label }),
  dnsCheck: (name: string, rtype: DnsType, expected: string[]) => invoke<DnsCheck>("dns_check", { name, rtype, expected }),
  serverPublicAddresses: (sessionId: string) => invoke<string[]>("server_public_addresses", { sessionId }),
  /** Do these names resolve to this server? */
  dnsPointsHere: (sessionId: string, names: string[]) => invoke<{ addresses: string[]; checks: DnsCheck[] }>("dns_points_here", { sessionId, names }),

  auditQuery: (filter: { profileId?: string; category?: AuditCategory; search?: string; limit?: number; beforeSeq?: number; since?: string; until?: string; hideRoutine?: boolean }) =>
    invoke<AuditEvent[]>("audit_query", { filter }),
  auditVerify: () => invoke<{ ok: boolean; checked: number; firstBrokenSeq: number | null }>("audit_verify"),
  statsState: () => invoke<StatsState>("stats_state"),
  setStats: (enabled: boolean) => invoke<StatsState>("set_stats", { enabled }),
  exportData: (choice: ExportChoice, local: Record<string, string>, password: string | null) => invoke<string>("export_data", { choice, local, password }),
  importData: (text: string, password: string | null) => invoke<Imported>("import_data", { text, password }),
  /** A server's notes, kept encrypted on this computer. */
  notesLoad: (profileId: string) => invoke<string | null>("notes_load", { profileId }),
  notesSave: (profileId: string, text: string) => invoke<void>("notes_save", { profileId, text }),
  vpnTunnels: (sessionId: string) => invoke<Tunnels>("vpn_tunnels", { sessionId }),
  connections: (sessionId: string) => invoke<Connections>("connections", { sessionId }),
  blockPort: (sessionId: string, port: number, protocol: string, block: boolean) => invoke<void>("block_port", { sessionId, port, protocol, block }),
  keyAudit: (sessionId: string) => invoke<KeyAudit>("key_audit", { sessionId }),
  removeUserKey: (sessionId: string, user: string, line: string, force = false) => invoke<KeyAudit>("remove_user_key", { sessionId, user, line, force }),
  packageHolds: (sessionId: string) => invoke<Holds>("package_holds", { sessionId }),
  holdPackage: (sessionId: string, name: string, hold: boolean) => invoke<Holds>("hold_package", { sessionId, name, hold }),
  hostEntries: (sessionId: string) => invoke<HostEntry[]>("host_entries", { sessionId }),
  addHostEntry: (sessionId: string, address: string, names: string) => invoke<HostEntry[]>("add_host_entry", { sessionId, address, names }),
  removeHostEntry: (sessionId: string, line: string) => invoke<HostEntry[]>("remove_host_entry", { sessionId, line }),
  bootTime: (sessionId: string) => invoke<BootTime>("boot_time", { sessionId }),
  sudoRules: (sessionId: string) => invoke<SudoReport>("sudo_rules", { sessionId }),
  setSudoRule: (sessionId: string, rule: { who: string; noPassword: boolean; commands: string[] }, force = false) => invoke<SudoReport>("set_sudo_rule", { sessionId, rule, force }),
  removeSudoRule: (sessionId: string, file: string, force = false) => invoke<SudoReport>("remove_sudo_rule", { sessionId, file, force }),
  endSession: (sessionId: string, pid: number) => invoke<void>("end_session", { sessionId, pid }),
  dockerAudit: (sessionId: string) => invoke<{ checked: number; findings: DockerFinding[] }>("docker_audit", { sessionId }),
  autoUpdates: (sessionId: string) => invoke<AutoUpdates>("auto_updates", { sessionId }),
  setAutoUpdates: (sessionId: string, settings: { enabled: boolean; reboot: boolean; rebootTime: string }) => invoke<AutoUpdates>("set_auto_updates", { sessionId, settings }),
  netInfo: (sessionId: string) => invoke<NetInfo>("net_info", { sessionId }),
  setStatsDetails: (on: boolean, name: string) => invoke<StatsState>("set_stats_details", { on, name }),
  statsPing: (event: "opened" | "active", minutes = 0, errors: Record<string, number> = {}, usage?: StatsUsage) => invoke<boolean>("stats_ping", { event, minutes, errors, usage }),
  /** Sent to the project's feedback server; only what was typed, plus version and OS. */
  sendFeedback: (feedback: FeedbackInput) => invoke<void>("send_feedback", { feedback }),
  /** Whether this build has a feedback server (release builds); otherwise feedback goes to GitHub issues. */
  feedbackAvailable: () => invoke<boolean>("feedback_available"),
  saveText: (path: string, text: string) => invoke<void>("save_text", { path, text }),
  auditExport: (format: "json" | "csv", path: string) => invoke<void>("audit_export", { format, path }),
  /** Results and alerts from the uptime checks, for as long as the page lives. */
  uptimeWatch: (onEvent: (e: UptimeEvent) => void) => {
    const ch = new Channel<UptimeEvent>();
    ch.onmessage = onEvent;
    return invoke<void>("uptime_watch", { onEvent: ch });
  },
  listUptime: () => invoke<CheckStatus[]>("list_uptime"),
  saveUptimeCheck: (id: string | null, input: CheckInput) => invoke<Check>("save_uptime_check", { id, input }),
  setUptimePaused: (id: string, paused: boolean) => invoke<Check>("set_uptime_paused", { id, paused }),
  deleteUptimeCheck: (id: string) => invoke<void>("delete_uptime_check", { id }),
  runUptimeCheck: (id: string) => invoke<CheckStatus>("run_uptime_check", { id }),
};
