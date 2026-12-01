import { useState } from "react";
import { AiProvider, AiSettings, api, asApiError } from "../lib/api";

export const AI_NAMES: Record<AiProvider, string> = { claude: "Claude", openai: "OpenAI" };
const WHERE: Record<AiProvider, string> = {
  claude: "Make one in the Claude Console (platform.claude.com) under API keys. It starts with sk-ant-api.",
  openai: "Make one at platform.openai.com under API keys. It starts with sk-.",
};

/** Choose a provider and paste its API key; the key is checked before it's saved. */
export function AiSetup({ onSaved, onCancel }: { onSaved: (s: AiSettings) => void; onCancel?: () => void }) {
  const [provider, setProvider] = useState<AiProvider>("claude");
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function save() {
    if (!key.trim() || busy) return;
    setBusy(true);
    setError(null);
    try {
      onSaved(await api.saveAiKey(provider, key.trim(), null));
    } catch (e) {
      setError(asApiError(e).message);
      setBusy(false);
    }
  }

  return (
    <form className="ai-setup" onSubmit={(e) => { e.preventDefault(); void save(); }}>
      <p>Explanations come from Claude or ChatGPT, with your own API key. You pay the provider directly. Orbital saves the key encrypted on this computer and sends it only to that provider.</p>
      <div className="field">
        <span>Provider</span>
        <div className="segmented">
          {(["claude", "openai"] as AiProvider[]).map((p) => (
            <button key={p} type="button" className={provider === p ? "on" : ""} aria-pressed={provider === p} onClick={() => { setProvider(p); setError(null); }}>{AI_NAMES[p]}</button>
          ))}
        </div>
      </div>
      <label className="field">
        <span>API key</span>
        <input className="input mono" type="password" autoFocus autoComplete="off" value={key} onChange={(e) => { setKey(e.target.value); setError(null); }} />
        <span className="hint">{WHERE[provider]} Checking it is free.</span>
      </label>
      {error && <div className="alert" role="alert">{error}</div>}
      <div className="ai-setup-foot">
        {onCancel && <button type="button" className="btn" onClick={onCancel}>Cancel</button>}
        <button className="btn primary" disabled={!key.trim() || busy}>{busy ? "Checking…" : "Check and save"}</button>
      </div>
    </form>
  );
}
