import { ArrowRight, Bookmark, Cable, Copy, ExternalLink, Globe, Play, Plug, ShieldCheck, Square, Trash2, X } from "lucide-react";
import { Rows } from "../components/ui";
import { useEffect, useMemo, useState } from "react";
import { api, asApiError, ListeningPort, TunnelInfo } from "../lib/api";
import { bytes } from "../lib/format";
import { openLocalPort } from "../lib/links";
import { loadSaved, routeText, runningFor, SavedTunnel, stateOf, storeSaved, tunnelProblem } from "../lib/savedTunnels";
import { SessionState, useStore } from "../store";

/** Well-known ports, so suggestions can say what they are and how to use them. */
export const KNOWN_PORTS: Record<number, { name: string; hint: string; web?: boolean; desktop?: "vnc" | "rdp" }> = {
  3389: { name: "Remote desktop (RDP)", hint: "Connect Windows App, mstsc or Remmina to", desktop: "rdp" },
  5900: { name: "Remote desktop (VNC)", hint: "Connect Screen Sharing or a VNC viewer to", desktop: "vnc" },
  5901: { name: "Remote desktop (VNC)", hint: "Connect Screen Sharing or a VNC viewer to", desktop: "vnc" },
  5902: { name: "Remote desktop (VNC)", hint: "Connect Screen Sharing or a VNC viewer to", desktop: "vnc" },
  5432: { name: "PostgreSQL", hint: "Connect TablePlus, DBeaver or psql to" },
  3306: { name: "MySQL", hint: "Connect TablePlus, Sequel Ace or mysql to" },
  6379: { name: "Redis", hint: "Connect RedisInsight or redis-cli to" },
  27017: { name: "MongoDB", hint: "Connect Compass or mongosh to" },
  9200: { name: "Elasticsearch", hint: "Open", web: true },
  15672: { name: "RabbitMQ admin", hint: "Open", web: true },
  3000: { name: "Web app / Grafana", hint: "Open", web: true },
  8080: { name: "Web app", hint: "Open", web: true },
  8000: { name: "Web app", hint: "Open", web: true },
  9090: { name: "Prometheus", hint: "Open", web: true },
  5601: { name: "Kibana", hint: "Open", web: true },
  8025: { name: "Mailpit / MailHog", hint: "Open", web: true },
};

const address = (t: TunnelInfo) => t.socks ? `127.0.0.1:${t.localPort}` : (KNOWN_PORTS[t.remotePort]?.web ? `http://localhost:${t.localPort}` : `127.0.0.1:${t.localPort}`);

/** Opens what a tunnel leads to: a web page in the browser, a desktop in this computer's viewer. */
async function openTunnelled(t: TunnelInfo) {
  const desktop = KNOWN_PORTS[t.remotePort]?.desktop;
  if (!desktop) return openLocalPort(t.localPort);
  try {
    await api.openDesktop(t.localPort, desktop === "rdp");
  } catch (e) {
    useStore.getState().toast({ kind: "error", title: "Couldn't open the desktop", body: asApiError(e).message });
  }
}

function copy(text: string) {
  navigator.clipboard?.writeText(text).catch(() => {});
}

/** Open a tunnel and tell the user where it is. Shared with the Open ports tab. */
export async function forward(s: SessionState, remotePort: number, remoteHost = "localhost", localPort: number | null = null) {
  const toast = useStore.getState().toast;
  const known = KNOWN_PORTS[remotePort];
  try {
    const t = await api.openTunnel(s.info.id, remoteHost, remotePort, localPort, known?.name ?? null);
    const at = address(t);
    copy(at);
    toast({ kind: "success", title: `${known?.name ?? `Port ${remotePort}`} is on your computer at ${at}`, body: `Copied to the clipboard. It stays open until you close it or disconnect.${t.localPort !== remotePort ? ` (${remotePort} was taken on this computer, so ${t.localPort} is used.)` : ""}` });
    return t;
  } catch (e) {
    toast({ kind: "error", title: "Couldn't open the tunnel", body: asApiError(e).message });
    return null;
  }
}

/** Ports on the server, available on this computer through the SSH connection. */
export function TunnelsView({ s }: { s: SessionState }) {
  const toast = useStore((x) => x.toast);
  const sid = s.info.id;
  const [tunnels, setTunnels] = useState<TunnelInfo[]>([]);
  const [ports, setPorts] = useState<ListeningPort[]>([]);
  const [remotePort, setRemotePort] = useState("");
  const [remoteHost, setRemoteHost] = useState("localhost");
  const [localPort, setLocalPort] = useState("");
  const [busy, setBusy] = useState(false);
  const profileId = s.info.profileId;
  const [saved, setSaved] = useState<SavedTunnel[]>(() => loadSaved(profileId));
  const [starting, setStarting] = useState<string[]>([]);
  const [failures, setFailures] = useState<Record<string, string>>({});
  const [checks, setChecks] = useState<Record<string, { ok: boolean; text: string } | "running">>({});

  function keep(list: SavedTunnel[]) { setSaved(list); storeSaved(profileId, list); }

  useEffect(() => {
    let stop = false;
    const tick = () => api.listTunnels().then((t) => !stop && setTunnels(t.filter((x) => x.sessionId === sid))).catch(() => {});
    tick();
    const timer = setInterval(tick, 2000);
    api.listeningPorts(sid).then((r) => setPorts(r.ports)).catch(() => {});
    return () => { stop = true; clearInterval(timer); };
  }, [sid]);

  // Ports the server listens on, deduplicated, known ones first.
  const suggestions = useMemo(() => {
    const seen = new Set<number>();
    return ports
      .filter((p) => p.protocol === "tcp" && p.port !== 22 && !seen.has(p.port) && seen.add(p.port))
      .filter((p) => !tunnels.some((t) => t.remotePort === p.port))
      .sort((a, b) => Number(!KNOWN_PORTS[a.port]) - Number(!KNOWN_PORTS[b.port]) || a.port - b.port)
      .slice(0, 12);
  }, [ports, tunnels]);

  async function open(port: number, host = "localhost", local: number | null = null) {
    setBusy(true);
    const t = await forward(s, port, host, local);
    if (t) setTunnels((x) => [...x, t]);
    setBusy(false);
  }

  async function openSocks() {
    setBusy(true);
    try {
      const t = await api.openSocksProxy(sid, null, "SOCKS proxy");
      copy(`127.0.0.1:${t.localPort}`);
      setTunnels((x) => [...x, t]);
      toast({ kind: "success", title: `SOCKS proxy on 127.0.0.1:${t.localPort}`, body: "Copied. Set it as a SOCKS5 proxy in a browser or app, and its traffic goes out from this server." });
    } catch (e) {
      toast({ kind: "error", title: "Couldn't start the proxy", body: asApiError(e).message });
    } finally {
      setBusy(false);
    }
  }
  const socks = tunnels.find((t) => t.socks);

  function saveForm() {
    const draft = { kind: "forward" as const, remoteHost: remoteHost.trim() || "localhost", remotePort: remotePort ? Number(remotePort) : null, localPort: localPort ? Number(localPort) : null };
    const why = tunnelProblem(draft);
    if (why) return toast({ kind: "error", title: "Can't save this tunnel", body: why });
    const name = `${KNOWN_PORTS[draft.remotePort!]?.name ?? `Port ${draft.remotePort}`}${draft.remoteHost === "localhost" ? "" : ` on ${draft.remoteHost}`}`;
    keep([...saved, { id: crypto.randomUUID(), name, kind: "forward", remoteHost: draft.remoteHost, remotePort: draft.remotePort!, localPort: draft.localPort }]);
    toast({ kind: "success", title: "Saved", body: "Start and stop it from Saved tunnels, without typing it again." });
  }
  function saveProxy() {
    keep([...saved, { id: crypto.randomUUID(), name: "SOCKS proxy", kind: "socks", remoteHost: "", remotePort: 0, localPort: null }]);
  }

  async function start(t: SavedTunnel) {
    setStarting((x) => [...x, t.id]);
    setFailures(({ [t.id]: _, ...rest }) => rest);
    try {
      const r = t.kind === "socks" ? await api.openSocksProxy(sid, t.localPort, t.name) : await api.openTunnel(sid, t.remoteHost, t.remotePort, t.localPort, t.name);
      setTunnels((x) => [...x, r]);
    } catch (e) {
      setFailures((f) => ({ ...f, [t.id]: asApiError(e).message }));
    } finally {
      setStarting((x) => x.filter((i) => i !== t.id));
    }
  }
  async function stop(t: SavedTunnel) {
    const r = runningFor(t, tunnels);
    if (r) await close(r);
    setChecks(({ [t.id]: _, ...rest }) => rest);
  }
  async function check(t: SavedTunnel) {
    const r = runningFor(t, tunnels);
    if (!r) return;
    setChecks((c) => ({ ...c, [t.id]: "running" }));
    try {
      const text = await api.tunnelCheck(r.id);
      setChecks((c) => ({ ...c, [t.id]: { ok: true, text } }));
    } catch (e) {
      setChecks((c) => ({ ...c, [t.id]: { ok: false, text: asApiError(e).message } }));
    }
  }

  async function close(t: TunnelInfo) {
    await api.closeTunnel(t.id).catch((e) => toast({ kind: "error", title: "Couldn't close the tunnel", body: asApiError(e).message }));
    setTunnels((x) => x.filter((y) => y.id !== t.id));
  }

  return (
    <div className="view">
      <div className="scroll">
        <div className="section-title">Saved tunnels</div>
        {saved.length === 0 ? (
          <p className="footnote" style={{ marginTop: 0 }}>Nothing saved. Fill in the form below and press Save, or save the proxy: each one then has its own Start and Stop, and keeps its setup when stopped.</p>
        ) : (
          <table className="table">
            <thead><tr><th>Name</th><th>Route</th><th>State</th><th /></tr></thead>
            <Rows>
              {saved.map((t) => {
                const run = runningFor(t, tunnels);
                const st = stateOf(run, starting.includes(t.id), failures[t.id]);
                const why = failures[t.id] ?? run?.lastError;
                const c = checks[t.id];
                return (
                  <tr key={t.id}>
                    <td><b>{t.name}</b></td>
                    <td className="mono muted">{run && !t.localPort ? routeText({ ...t, localPort: run.localPort }) : routeText(t)}</td>
                    <td style={{ whiteSpace: "normal" }}>
                      <span className={`badge ${st === "listening" ? "ok" : st === "failed" ? "bad" : ""}`}>{{ stopped: "Stopped", connecting: "Connecting…", listening: "Listening", failed: "Failed" }[st]}</span>
                      {st === "failed" && why && <div className="bad-text" style={{ fontSize: 12 }}>{why}</div>}
                      {c && c !== "running" && <div className={c.ok ? "ok-text" : "bad-text"} style={{ fontSize: 12 }}>{c.text}</div>}
                    </td>
                    <td className="nowrap" style={{ textAlign: "right" }}>
                      {run
                        ? <>
                          <button className="btn" disabled={c === "running"} onClick={() => void check(t)} title="Open a test connection through it"><ShieldCheck size={13} /> {c === "running" ? "Checking…" : "Check"}</button>{" "}
                          <button className="btn" onClick={() => void stop(t)}><Square size={12} /> Stop</button>
                        </>
                        : <button className="btn primary" disabled={st === "connecting"} onClick={() => void start(t)}><Play size={12} /> Start</button>}
                      <button className="icon-btn" aria-label="Delete saved tunnel" title="Delete the saved setup" onClick={() => { if (run) void close(run); keep(saved.filter((x) => x.id !== t.id)); }}><Trash2 size={13} /></button>
                    </td>
                  </tr>
                );
              })}
            </Rows>
          </table>
        )}
        <div className="section-title">Forward a port</div>
        <form className="tunnel-form" onSubmit={(e) => { e.preventDefault(); if (remotePort) void open(Number(remotePort), remoteHost.trim() || "localhost", localPort ? Number(localPort) : null); }}>
          <label className="field"><span>From: port on the server</span><input className="input mono" inputMode="numeric" autoFocus placeholder="8080" value={remotePort} onChange={(e) => setRemotePort(e.target.value.replace(/\D/g, ""))} /></label>
          <ArrowRight size={16} className="faint" style={{ alignSelf: "flex-end", marginBottom: 8 }} />
          <label className="field"><span>To: port on this computer</span><input className="input mono" inputMode="numeric" placeholder={remotePort || "same, if free"} value={localPort} onChange={(e) => setLocalPort(e.target.value.replace(/\D/g, ""))} /></label>
          <label className="field"><span>Server-side host</span><input className="input mono" value={remoteHost} onChange={(e) => setRemoteHost(e.target.value)} title="localhost for ports on the server itself (also containers published on 127.0.0.1); another address for machines only the server can reach" /></label>
          <button className="btn primary" disabled={busy || !remotePort}><Cable size={13} /> Forward</button>
          <button type="button" className="btn" disabled={!remotePort} onClick={saveForm} title="Keep this setup to start and stop later"><Bookmark size={13} /> Save</button>
        </form>
        <p className="footnote" style={{ marginTop: 4 }}>
          Example: a container started with <span className="mono">-p 127.0.0.1:8080:8080</span> is only reachable on the server. Forward 8080 → 8080 and open <span className="mono">http://localhost:8080</span> here.
        </p>
        <div className="section-title">Browse through this server</div>
        <div className="socks-row">
          <Globe size={16} className="faint" />
          <p>
            A SOCKS5 proxy on this computer: a browser or app set to use it reaches websites, and machines on the server's private network, as if it were on the server.
            For admin pages that only allow the server's address, or a private network behind it.
          </p>
          {socks
            ? <span className="mono ok-text nowrap">On at 127.0.0.1:{socks.localPort}</span>
            : <button className="btn" disabled={busy} onClick={() => void openSocks()}><Globe size={13} /> Start proxy</button>}
          <button className="btn" onClick={saveProxy} title="Keep the proxy in Saved tunnels"><Bookmark size={13} /> Save</button>
        </div>
        {socks && (
          <p className="footnote" style={{ marginTop: 0 }}>
            Try it: <span className="mono">curl --socks5-hostname 127.0.0.1:{socks.localPort} https://ifconfig.me</span> prints the server's address. In Firefox: Settings → Network settings → Manual proxy → SOCKS host 127.0.0.1, port {socks.localPort}, SOCKS v5, and tick "Proxy DNS".
          </p>
        )}
        <div className="section-title">Forwarded now</div>
        {tunnels.length === 0 ? (
          <div className="empty" style={{ flex: "none", padding: 18 }}><div><Cable size={24} className="faint" /><p>Nothing forwarded yet. Use the form above, or pick a port the server listens on below.</p></div></div>
        ) : (
          <table className="table">
            <thead><tr><th>On your computer</th><th /><th>On the server</th><th className="num">Connections</th><th className="num">Traffic</th><th /></tr></thead>
            <Rows>
              {tunnels.map((t) => (
                <tr key={t.id}>
                  <td><b className="mono">{address(t)}</b>{t.label && <div className="faint" style={{ fontSize: 12 }}>{KNOWN_PORTS[t.remotePort]?.hint ?? "Use"} this address</div>}</td>
                  <td style={{ width: 20 }}><ArrowRight size={14} className="faint" /></td>
                  <td className="mono muted">{t.socks ? <span>any address <span className="faint" style={{ fontFamily: "var(--sans)" }}>(SOCKS5)</span></span> : `${t.remoteHost}:${t.remotePort}`}{t.label && !t.socks && <div className="faint" style={{ fontSize: 12, fontFamily: "var(--sans)" }}>{t.label}</div>}{t.lastError && <div className="bad-text" style={{ fontSize: 12, fontFamily: "var(--sans)", whiteSpace: "normal" }}>Not working: {t.lastError}</div>}</td>
                  <td className="num">{t.openConnections} open <span className="faint">/ {t.totalConnections}</span></td>
                  <td className="num muted">{bytes(t.bytes)}</td>
                  <td className="nowrap" style={{ textAlign: "right" }}>
                    {!t.socks && (KNOWN_PORTS[t.remotePort]?.web || KNOWN_PORTS[t.remotePort]?.desktop) && <button className="btn" onClick={() => void openTunnelled(t)}><ExternalLink size={13} /> Open</button>}
                    <button className="icon-btn" aria-label="Copy address" title="Copy address" onClick={() => { copy(address(t)); toast({ kind: "info", title: `Copied ${address(t)}` }); }}><Copy size={13} /></button>
                    <button className="icon-btn" aria-label="Close tunnel" title="Close" onClick={() => close(t)}><X size={14} /></button>
                  </td>
                </tr>
              ))}
            </Rows>
          </table>
        )}

        {suggestions.length > 0 && <>
          <div className="section-title">Ports this server listens on</div>
          <div className="chips" style={{ padding: "0 12px 4px" }}>
            {suggestions.map((p) => (
              <button key={p.port} className="chip" disabled={busy} onClick={() => open(p.port)} title={`${p.process ?? "unknown program"} on ${p.address}`}>
                <Plug size={11} style={{ verticalAlign: -1 }} /> {KNOWN_PORTS[p.port]?.name ?? p.process ?? "port"} {p.port}
              </button>
            ))}
          </div>
        </>}

        <p className="footnote">
          A tunnel listens only on 127.0.0.1, so other computers on your network can't use it, and it travels inside the SSH connection: nothing is opened in the server's firewall.
          "Host as the server sees it" can also be another machine on the server's network, for example a database server only it can reach.
        </p>
      </div>
    </div>
  );
}
