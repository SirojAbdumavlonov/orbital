import { CheckCircle2, CircleDashed, RefreshCw, XCircle } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { api, asApiError, DnsCheck, DnsType } from "../lib/api";
import { cacheLeft, readiness, staleAnswer } from "../lib/dnsReady";
import { isSsh, useStore } from "../store";
import { Rows } from "./ui";

/** Public addresses of the connected SSH servers, for "point this name at my server". */
export function useServerAddresses() {
  const sessions = useStore((x) => x.sessions);
  const [out, setOut] = useState<{ label: string; address: string }[]>([]);
  const ids = Object.values(sessions).filter((s) => isSsh(s)).map((s) => s.info.id).join();
  useEffect(() => {
    let live = true;
    const list = Object.values(useStore.getState().sessions).filter((s) => isSsh(s));
    Promise.all(list.map((s) => api.serverPublicAddresses(s.info.id).then((a) => a.map((address) => ({ label: s.profile.name, address }))).catch(() => [])))
      .then((r) => live && setOut(r.flat()));
    return () => { live = false; };
  }, [ids]);
  return out;
}

const POLL_SECS = 10;
const POLL_FOR_MIN = 15;

/** What each resolver answers, checked again every 10 s until it matches (for up to 15 min). */
export function CheckPanel({ name, type, expected, keepChecking, note, onResult }: { name: string; type: DnsType; expected: string[]; keepChecking: boolean; note?: string; onResult?: (verified: boolean) => void }) {
  const [check, setCheck] = useState<DnsCheck | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [tries, setTries] = useState(0);
  const [polling, setPolling] = useState(keepChecking);
  const [next, setNext] = useState(0);
  const [running, setRunning] = useState(true);
  const started = useRef(Date.now());
  const run = async () => {
    setRunning(true);
    try {
      const c = await api.dnsCheck(name, type, expected);
      setCheck(c);
      setError(null);
      // Enough to go on (New website, certificates): it points here and nothing says otherwise,
      // even if a resolver hasn't caught up yet. The panel keeps checking until all agree.
      onResult?.(c.verified || readiness(c).state === "here");
      if (c.verified) setPolling(false);
    } catch (e) {
      setError(asApiError(e).message);
      setPolling(false);
    } finally {
      setTries((n) => n + 1);
      setNext(POLL_SECS);
      setRunning(false);
    }
  };
  useEffect(() => { run(); }, []);
  useEffect(() => {
    if (!polling) return;
    const t = setInterval(() => {
      if (Date.now() - started.current > POLL_FOR_MIN * 60_000) {
        setPolling(false);
        return;
      }
      setNext((n) => {
        if (n <= 1) { run(); return POLL_SECS; }
        return n - 1;
      });
    }, 1000);
    return () => clearInterval(t);
  }, [polling]);

  const want = expected.length ? expected.join(", ") : "any answer";
  // Every resolver that answered says the name doesn't exist at all.
  const missing = !!check && check.answers.some((a) => !a.error) && check.answers.every((a) => a.error || a.status === "NXDOMAIN");
  const stale = check ? staleAnswer(check) : null;
  const partly = !!check && !check.verified && expected.length > 0 && readiness(check).state === "here";
  const title = check?.verified
    ? expected.length ? "Live: every resolver answers correctly" : "Resolves: every resolver answers"
    : partly ? "Points here; not every resolver sees it yet"
    : running && !polling ? "Checking…"
    : polling ? "Waiting for DNS…"
    : error ? "Couldn't check"
    : missing ? "This name doesn't exist in DNS yet"
    : "Not live yet";
  return (
    <div className={`dns-check ${check?.verified ? "ok" : ""}`}>
      <div className="dns-check-head">
        {check?.verified ? <CheckCircle2 size={16} className="ok-text" /> : polling || running ? <CircleDashed size={16} className="spin muted" /> : <XCircle size={16} className="bad-text" />}
        <div className="grow">
          <b>{title}</b>
          <small className="mono">{type} {name} → {want}</small>
        </div>
        {!check?.verified && (polling
          ? <span className="faint">checked {tries}× · next in {next}s</span>
          : <button className="btn" disabled={running} onClick={() => { started.current = Date.now(); setPolling(keepChecking || expected.length > 0); run(); }}><RefreshCw size={13} className={running ? "spin" : ""} /> {running ? "Checking…" : "Check again"}</button>)}
      </div>
      {note && <p className="footnote">{note}</p>}
      {error && <div className="notice bad-text">{error}</div>}
      {check && (
        <table className="table dns-answers">
          <Rows>
            {check.answers.map((a) => (
              <tr key={a.resolver}>
                <td className="nowrap">{a.ok ? <CheckCircle2 size={13} className="ok-text" /> : <CircleDashed size={13} className="faint" />} {a.resolver}</td>
                <td className="mono">{a.error ? <span className="bad-text">{a.error}</span> : a.values.length ? a.values.join("\n") : <span className="faint">{a.status === "NXDOMAIN" ? "no such name yet" : `no ${type} record`}</span>}</td>
              </tr>
            ))}
          </Rows>
        </table>
      )}
      {!check?.verified && check && !running && (
        <p className="footnote">
          {stale
            ? <>Resolvers still give the old address <span className="mono">{stale.old.join(", ")}</span> from their cache{stale.secs != null ? <>, and keep it for {cacheLeft(stale.secs)} more</> : ""}. That's how long the record's TTL told them to; after that they ask again and get the new one. If the old address is still there after that, the record itself wasn't changed: check it at your DNS provider.</>
            : missing
            ? "Neither resolver knows this name. For a domain itself, check that it is registered and that its nameservers are set at the registrar (that can take a few hours). For a name under it, add the record at your DNS provider."
            : "New records usually appear within a minute or two. If the name existed before, resolvers keep the old answer until its TTL runs out."}
          {!stale && !missing && !polling && tries > 1 && " Still nothing after 15 minutes? Check that the domain's nameservers point at your DNS provider."}
        </p>
      )}
    </div>
  );
}
