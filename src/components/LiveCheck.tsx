import { CheckCircle2, XCircle } from "lucide-react";
import { useEffect, useState } from "react";
import { api, asApiError, type Certificate } from "../lib/api";
import { liveState, type Live } from "../lib/certs";

const LIVE: Record<Live, { ok?: boolean; text: string }> = {
  ok: { ok: true, text: "visitors get this certificate" },
  other: { text: "visitors get another certificate" },
  old: { text: "visitors still get the one from before the renewal: reload the web server" },
  untrusted: { text: "visitors get this certificate, but browsers don't trust it" },
};

/** Opens each name from this computer, as a visitor would, and says whether this certificate is what comes back. */
export function LiveCheck({ c, only, auto, className = "" }: { c: Certificate; /** Just these names of it. */ only?: string[]; /** Check at once, without a click. */ auto?: boolean; className?: string }) {
  const [rows, setRows] = useState<{ name: string; live?: Live; error?: string }[] | null>(null);
  const [busy, setBusy] = useState(false);
  const names = (only ?? c.domains).filter((d) => !d.startsWith("*"));
  async function check() {
    setBusy(true);
    setRows(await Promise.all(names.slice(0, 20).map((name) =>
      api.tlsInspect(name, 443).then((r) => ({ name, live: liveState(name, c, r) }), (e) => ({ name, error: asApiError(e).message })))));
    setBusy(false);
  }
  useEffect(() => { if (auto && names.length > 0) void check(); }, []);
  if (names.length === 0) return null;
  return (
    <div className={`notice dns-ready ${className} ${rows?.every((x) => x.live === "ok") ? "ok" : ""}`}>
      <div className="dns-ready-head">
        <b>What do visitors get?</b>
        <span className="spacer" />
        <button className="btn" disabled={busy} title="Opens each name over HTTPS from this computer" onClick={() => void check()}>{busy ? "Checking…" : rows ? "Check again" : "Check"}</button>
      </div>
      {rows?.map((x) => (
        <div key={x.name} className="dns-ready-row">
          {x.live && LIVE[x.live].ok ? <CheckCircle2 size={13} className="ok-text" /> : <XCircle size={13} className="bad-text" />}
          <span className="mono">{x.name}</span>
          <span className="faint">{x.live ? LIVE[x.live].text : x.error}</span>
        </div>
      ))}
    </div>
  );
}
