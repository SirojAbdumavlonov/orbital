import { useState } from "react";
import { AiSettings, api, asApiError } from "../lib/api";

type Provider = AiSettings["provider"];
export const AI_NAMES: Record<Provider, string> = { claude: "Claude", openai: "OpenAI", local: "Your own model" };
const WHERE = {
  claude: "Make one in the Claude Console (platform.claude.com) under API keys. It starts with sk-ant-api.",
  openai: "Make one at platform.openai.com under API keys. It starts with sk-.",
};
const PROGRAMS = [
  { name: "Ollama", address: "http://127.0.0.1:11434" },
  { name: "LM Studio", address: "http://127.0.0.1:1234" },
];

/** Choose who explains: a provider with its API key, or a model on this computer. Checked before it's saved. */
export function AiSetup({ onSaved, onCancel }: { onSaved: (s: AiSettings) => void; onCancel?: () => void }) {
  const [provider, setProvider] = useState<Provider>("claude");
  const [key, setKey] = useState("");
  const [address, setAddress] = useState(PROGRAMS[0].address);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const local = provider === "local";
  const ready = (local ? address : key).trim();

  async function save() {
    if (!ready || busy) return;
    setBusy(true);
    setError(null);
    try {
      onSaved(provider === "local" ? await api.saveLocalAi(ready, null) : await api.saveAiKey(provider, ready, null));
    } catch (e) {
      setError(asApiError(e).message);
      setBusy(false);
    }
  }

  return (
    <form className="ai-setup" onSubmit={(e) => { e.preventDefault(); void save(); }}>
      <div className="field">
        <span>Provider</span>
        <div className="segmented">
          {(["claude", "openai", "local"] as Provider[]).map((p) => (
            <button key={p} type="button" className={provider === p ? "on" : ""} aria-pressed={provider === p} onClick={() => { setProvider(p); setError(null); }}>{AI_NAMES[p]}</button>
          ))}
        </div>
      </div>
      {local
        ? <p>A model that runs on this computer explains it: free, without a key, and nothing leaves this computer. Smaller models know less and make more mistakes.</p>
        : <p>Explanations come from Claude or ChatGPT, with your own API key. You pay the provider directly. Orbital saves the key encrypted on this computer and sends it only to that provider.</p>}
      {local ? (
        <label className="field">
          <span>Address</span>
          <input className="input mono" autoComplete="off" spellCheck={false} value={address} onChange={(e) => { setAddress(e.target.value); setError(null); }} />
          <span className="chips">
            {PROGRAMS.map((p) => <button key={p.name} type="button" className={`chip ${address === p.address ? "on" : ""}`} onClick={() => { setAddress(p.address); setError(null); }}>{p.name}</button>)}
          </span>
          <span className="hint">Start the program first. Anything with an OpenAI-style address works, also on another computer in your network.</span>
        </label>
      ) : (
        <label className="field">
          <span>API key</span>
          <input className="input mono" type="password" autoFocus autoComplete="off" value={key} onChange={(e) => { setKey(e.target.value); setError(null); }} />
          <span className="hint">{WHERE[provider]} Checking it is free.</span>
        </label>
      )}
      {error && <div className="alert" role="alert">{error}</div>}
      <div className="ai-setup-foot">
        {onCancel && <button type="button" className="btn" onClick={onCancel}>Cancel</button>}
        <button className="btn primary" disabled={!ready || busy}>{busy ? "Checking…" : "Check and save"}</button>
      </div>
    </form>
  );
}
