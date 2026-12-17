import { AlertTriangle, CheckCircle2, Stethoscope, XCircle } from "lucide-react";
import { useState } from "react";
import { api, asApiError, type Diagnosis } from "../lib/api";
import { useKept } from "../lib/kept";
import { SessionState, useStore } from "../store";

const ICON = { ok: CheckCircle2, warn: AlertTriangle, bad: XCircle };

/** One question about one website, answered in one sentence with the checks behind it. */
export function WhyDownView({ s }: { s: SessionState }) {
  const sid = s.info.id;
  const toast = useStore((x) => x.toast);
  const [address, setAddress] = useKept(`${sid}:whydown:address`, "");
  const [result, setResult] = useKept<Diagnosis | null>(`${sid}:whydown:result`, null);
  const [busy, setBusy] = useState<"check" | "fix" | null>(null);
  const [error, setError] = useState<string | null>(null);

  async function check(target: string) {
    setError(null);
    setBusy("check");
    try {
      setResult(await api.diagnoseSite(sid, target));
    } catch (e) {
      setError(asApiError(e).message.replace(/^Invalid input: /, ""));
    }
    setBusy(null);
  }

  async function fix(d: Diagnosis) {
    const f = d.fix;
    if (!f) return;
    setBusy("fix");
    try {
      if (f.kind === "service") await api.serviceAction(sid, f.name, f.action);
      else await api.containerAction(sid, f.name, f.action);
      // Give it a moment to come up before asking again.
      await new Promise((r) => setTimeout(r, 2500));
    } catch (e) {
      toast({ kind: "error", title: `Couldn't ${f.action} ${f.name}`, body: asApiError(e).message });
      setBusy(null);
      return;
    }
    await check(d.host);
  }

  return (
    <div className="page whydown-page">
      <form className="whydown-bar" onSubmit={(e) => { e.preventDefault(); if (address.trim() && !busy) void check(address); }}>
        <Stethoscope size={16} />
        <input value={address} placeholder="example.com" aria-label="Website to check" autoFocus spellCheck={false} onChange={(e) => setAddress(e.target.value)} />
        <button className="btn primary" disabled={!address.trim() || !!busy}>{busy === "check" ? "Checking…" : "Find out why"}</button>
      </form>
      {error && <div className="notice bad-text">{error}</div>}
      {!result && !error && <p className="faint">Type a website that runs on <span data-no-i18n>{s.profile.name}</span>. Orbital checks everything between a visitor and the app, and tells you where it stops. Nothing is changed.</p>}
      {result && (
        <>
          <div className={`whydown-answer ${result.up ? "up" : "down"}`}>
            {result.up ? <CheckCircle2 size={20} /> : <XCircle size={20} />}
            <span>{result.answer}</span>
            {result.fix && <button className="btn primary" disabled={!!busy} onClick={() => void fix(result)}>{busy === "fix" ? "Working…" : result.fix.label}</button>}
          </div>
          <ul className="whydown-steps">{result.steps.map((step, i) => {
            const Icon = ICON[step.state];
            return (
              <li key={i} className={step.state}>
                <Icon size={15} />
                <span className="whydown-title">{step.title}</span>
                <span className="faint">{step.detail}</span>
              </li>
            );
          })}</ul>
        </>
      )}
    </div>
  );
}
