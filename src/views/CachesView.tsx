import { DatabaseZap, Eraser, FileCog, FolderOpen, RefreshCw, Server, Settings2 } from "lucide-react";
import { ReactNode, useState } from "react";
import { Why } from "../components/Why";
import { usePlace } from "../components/PlacePicker";
import { confirm, LiveNumber, Skeleton } from "../components/ui";
import { api, asApiError, MemcachedInfo, RedisSettings } from "../lib/api";
import { bytes, duration } from "../lib/format";
import { useKept } from "../lib/kept";
import { useRemote } from "../lib/remote";
import { SessionState, useStore, useStoreKeys } from "../store";
import { RedisBody } from "./DatabaseView";
import { ToolView } from "./ToolView";

type Kind = "redis" | "memcached";
type Part = "overview" | "settings" | "service";

const CACHES: { id: Kind; name: string }[] = [
  { id: "redis", name: "Redis" },
  { id: "memcached", name: "Memcached" },
];

/** Which caches this server has (on the host or in containers); a plain list for the switcher. */
export function cachesFound(s: SessionState): Kind[] {
  return CACHES.filter((c) => s.tools?.some((t) => t.id === c.id && (t.onHost || t.containers.length > 0))).map((c) => c.id);
}

/** One tab for every cache: pick Redis (or Valkey, KeyDB) or Memcached, then Overview, Settings, Service and logs. */
export function CachesView({ s, initial }: { s: SessionState; initial?: Kind }) {
  const found = cachesFound(s);
  const [kind, setKind] = useKept<Kind>(`${s.info.id}:caches:kind`, initial ?? found[0] ?? "redis");
  const [part, setPart] = useKept<Part>(`${s.info.id}:caches:part:${kind}`, "overview");
  const shown = CACHES.filter((c) => found.includes(c.id) || c.id === kind);
  return (
    <div className="view">
      <div className="subtabs">
        {shown.length > 1 && (
          <div className="segmented" aria-label="Which cache">
            {shown.map((c) => <button key={c.id} className={kind === c.id ? "on" : ""} onClick={() => setKind(c.id)}><DatabaseZap size={12} /> {c.name}</button>)}
          </div>
        )}
        <div className="segmented" aria-label="Section">
          <button className={part === "overview" ? "on" : ""} onClick={() => setPart("overview")}><DatabaseZap size={12} /> Overview</button>
          <button className={part === "settings" ? "on" : ""} onClick={() => setPart("settings")}><Settings2 size={12} /> Settings</button>
          <button className={part === "service" ? "on" : ""} onClick={() => setPart("service")}><Server size={12} /> Service and logs</button>
        </div>
      </div>
      <CachePanel key={`${kind}:${part}`} s={s} kind={kind} part={part} />
      {found.length === 0 && <p className="faint" style={{ padding: "0 14px 14px" }}>No cache was found on this server. Add Redis or Memcached from the + menu → You may try.</p>}
    </div>
  );
}

function CachePanel({ s, kind, part }: { s: SessionState; kind: Kind; part: Part }) {
  const [place, picker] = usePlace(s, kind);
  if (part === "service") return <ToolView s={s} toolId={kind} />;
  if (kind === "redis") return part === "overview" ? <RedisBody s={s} place={place} picker={picker} /> : <RedisSettingsPanel s={s} place={place} picker={picker} />;
  return part === "overview" ? <MemcachedOverview s={s} place={place} picker={picker} /> : <MemcachedSettings s={s} place={place} picker={picker} />;
}

function Bar({ picker, children, reload, loading }: { picker: ReactNode; children?: ReactNode; reload: () => void; loading: boolean }) {
  return (
    <div className="toolbar">
      {picker}
      <span className="spacer" />
      {children}
      <button className="icon-btn" aria-label="Refresh" onClick={reload}><RefreshCw size={14} className={loading ? "spin" : ""} /></button>
    </div>
  );
}

/** What each Redis setting does, in a few words. */
const REDIS_NOTES: Record<string, string> = {
  port: "The port clients connect to.",
  bind: "Which addresses it listens on. 127.0.0.1 means only this server.",
  "protected-mode": "Refuses outside connections when no password is set.",
  maxmemory: "The most memory it may use for data. 0 means no limit.",
  "maxmemory-policy": "What it removes when full. allkeys-lru drops the least recently used; noeviction refuses new data.",
  maxclients: "How many clients may connect at once.",
  timeout: "Seconds before an idle client is disconnected. 0 means never.",
  databases: "How many numbered databases (db0, db1, …) it has.",
  appendonly: "Whether every write is also logged to disk (AOF), so a crash loses less.",
  save: "When it writes a snapshot: seconds and changes, in pairs.",
  dir: "The folder its data files live in.",
};

function ConfigFile({ s, path }: { s: SessionState; path: string | null }) {
  const { openFile, showFolder } = useStoreKeys("openFile", "showFolder");
  if (!path) return null;
  const folder = path.replace(/\/[^/]*$/, "") || "/";
  return (
    <>
      <button className="btn" onClick={() => openFile(s.info.id, path)} title="Edit it; safe save keeps a backup"><FileCog size={13} /> Edit {path.split("/").pop()}</button>
      <button className="btn" onClick={() => showFolder(s.info.id, folder)}><FolderOpen size={13} /> Open folder</button>
    </>
  );
}

function RedisSettingsPanel({ s, place, picker }: { s: SessionState; place: string | null; picker: ReactNode }) {
  const { data: r, error, loading, reload } = useRemote<RedisSettings>(() => api.redisSettings(s.info.id, place), [s.info.id, place]);
  const { data: info } = useRemote(() => api.redisInfo(s.info.id, place), [s.info.id, place]);
  const file = r?.configFile ?? info?.configFile ?? s.tools?.find((t) => t.id === "redis")?.paths.find((p) => !p.isDir)?.path ?? null;
  return (
    <>
      <Bar picker={picker} reload={reload} loading={loading}>{!place && <ConfigFile s={s} path={file} />}</Bar>
      {error && <div className="empty"><div><h3>Couldn't read Redis settings</h3><p>{error.message}</p><Why service="redis" text={error.message} /><button className="btn" onClick={reload}>Try again</button></div></div>}
      {!r && !error && <Skeleton rows={6} />}
      {r?.error && <div className="notice"><b>The settings couldn't be read.</b><Why service="redis" text={r.error} /><pre className="output" style={{ marginTop: 8 }}>{r.error}</pre></div>}
      {r && !r.error && (
        <div className="scroll">
          <table className="table">
            <thead><tr><th>Setting</th><th>Value</th><th>What it does</th></tr></thead>
            <tbody>
              {r.settings.map((x) => (
                <tr key={x.key}>
                  <td className="mono">{x.key}</td>
                  <td className="mono">{x.key === "maxmemory" && Number(x.value) > 0 ? `${x.value} (${bytes(Number(x.value))})` : x.key === "maxmemory" ? "0 (no limit)" : x.value}</td>
                  <td className="muted">{REDIS_NOTES[x.key] ?? ""}</td>
                </tr>
              ))}
              <tr>
                <td className="mono">requirepass</td>
                <td>{r.passwordSet === null ? <span className="faint">can't tell</span> : r.passwordSet ? "set" : <span className="warn-text">not set</span>}</td>
                <td className="muted">{r.passwordSet === null ? "Orbital can't read the config file with this login; the password is never shown." : "A password clients must give. It is never shown here."}</td>
              </tr>
            </tbody>
          </table>
          <p className="faint" style={{ margin: "10px 14px" }}>These are the values Redis is using now. To change one, edit its config file and restart the service on the Service and logs section; Orbital checks nothing here for you.</p>
        </div>
      )}
    </>
  );
}

function MemcachedOverview({ s, place, picker }: { s: SessionState; place: string | null; picker: ReactNode }) {
  const toast = useStore((x) => x.toast);
  const { data: m, setData, error, loading, reload } = useRemote<MemcachedInfo>(() => api.memcachedInfo(s.info.id, place), [s.info.id, place]);
  const [busy, setBusy] = useState(false);
  async function flush() {
    const ok = await confirm({ title: "Delete everything in Memcached?", body: `All ${m?.items ?? 0} items are dropped at once. Apps refill the cache as they go; anything stored only in Memcached (such as sessions) is lost.`, confirmLabel: "Flush all", danger: true, requireText: "flush all" });
    if (!ok) return;
    setBusy(true);
    try {
      setData(await api.memcachedFlush(s.info.id, place));
      toast({ kind: "success", title: "Memcached flushed" });
    } catch (e) {
      toast({ kind: "error", title: "Flush failed", body: asApiError(e).message });
    } finally {
      setBusy(false);
    }
  }
  const hitRate = m?.hits != null && m.misses != null && m.hits + m.misses > 0 ? (m.hits / (m.hits + m.misses)) * 100 : null;
  return (
    <>
      <Bar picker={picker} reload={reload} loading={loading}>
        {m?.version && <span className="badge">Memcached {m.version}</span>}
        {m && !m.error && <button className="btn danger" disabled={busy || !m.items} onClick={flush}><Eraser size={13} /> Flush all</button>}
      </Bar>
      {error && <div className="empty"><div><h3>Couldn't read Memcached</h3><p>{error.message}</p><Why service="redis" text={error.message} /><button className="btn" onClick={reload}>Try again</button></div></div>}
      {!m && !error && <Skeleton rows={6} />}
      {m?.error && <div className="notice"><b>Memcached didn't answer.</b> {m.error} Start it on the Service and logs section.</div>}
      {m && !m.error && (
        <div className="scroll">
          <div className="stat-row">
            <div className="stat"><small>Memory used</small><b>{bytes(m.bytes)}</b><span className="faint">{m.limitBytes ? `of ${bytes(m.limitBytes)} limit` : "limit unknown"}</span></div>
            <div className="stat"><small>Items</small><b><LiveNumber value={m.items} /></b><span className="faint">stored now</span></div>
            <div className="stat"><small>Connections</small><b><LiveNumber value={m.connections} /></b><span className="faint">open now · port {m.port ?? "?"}</span></div>
            <div className="stat"><small>Cache hit rate</small><b>{hitRate != null ? <LiveNumber value={hitRate} decimals={1} suffix="%" /> : "—"}</b><span className="faint">since start</span></div>
            <div className="stat"><small>Evictions</small><b><LiveNumber value={m.evictions} /></b><span className="faint">{m.evictions ? "items dropped because it was full" : "none: it has room"}</span></div>
            <div className="stat"><small>Up for</small><b>{m.uptimeSecs != null ? duration(m.uptimeSecs) : "—"}</b><span className="faint">{m.threads ?? "?"} threads</span></div>
          </div>
        </div>
      )}
    </>
  );
}

function MemcachedSettings({ s, place, picker }: { s: SessionState; place: string | null; picker: ReactNode }) {
  const { data: m, error, loading, reload } = useRemote<MemcachedInfo>(() => api.memcachedInfo(s.info.id, place), [s.info.id, place]);
  const file = m?.configFile ?? s.tools?.find((t) => t.id === "memcached")?.paths.find((p) => !p.isDir)?.path ?? null;
  return (
    <>
      <Bar picker={picker} reload={reload} loading={loading}>{!place && <ConfigFile s={s} path={file} />}</Bar>
      {error && <div className="empty"><div><h3>Couldn't read Memcached</h3><p>{error.message}</p><button className="btn" onClick={reload}>Try again</button></div></div>}
      {!m && !error && <Skeleton rows={4} />}
      {m && (
        <div className="scroll">
          <table className="table">
            <thead><tr><th>Setting</th><th>Value</th><th>What it does</th></tr></thead>
            <tbody>
              <tr><td className="mono">-p</td><td className="mono">{m.port ?? "11211"}</td><td className="muted">The port clients connect to.</td></tr>
              <tr><td className="mono">-m</td><td className="mono">{m.limitBytes ? bytes(m.limitBytes) : "—"}</td><td className="muted">The most memory it may use for items; when full it drops the oldest unused ones.</td></tr>
              <tr><td className="mono">threads</td><td className="mono">{m.threads ?? "—"}</td><td className="muted">Worker threads (-t).</td></tr>
            </tbody>
          </table>
          <p className="faint" style={{ margin: "10px 14px" }}>Memcached has no password. Keep it listening on 127.0.0.1 only (the -l line in its config), or block its port on the Firewall tab. To change a setting, edit its config file and restart the service on the Service and logs section.</p>
        </div>
      )}
    </>
  );
}
