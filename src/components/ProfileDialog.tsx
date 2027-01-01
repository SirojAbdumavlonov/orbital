import { open } from "@tauri-apps/plugin-dialog";
import { CheckCircle2, ChevronDown, FolderOpen, Loader2, PlugZap, ShieldQuestion } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { autoConnectFor, setAutoConnect, wantsAutoConnect } from "../lib/autoConnect";
import { useSettings } from "../lib/settings";
import { parseTags, useTags } from "../lib/tags";
import { schemeFor, setSchemeFor } from "../lib/profileScheme";
import { TERM_THEME_NAMES, themeLabel, type TermThemeName } from "../lib/termThemes";
import { api, ApiError, asApiError, AuthMethod, ConnectOpts, LocalKey, Profile, ProfileInput, Protocol, SharedCredential, SudoMode } from "../lib/api";
import { ParsedAddress, parseAddress } from "../lib/connectHelp";
import { accountChanged, advancedSummary, defaultSignIn } from "../lib/profileForm";
import { useStore, useStoreKeys } from "../store";
import { useGroupFolders } from "../lib/groupFolders";
import { groupPath } from "../lib/groups";
import { ColorGrid } from "./ColorGrid";
import { ConnectProblem, connectProblem } from "./ConnectProblem";
import { confirm, Modal } from "./ui";

const COLORS = ["#8fb4ff", "#4fbf8b", "#f2b544", "#e5645a", "#c79bff", "#7fd1b9"];

export const PROTOCOL_NAMES: Record<Protocol, string> = {
  sftp: "SFTP", ftp: "FTP", ftps: "FTPS", webdav: "WebDAV", webdavs: "WebDAV (HTTPS)", s3: "S3",
};

/** Kinds of connection, with the settings each service needs filled in. */
interface Preset {
  id: string;
  label: string;
  group: "Servers" | "File servers" | "Cloud storage";
  protocol: Protocol;
  port: number;
  host?: string;
  hostHint?: string;
  region?: string;
  pathStyle?: boolean;
  path?: string;
  note?: string;
}
const PRESETS: Preset[] = [
  { id: "sftp", label: "SSH server (SFTP)", group: "Servers", protocol: "sftp", port: 22 },
  { id: "ftp", label: "FTP", group: "File servers", protocol: "ftp", port: 21, note: "Plain FTP sends the password unencrypted. Use FTPS or SFTP when the server offers it." },
  { id: "ftps", label: "FTPS (FTP over TLS)", group: "File servers", protocol: "ftps", port: 21, note: "Explicit TLS (AUTH TLS). The server's certificate must be valid." },
  { id: "webdavs", label: "WebDAV (HTTPS)", group: "File servers", protocol: "webdavs", port: 443 },
  { id: "webdav", label: "WebDAV (HTTP)", group: "File servers", protocol: "webdav", port: 80, note: "Plain HTTP sends the password unencrypted." },
  { id: "nextcloud", label: "Nextcloud", group: "File servers", protocol: "webdavs", port: 443, hostHint: "cloud.example.com", path: "/remote.php/dav/files/{user}", note: "Use an app password (Settings → Security → Devices & sessions)." },
  { id: "owncloud", label: "ownCloud", group: "File servers", protocol: "webdavs", port: 443, hostHint: "cloud.example.com", path: "/remote.php/webdav" },
  { id: "aws", label: "Amazon S3", group: "Cloud storage", protocol: "s3", port: 443, host: "s3.amazonaws.com", region: "us-east-1", note: "Buckets in other regions are found automatically." },
  { id: "b2", label: "Backblaze B2", group: "Cloud storage", protocol: "s3", port: 443, host: "s3.us-west-004.backblazeb2.com", region: "us-west-004", note: "Use an application key; the endpoint is on the bucket's page." },
  { id: "r2", label: "Cloudflare R2", group: "Cloud storage", protocol: "s3", port: 443, hostHint: "ACCOUNT_ID.r2.cloudflarestorage.com", region: "auto", note: "Create an R2 API token with read and write access." },
  { id: "gcs", label: "Google Cloud Storage", group: "Cloud storage", protocol: "s3", port: 443, host: "storage.googleapis.com", region: "auto", note: "Uses HMAC keys (Cloud Storage → Settings → Interoperability)." },
  { id: "wasabi", label: "Wasabi", group: "Cloud storage", protocol: "s3", port: 443, host: "s3.wasabisys.com", region: "us-east-1" },
  { id: "spaces", label: "DigitalOcean Spaces", group: "Cloud storage", protocol: "s3", port: 443, host: "nyc3.digitaloceanspaces.com", region: "nyc3" },
  { id: "minio", label: "MinIO or other S3-compatible", group: "Cloud storage", protocol: "s3", port: 9000, hostHint: "minio.example.com", region: "us-east-1", pathStyle: true },
];

function presetFor(p: Pick<Profile, "protocol" | "host" | "initialPath">): Preset {
  const proto = p.protocol ?? "sftp";
  const byHost = PRESETS.find((x) => x.protocol === proto && ((x.host && p.host === x.host) || (x.hostHint?.startsWith("ACCOUNT") && p.host.endsWith(".r2.cloudflarestorage.com")) || (x.id === "b2" && p.host.endsWith(".backblazeb2.com")) || (x.id === "spaces" && p.host.endsWith(".digitaloceanspaces.com")) || (x.id === "wasabi" && p.host.endsWith(".wasabisys.com"))));
  const byPath = PRESETS.find((x) => x.protocol === proto && x.path && p.initialPath?.startsWith(x.path.replace("{user}", "")));
  return byHost ?? byPath ?? PRESETS.find((x) => x.protocol === proto) ?? PRESETS[0];
}

type TestState = { step: "running" } | { step: "ok"; ms: number; via: string[] } | { step: "failed"; error: ApiError };

export function ProfileDialog() {
  const { editing, setEditing, loadProfiles, toast, connect, profiles, profileSaved, setReconnectAsk, reconnect, sessions } = useStoreKeys("editing", "setEditing", "loadProfiles", "toast", "connect", "profiles", "profileSaved", "setReconnectAsk", "reconnect", "sessions");
  const groupFolders = useGroupFolders((x) => x.folders);
  const groupChoices = [...new Set([...groupFolders, ...profiles.map((p) => groupPath(p.groupName))])].filter(Boolean).sort();
  const existing = editing && editing !== "new" ? editing : null;
  const [f, setF] = useState<ProfileInput>(blank());
  const [tagText, setTagText] = useState("");
  const [scheme, setScheme] = useState<TermThemeName | "">("");
  // Connect by itself at launch: this server's own choice, or null to follow Settings.
  const [auto, setAuto] = useState<boolean | null>(null);
  const [moreColours, setMoreColours] = useState(false);
  const autoDefault = useSettings((x) => x.restoreSession);
  const [forwardAgent, setForwardAgent] = useState(false);
  const [forwardWas, setForwardWas] = useState(false);
  const [proxyKind, setProxyKind] = useState<"" | "socks5" | "http">("");
  const [proxyHost, setProxyHost] = useState("");
  const [proxyPort, setProxyPort] = useState("");
  const [credentials, setCredentials] = useState<SharedCredential[]>([]);
  const [credentialId, setCredentialId] = useState("");
  const [credentialWas, setCredentialWas] = useState("");
  const [password, setPassword] = useState("");
  const [sudoPassword, setSudoPassword] = useState("");
  const [savedSecret, setSavedSecret] = useState(false);
  const [busy, setBusy] = useState(false);
  const [preset, setPreset] = useState<Preset>(PRESETS[0]);
  const [advanced, setAdvanced] = useState(false);
  const [keys, setKeys] = useState<LocalKey[]>([]);
  /** The user chose how to sign in, so it isn't suggested any more. */
  const [chosen, setChosen] = useState(false);
  /** What was taken over from a pasted address, said once. */
  const [taken, setTaken] = useState<string | null>(null);
  const [test, setTest] = useState<TestState | null>(null);
  const testRun = useRef(0);
  const testBox = useRef<HTMLDivElement>(null);

  // A result is only about the settings it was made with: any change drops it, and one still running.
  useEffect(() => {
    testRun.current++;
    setTest(null);
  }, [editing, f, password]);
  useEffect(() => { if (test) testBox.current?.scrollIntoView({ block: "nearest" }); }, [test]);

  // A new server signs in with this computer's key, if there is one, until the user chooses.
  useEffect(() => {
    if (!editing) return;
    let gone = false;
    api.localSshKeys().then((k) => !gone && setKeys(k)).catch(() => {});
    return () => { gone = true; };
  }, [editing]);
  useEffect(() => {
    if (editing === "new" && !chosen && keys.length) setF((x) => ((x.protocol ?? "sftp") === "sftp" ? { ...x, ...defaultSignIn(keys) } : x));
  }, [editing, keys, chosen]);

  useEffect(() => {
    if (!editing) return;
    setPassword("");
    setSudoPassword("");
    setAdvanced(!!existing);
    setChosen(!!existing);
    setTaken(null);
    setTagText((existing ? useTags.getState().byProfile[existing.id] ?? [] : []).join(", "));
    setScheme((existing && schemeFor(existing.id)) || "");
    setAuto(existing ? autoConnectFor(existing.id) : null);
    setProxyKind("");
    setProxyHost("");
    setProxyPort("");
    setForwardAgent(false);
    setForwardWas(false);
    setCredentialId("");
    setCredentialWas("");
    api.credentials().then(setCredentials).catch(() => {});
    if (existing) {
      api.profileProxies().then((m) => {
        const p = m[existing.id];
        if (p) {
          setProxyKind(p.kind);
          setProxyHost(p.host);
          setProxyPort(String(p.port));
        }
      }).catch(() => {});
      api.agentForwards().then((l) => {
        setForwardAgent(l.includes(existing.id));
        setForwardWas(l.includes(existing.id));
      }).catch(() => {});
      api.credentialLinks().then((m) => {
        setCredentialId(m[existing.id] ?? "");
        setCredentialWas(m[existing.id] ?? "");
      }).catch(() => {});
      setF({ ...existing });
      setPreset(presetFor(existing));
      api.hasSecret(existing.id, existing.protocol === "sftp" && existing.authMethod === "key" ? "keyPassphrase" : "password").then(setSavedSecret).catch(() => {});
    } else {
      const filled = useStore.getState().newServer;
      setF({ ...blank(), ...filled });
      // Shows the jump host that was filled in.
      if (filled?.jumpProfileId) setAdvanced(true);
      setPreset(PRESETS[0]);
      setSavedSecret(false);
    }
  }, [editing]);

  if (!editing) return null;
  const set = <K extends keyof ProfileInput>(k: K, v: ProfileInput[K]) => setF((x) => ({ ...x, [k]: v }));
  const close = () => setEditing(null);
  const proto: Protocol = f.protocol ?? "sftp";
  const ssh = proto === "sftp";
  const s3 = proto === "s3";
  const dav = proto === "webdav" || proto === "webdavs";
  function pick(id: string) {
    const p = PRESETS.find((x) => x.id === id)!;
    setPreset(p);
    setF((x) => ({
      ...x,
      protocol: p.protocol,
      port: p.port,
      host: p.host ?? (PRESETS.some((q) => q.host && q.host === x.host) ? "" : x.host),
      region: p.region ?? null,
      pathStyle: !!p.pathStyle,
      initialPath: p.path ? p.path.replace("{user}", x.username || "{user}") : null,
      jumpProfileId: p.protocol === "sftp" ? x.jumpProfileId : null,
      // authMethod stays as chosen, for switching back to SSH; toInput() leaves it out for storage.
    }));
  }

  const toInput = (): ProfileInput => ({
    ...f,
    name: f.name || (s3 && !f.initialPath ? `${preset.label}` : f.initialPath && s3 ? f.initialPath : f.host),
    port: Number(f.port) || preset.port,
    ...(ssh ? {} : { authMethod: "password" as AuthMethod, sudoMode: "never" as SudoMode, jumpProfileId: null, keyPath: null }),
    initialPath: f.initialPath?.includes("{user}") ? f.initialPath.replace("{user}", f.username) : f.initialPath,
  });

  /** Fill the form from a pasted address or ssh command. */
  function take(a: ParsedAddress) {
    setF((x) => ({
      ...x,
      host: a.host,
      username: a.username ?? x.username,
      port: a.port ?? x.port,
      ...(a.keyPath ? { authMethod: "key" as AuthMethod, keyPath: a.keyPath } : {}),
    }));
    if (a.keyPath) setChosen(true);
    const got = [a.username && `user ${a.username}`, a.port && `port ${a.port}`, a.keyPath && `key ${a.keyPath}`].filter(Boolean);
    setTaken([
      got.length ? `Filled in from what you entered: ${got.join(", ")}.` : "",
      a.ignored.includes("-J") ? "The jump host (-J) isn't filled in: choose it under Advanced → Connect through." : "",
      a.ignored.some((o) => o !== "-J") ? `Not used: ${a.ignored.filter((o) => o !== "-J").join(", ")}.` : "",
    ].filter(Boolean).join(" ") || null);
  }

  async function runTest(trust?: { fingerprint: string; host: string; port: number }) {
    const run = ++testRun.current;
    setTest({ step: "running" });
    const opts: ConnectOpts = {
      ...(password && !(ssh && f.authMethod === "agent") ? { secret: password } : {}),
      // The confirmation is for the endpoint it was shown for; the engine trusts the key only there.
      ...(trust ? { acceptFingerprint: trust.fingerprint, acceptHost: trust.host, acceptPort: trust.port } : {}),
    };
    let result: TestState;
    try {
      result = { step: "ok", ...(await api.testConnection(existing?.id ?? null, toInput(), opts)) };
    } catch (e) {
      result = { step: "failed", error: asApiError(e) };
    }
    if (run === testRun.current) setTest(result);
  }

  async function save(andConnect: boolean) {
    if (ssh && proxyKind && (!proxyHost.trim() || !(Number(proxyPort) >= 1 && Number(proxyPort) <= 65535))) {
      toast({ kind: "error", title: "Check the proxy", body: "Give its address and a port between 1 and 65535, or choose No proxy." });
      return;
    }
    setBusy(true);
    try {
      const input = toInput();
      const p = existing ? await api.updateProfile(existing.id, input) : await api.createProfile(input);
      if (password) await api.setSecret(p.id, ssh && f.authMethod === "key" ? "keyPassphrase" : "password", password);
      if (sudoPassword) await api.setSecret(p.id, "sudoPassword", sudoPassword);
      await useTags.getState().save(p.id, parseTags(tagText));
      setSchemeFor(p.id, scheme || null);
      setAutoConnect(p.id, auto);
      if (ssh) {
        const wasProxy = existing ? !!(await api.profileProxies().catch(() => ({} as Record<string, unknown>)))[existing.id] : false;
        if (proxyKind) await api.setProfileProxy(p.id, { kind: proxyKind, host: proxyHost, port: Number(proxyPort) });
        else if (wasProxy) await api.setProfileProxy(p.id, null);
        if (forwardAgent !== forwardWas) await api.setAgentForward(p.id, forwardAgent);
        // After the secrets above: the credential's own sign-in is the one that stays.
        if (credentialId !== credentialWas || (credentialId && !existing)) await api.useCredential(p.id, credentialId || null);
      }
      await loadProfiles();
      close();
      // A connected server keeps its old settings until it reconnects.
      const live = Object.values(sessions).find((x) => x.profile.id === p.id && !x.lost);
      const needs = profileSaved(existing, p, !!password || !!sudoPassword) === "reconnect" || (ssh && forwardAgent !== forwardWas);
      if (live && needs) {
        if (andConnect) reconnect(live.info.id);
        else setReconnectAsk(live.info.id);
      } else if (andConnect) connect(p.id);
    } catch (e) {
      toast({ kind: "error", title: "Couldn't save server", body: asApiError(e).message });
    } finally {
      setBusy(false);
    }
  }

  async function remove() {
    if (!existing) return;
    const ok = await confirm({
      title: `Delete “${existing.name}”?`,
      body: "The bookmark and any passwords saved for it will be removed. The activity log is kept.",
      confirmLabel: "Delete server",
      danger: true,
    });
    if (!ok) return;
    try {
      await api.deleteProfile(existing.id);
    } catch (e) {
      toast({ kind: "error", title: "Couldn't delete server", body: asApiError(e).message });
      return;
    }
    await loadProfiles();
    close();
  }

  async function pickKey() {
    const path = await open({ multiple: false, directory: false, title: "Choose a private key", defaultPath: "~/.ssh" });
    if (typeof path === "string") {
      setChosen(true);
      set("keyPath", path);
    }
  }

  /** A failed test: a question to answer, or what went wrong and what to try. */
  function testProblem(error: ApiError) {
    const d = error.data ?? {};
    const hop = profiles.find((p) => p.id === d.profileId && p.id !== existing?.id);
    if (error.kind === "UnknownHostKey") {
      return (
        <>
          <div className="test-head"><ShieldQuestion size={15} /> <b>Is this your server?</b> <span className="faint">{d.host}:{d.port}</span></div>
          <p>Orbital hasn't connected to it before. Compare this fingerprint with the one your provider shows. Trusting it saves the fingerprint even if you don't save the server; you can remove it on the Security page.</p>
          <div className="fingerprint"><span className="faint">{d.algorithm}</span> {d.fingerprint}</div>
          <div><button className="btn primary" onClick={() => void runTest({ fingerprint: d.fingerprint, host: d.host, port: d.port })}>Trust and test</button></div>
        </>
      );
    }
    if (error.kind === "HostKeyMismatch") {
      return (
        <>
          <div className="test-head"><ShieldQuestion size={15} /> <b>This server's identity has changed</b></div>
          <p>{d.host}:{d.port} showed a different key from the one you trusted, so Orbital stopped. This happens when a server is reinstalled, or when someone is intercepting the connection. If you know it was reinstalled, remove its old key on the Security page, then test again.</p>
        </>
      );
    }
    if (error.kind === "CredentialsRequired") {
      const what = String(d.what ?? "password").toLowerCase();
      return (
        <>
          <div className="test-head"><b>{d.rejected ? "That passphrase doesn't open the key" : hop ? `${hop.name} needs its ${what}` : `Enter the ${what} to test`}</b></div>
          <p>
            {hop ? (d.rejected ? `It's the saved passphrase for ${hop.name}, the jump host. Enter the right one in its settings, then test again.` : `It's the jump host on the way. Save its ${what} in its settings, then test again.`)
              : d.rejected ? "Check the passphrase, or choose another key."
              : savedSecret ? `The saved ${what} is only used with the address and sign-in it was saved for, and those have changed.`
              : "It's used for this test only, unless you save the server."}
          </p>
        </>
      );
    }
    if (error.kind === "PresenceRequired" || error.kind === "InvalidInput") return <div className="test-head"><b>{error.message}</b></div>;
    const help = connectProblem(error, hop ?? { ...f, port: Number(f.port) || preset.port, protocol: proto, keyPath: f.keyPath ?? null, jumpProfileId: f.jumpProfileId ?? null }, profiles);
    return (
      <>
        <div className="test-head"><b>{help.title}</b>{hop && <span className="faint">{hop.name}, the jump host</span>}</div>
        <ConnectProblem help={help} />
      </>
    );
  }

  const secretLabel = s3 ? "Secret access key" : ssh && f.authMethod === "key" ? "Key passphrase" : "Password";
  const portField = (
    <label className="field">
      <span>Port</span>
      <input className="input mono" inputMode="numeric" value={f.port ?? preset.port} onChange={(e) => set("port", Number(e.target.value.replace(/\D/g, "")) || preset.port)} />
    </label>
  );
  const usernameField = (
    <label className="field">
      <span>{s3 ? "Access key ID" : "Username"}</span>
      <input className="input mono" placeholder={s3 ? "AKIA…" : proto === "ftp" || proto === "ftps" ? "anonymous" : "root, ubuntu, deploy…"} value={f.username} onChange={(e) => set("username", e.target.value.trim())} />
    </label>
  );
  // Passwords saved for another server or account aren't offered: saving removes them.
  const moved = !!existing && accountChanged(existing, { ...f, port: Number(f.port) || preset.port });
  const isPassphrase = ssh && f.authMethod === "key";
  const keepsSecret = savedSecret && (!moved || isPassphrase);
  const chosenKey = keys.find((k) => k.path === f.keyPath);
  // A key known to have no passphrase needs no field for one.
  const needsSecret = f.authMethod === "password" || (f.authMethod === "key" && (!chosenKey || chosenKey.encrypted || savedSecret || !!password));
  const summary = advancedSummary(f, preset.port, profiles.find((p) => p.id === f.jumpProfileId)?.name ?? null);
  const groups = ["Servers", "File servers", "Cloud storage"] as const;
  return (
    <>
    <Modal
      title={existing ? "Edit server" : "Add server"}
      subtitle="Passwords, passphrases and keys are saved encrypted on this computer, and only Orbital can read them."
      onClose={close}
      footer={
        <>
          {existing && <button className="btn danger" onClick={remove}>Delete</button>}
          <button className="btn left" disabled={test?.step === "running" || !f.host || !f.username} title="Connects and signs in with these settings, then disconnects. Doesn't save the server or its password." onClick={() => void runTest()}>
            {test?.step === "running" ? <Loader2 size={13} className="spin" /> : <PlugZap size={13} />} Test connection
          </button>
          <button className="btn" onClick={close}>Cancel</button>
          <button className="btn" disabled={busy || !f.host || !f.username} onClick={() => save(false)}>Save</button>
          <button className="btn primary" disabled={busy || !f.host || !f.username} onClick={() => save(true)}>Save and connect</button>
        </>
      }
    >
      <label className="field">
        <span>Connection</span>
        <select className="input" value={preset.id} onChange={(e) => pick(e.target.value)}>
          {groups.map((g) => (
            <optgroup key={g} label={g}>
              {PRESETS.filter((p) => p.group === g).map((p) => <option key={p.id} value={p.id}>{p.label}</option>)}
            </optgroup>
          ))}
        </select>
        {ssh ? <span className="hint">The full workbench: files, services, terminal, monitoring and every tool.</span> : <span className="hint">{preset.note ? `${preset.note} ` : ""}Files only: browse, edit, upload and download.</span>}
      </label>
      <div className={ssh ? "grid2" : "grid-host"}>
        <label className="field">
          <span>{s3 ? "Endpoint" : ssh ? "Address" : "Host"}</span>
          <input
            className="input mono"
            autoFocus
            placeholder={preset.hostHint ?? preset.host ?? "203.0.113.10 or web-01.example.com"}
            value={f.host}
            onChange={(e) => { set("host", e.target.value.trim()); setTaken(null); }}
            // "deploy@host:2222", or a whole ssh command, fills in the rest of the form.
            onPaste={(e) => {
              const el = e.currentTarget;
              const replacesAll = !el.value || (el.selectionStart === 0 && el.selectionEnd === el.value.length);
              const a = ssh && replacesAll ? parseAddress(e.clipboardData.getData("text")) : null;
              if (a) { e.preventDefault(); take(a); }
            }}
            onBlur={() => { const a = ssh ? parseAddress(f.host) : null; if (a) take(a); }}
          />
        </label>
        {ssh ? usernameField : portField}
      </div>
      {taken && <p className="hint" role="status" style={{ margin: "-6px 0 0" }}>{taken}</p>}
      {!ssh && usernameField}

      {!ssh && (
        <label className="field">
          <span>{secretLabel}</span>
          <input
            className="input"
            type="password"
            placeholder={keepsSecret ? "Saved — leave empty to keep" : "Ask when connecting"}
            value={password}
            onChange={(e) => setPassword(e.target.value)}
          />
        </label>
      )}
      {s3 && (
        <div className="grid2">
          <label className="field">
            <span>Bucket</span>
            <input className="input mono" placeholder="All buckets" value={f.initialPath ?? ""} onChange={(e) => set("initialPath", e.target.value.trim() || null)} />
            <span className="hint">Needed when the keys may only see one bucket.</span>
          </label>
          <label className="field">
            <span>Region</span>
            <input className="input mono" placeholder="us-east-1" value={f.region ?? ""} onChange={(e) => set("region", e.target.value.trim() || null)} />
            <label className="check" style={{ marginTop: 6 }}><input type="checkbox" checked={!!f.pathStyle} onChange={(e) => set("pathStyle", e.target.checked)} /><span>Path-style addresses (host/bucket)</span></label>
          </label>
        </div>
      )}
      {(dav || proto === "ftp" || proto === "ftps") && (
        <label className="field">
          <span>{dav ? "WebDAV path" : "Open folder"}</span>
          <input className="input mono" placeholder={dav ? preset.path ?? "/ (the server's WebDAV folder)" : "Home folder"} value={f.initialPath ?? ""} onChange={(e) => set("initialPath", e.target.value.trim() || null)} />
          {dav && <span className="hint">Where the server's WebDAV share starts. It is shown as the top folder.</span>}
        </label>
      )}

      {ssh && <>
      <div className="field">
        <span>Sign in with</span>
        <div className="segmented">
          {(["password", "key", "agent"] as AuthMethod[]).map((m) => (
            <button key={m} className={f.authMethod === m ? "on" : ""} onClick={() => { setChosen(true); set("authMethod", m); if (m === "key" && !f.keyPath && keys.length) set("keyPath", defaultSignIn(keys).keyPath); }}>
              {m === "password" ? "Password" : m === "key" ? "Private key" : "SSH agent"}
            </button>
          ))}
        </div>
      </div>

      {f.authMethod === "key" && (
        <label className="field">
          <span>Private key</span>
          <div style={{ display: "flex", gap: 6 }}>
            <input className="input mono" placeholder="~/.ssh/id_ed25519" value={f.keyPath ?? ""} onChange={(e) => { setChosen(true); set("keyPath", e.target.value); }} />
            <button className="btn" onClick={pickKey}><FolderOpen size={14} /> Choose</button>
          </div>
          {keys.length > 0 && (
            <div className="key-choices" role="group" aria-label="Keys on this computer">
              {keys.map((k) => (
                <button key={k.path} type="button" className={`chip ${k.path === f.keyPath ? "on" : ""}`} aria-pressed={k.path === f.keyPath} title={[k.comment, k.encrypted ? "Has a passphrase" : ""].filter(Boolean).join(" · ")} onClick={(e) => { e.preventDefault(); setChosen(true); set("keyPath", k.path); }}>{k.name}</button>
              ))}
            </div>
          )}
        </label>
      )}
      {f.authMethod === "agent" && (
        <p className="note">Uses the keys loaded in your SSH agent (ssh-add, 1Password, Secretive). Nothing is stored by Orbital.</p>
      )}
      {needsSecret && (
        <label className="field">
          <span>{secretLabel}</span>
          <input
            className="input"
            type="password"
            placeholder={keepsSecret ? "Saved — leave empty to keep" : f.authMethod !== "key" ? "Ask when connecting" : chosenKey?.encrypted ? "Ask when connecting" : "Leave empty if the key has none"}
            value={password}
            onChange={(e) => { setChosen(true); setPassword(e.target.value); }}
          />
        </label>
      )}
      </>}

      {moved && (
        <p className="note" style={{ margin: 0 }} role="status">
          This is a different server or account. When you save, any password saved for {existing.username}@{existing.host} is removed, so it can't be sent here. Enter this one's password now, or when connecting.
        </p>
      )}

      <div className="advanced">
        <button type="button" className={`advanced-head ${advanced ? "open" : ""}`} aria-expanded={advanced} onClick={() => setAdvanced(!advanced)}>
          <ChevronDown size={14} /> <b>Advanced</b>
          <span className="faint">{!advanced && (summary.length ? summary.join(" · ") : ssh ? "name, port, jump host, admin access, group" : "name, group")}</span>
        </button>
        {advanced && <div className="advanced-body">
      <div className={ssh ? "grid-host" : ""}>
        <label className="field">
          <span>Name</span>
          <input className="input" placeholder={f.host || "Production web"} value={f.name} onChange={(e) => set("name", e.target.value)} />
        </label>
        {ssh && portField}
      </div>
      {ssh && <>
      <div className="grid2">
        <label className="field">
          <span>Administrator access</span>
          <select className="input" value={f.sudoMode ?? "auto"} onChange={(e) => set("sudoMode", e.target.value as SudoMode)}>
            <option value="auto">Automatic (sudo -n unless root)</option>
            <option value="password">sudo with password</option>
            <option value="noPassword">sudo without password</option>
            <option value="never">Never elevate</option>
          </select>
          <span className="hint">Used to restart services and save root-owned files.</span>
        </label>
        {f.sudoMode === "password" ? (
          <label className="field">
            <span>sudo password</span>
            <input className="input" type="password" placeholder={moved ? "Enter it for this server" : f.authMethod === "password" ? "Same as login if empty" : "Required for sudo"} value={sudoPassword} onChange={(e) => setSudoPassword(e.target.value)} />
          </label>
        ) : (
          <label className="field">
            <span>Open folder</span>
            <input className="input mono" placeholder="Home directory" value={f.initialPath ?? ""} onChange={(e) => set("initialPath", e.target.value || null)} />
          </label>
        )}
      </div>

      <label className="field">
        <span>Connect through</span>
        <select className="input" value={f.jumpProfileId ?? ""} onChange={(e) => set("jumpProfileId", e.target.value || null)}>
          <option value="">Directly</option>
          {profiles.filter((p) => p.id !== existing?.id && (p.protocol ?? "sftp") === "sftp").map((p) => (
            <option key={p.id} value={p.id}>{p.name} ({p.username}@{p.host})</option>
          ))}
        </select>
        <span className="hint">Jump host (bastion). Each server on the route keeps its own host key check and credentials.</span>
      </label>
      {ssh && <>
      <div className="field">
        <span>Proxy</span>
        <div style={{ display: "grid", gridTemplateColumns: "130px 1fr 90px", gap: 6 }}>
          <select className="input" value={proxyKind} onChange={(e) => setProxyKind(e.target.value as "" | "socks5" | "http")} aria-label="Proxy type">
            <option value="">No proxy</option>
            <option value="socks5">SOCKS5</option>
            <option value="http">HTTP CONNECT</option>
          </select>
          <input className="input mono" placeholder="proxy.example.com" disabled={!proxyKind} value={proxyHost} onChange={(e) => setProxyHost(e.target.value)} aria-label="Proxy address" />
          <input className="input mono" placeholder="1080" inputMode="numeric" disabled={!proxyKind} value={proxyPort} onChange={(e) => setProxyPort(e.target.value.replace(/\D/g, ""))} aria-label="Proxy port" />
        </div>
        <span className="hint">For networks that only let SSH out through a proxy. Without a sign-in for the proxy itself; the server's own host key and sign-in are checked as always.</span>
      </div>
      <div className="field">
        <label className="check">
          <input type="checkbox" className="switch" checked={forwardAgent} onChange={(e) => setForwardAgent(e.target.checked)} />
          Forward my SSH agent
        </label>
        {forwardAgent && <span className="hint">Terminals here can use your SSH keys, for example to git pull from a private repository. The keys stay on this computer, but anyone with administrator rights on this server can use them while a terminal is open. Turn it on only for servers you trust.</span>}
      </div>
      {credentials.length > 0 && (
        <label className="field">
          <span>Shared credential</span>
          <select className="input" value={credentialId} onChange={(e) => setCredentialId(e.target.value)}>
            <option value="">None (this server's own)</option>
            {credentials.map((c) => <option key={c.id} value={c.id}>{c.name} ({c.username})</option>)}
          </select>
          <span className="hint">Uses that credential's user name and password or key, and follows it when it changes. Make them in Settings → Security.</span>
        </label>
      )}
      </>}
      </>}
      <div className="grid2">
        <label className="field">
          <span>Tags</span>
          <input className="input" placeholder="web, eu" value={tagText} onChange={(e) => setTagText(e.target.value)} />
          <span className="hint">Separate with commas. Click a tag in the sidebar or on Home to show only servers that have it.</span>
        </label>
        {ssh && (
          <label className="field">
            <span>Terminal colours</span>
            <select className="input" value={scheme} onChange={(e) => setScheme(e.target.value as TermThemeName | "")}>
              <option value="">Same as the app</option>
              {TERM_THEME_NAMES.map((n) => <option key={n} value={n}>{themeLabel(n)}</option>)}
            </select>
            <span className="hint">This server's terminals use these colours, whatever Settings says.</span>
          </label>
        )}
      </div>
      <label className="field field-switch">
        <span>Connect when Orbital starts</span>
        <input
          type="checkbox"
          className="switch"
          checked={wantsAutoConnect(auto, autoDefault)}
          onChange={(e) => setAuto(e.target.checked === autoDefault ? null : e.target.checked)}
        />
        <span className="hint">Opens this server by itself at launch, on the tab and folder you left it on, and lets Orbital visit it quietly to keep its alert script current. A server that needs a password or a new host key waits for you. {autoDefault ? "Off here, it stays closed until you open it." : "Servers are closed at launch unless you turn this on."}</span>
      </label>
      <div className="grid2">
        <label className="field">
          <span>Group</span>
          <input className="input" placeholder="Production" list="profile-groups" value={f.groupName ?? ""} onChange={(e) => set("groupName", e.target.value || null)} />
          <datalist id="profile-groups">{groupChoices.map((g) => <option key={g} value={g} />)}</datalist>
          <span className="hint">A / puts a group inside a group: orbital/development.</span>
        </label>
        <div className="field">
          <span>Label colour</span>
          <div style={{ display: "flex", gap: 6, height: 30, alignItems: "center" }}>
            {COLORS.map((c) => (
              <button
                key={c}
                aria-label={`Colour ${c}`}
                onClick={() => set("color", f.color === c ? null : c)}
                style={{ width: 20, height: 20, borderRadius: "50%", background: c, border: f.color === c ? "2px solid var(--ink)" : "2px solid transparent" }}
              />
            ))}
            {f.color && !COLORS.includes(f.color) && (
              <button aria-label={`Colour ${f.color}`} onClick={() => set("color", null)} title="Click to clear" style={{ width: 20, height: 20, borderRadius: "50%", background: f.color, border: "2px solid var(--ink)" }} />
            )}
            <button className="btn small" onClick={() => setMoreColours(true)} title="All 256 colours">More…</button>
          </div>
        </div>
      </div>
        </div>}
      </div>

      {test && (
        <div ref={testBox} className={`test-result ${test.step}`} role="status">
          {test.step === "running" && <div className="test-head"><Loader2 size={15} className="spin" /> Connecting to {f.host}…</div>}
          {test.step === "ok" && (
            <>
              <div className="test-head"><CheckCircle2 size={15} /> <b>It works</b> <span className="faint">signed in as {f.username}{test.via.length ? `, through ${test.via.join(", ")}` : ""} · {test.ms < 1000 ? `${test.ms} ms` : `${(test.ms / 1000).toFixed(1)} s`}</span></div>
              <p>Orbital disconnected again. {existing ? "Your changes aren't saved" : "The server isn't saved"} yet.</p>
            </>
          )}
          {test.step === "failed" && testProblem(test.error)}
        </div>
      )}
    </Modal>
    {moreColours && (
      <Modal title="Label colour" subtitle="Pick any of 256 colours." onClose={() => setMoreColours(false)}>
        <ColorGrid value={f.color} onPick={(c) => { set("color", c); setMoreColours(false); }} />
      </Modal>
    )}
    </>
  );
}

function blank(): ProfileInput {
  return { name: "", host: "", port: 22, username: "", authMethod: "password", keyPath: null, sudoMode: "auto", groupName: null, color: null, initialPath: null, jumpProfileId: null, protocol: "sftp", region: null, pathStyle: false };
}
