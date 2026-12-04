import { getVersion } from "@tauri-apps/api/app";
import { FileUp, Upload } from "lucide-react";
import { useRef, useState } from "react";
import { api, asApiError, ExportChoice } from "../lib/api";
import { collectLocal, localToWrite } from "../lib/dataTransfer";
import { parseSettingsFile, useSettings } from "../lib/settings";
import { useStore } from "../store";
import { Modal } from "./ui";

const MIN_PASSWORD = 8;
const clean = (e: unknown) => (e instanceof Error ? e.message : asApiError(e).message).replace(/^Invalid input: /, "");

/** Settings → Export and import: take your setup to another computer. */
export function DataTransfer() {
  const toast = useStore((x) => x.toast);
  const profiles = useStore((x) => x.profiles);
  const [what, setWhat] = useState({ preferences: true, servers: true, snippets: true, uptime: true });
  const [password, setPassword] = useState("");
  const [asking, setAsking] = useState<{ text: string; password: string; error?: string } | null>(null);
  const [problems, setProblems] = useState<string[]>([]);
  const input = useRef<HTMLInputElement>(null);
  const short = password.length > 0 && password.length < MIN_PASSWORD;

  async function exportFile() {
    try {
      const { save } = await import("@tauri-apps/plugin-dialog");
      const path = await save({ defaultPath: "orbital-export.json", filters: [{ name: "JSON", extensions: ["json"] }] });
      if (!path) return;
      const local = collectLocal(localStorage, what.preferences, what.servers ? profiles.map((p) => p.id) : []);
      const choice: ExportChoice = { servers: what.servers, snippets: what.snippets, uptime: what.uptime };
      await api.saveText(path, await api.exportData(choice, local, password || null));
      setPassword("");
      toast({ kind: "success", title: "Export saved", body: path });
    } catch (e) {
      toast({ kind: "error", title: "Couldn't export", body: clean(e) });
    }
  }

  async function load(text: string, pass: string | null) {
    // A preferences file from earlier versions.
    if (text.includes('"orbital-settings"')) {
      const { values, skipped } = parseSettingsFile(text);
      useSettings.getState().set(values);
      toast({ kind: "success", title: "Preferences loaded", body: skipped ? `${skipped} left out: unknown to this version or out of range.` : undefined });
      return;
    }
    const r = await api.importData(text, pass);
    for (const [key, value] of localToWrite(r.local, r.ids, (k) => localStorage.getItem(k) !== null)) localStorage.setItem(key, value);
    const prefs = r.local["orbital.settings"];
    if (prefs) {
      const version = await getVersion().catch(() => "");
      useSettings.getState().set(parseSettingsFile(JSON.stringify({ kind: "orbital-settings", version, settings: JSON.parse(prefs) })).values);
    }
    await useStore.getState().loadProfiles();
    setProblems(r.problems);
    toast({
      kind: r.problems.length ? "info" : "success",
      title: "Import finished",
      body: `Added ${r.servers} servers, ${r.snippets} snippets and ${r.uptime} uptime checks${r.skipped ? `; ${r.skipped} were already here` : ""}.`,
    });
  }

  async function open(file: File | undefined) {
    if (!file) return;
    setProblems([]);
    try {
      const text = await file.text();
      if (text.includes('"orbital-backup-encrypted"')) setAsking({ text, password: "" });
      else await load(text, null);
    } catch (e) {
      toast({ kind: "error", title: "Couldn't import", body: clean(e) });
    }
  }

  async function unlock() {
    if (!asking) return;
    try {
      await load(asking.text, asking.password);
      setAsking(null);
    } catch (e) {
      setAsking({ ...asking, error: clean(e) });
    }
  }

  const box = (id: keyof typeof what, label: string, hint: string) => (
    <label className="check">
      <input type="checkbox" checked={what[id]} onChange={(e) => setWhat({ ...what, [id]: e.target.checked })} />
      <span>{label} <span className="faint">· {hint}</span></span>
    </label>
  );

  return (
    <>
      <div className="setting setting-block">
        <div className="setting-text">
          <b>Export to a file</b>
          <small>For another computer or a reinstall. Passwords, keys, passphrases and tokens are never included: type them again there. Domain accounts and alert channels are made of such tokens, so set those up again too. The activity log, recordings and trusted host keys stay here.</small>
        </div>
        <div className="transfer">
          {box("preferences", "Preferences", "this page, layout, folded groups")}
          {box("servers", "Servers", "addresses and user names, with their notes, bookmarks and favourites")}
          {box("snippets", "Snippets", "saved commands")}
          {box("uptime", "Uptime checks", "domains and addresses watched")}
          <label className="field">
            <span>Password for the file (recommended)</span>
            <input className="input" type="password" autoComplete="new-password" value={password} onChange={(e) => setPassword(e.target.value)} placeholder="Leave empty for a readable file" />
            {short && <small className="hint bad-text">At least {MIN_PASSWORD} characters.</small>}
          </label>
          <button className="btn" disabled={short || !Object.values(what).some(Boolean)} onClick={() => void exportFile()}><Upload size={13} /> Export…</button>
        </div>
      </div>
      <div className="setting setting-block">
        <div className="setting-text">
          <b>Import from a file</b>
          <small>Adds what the file has. Nothing here is removed, and servers, snippets and checks you already have are left as they are. Preferences in the file replace yours.</small>
        </div>
        <div className="transfer">
          <button className="btn" onClick={() => input.current?.click()}><FileUp size={13} /> Import…</button>
          <input ref={input} type="file" accept=".json,application/json" hidden onChange={(e) => { void open(e.target.files?.[0]); e.target.value = ""; }} />
          {problems.map((p) => <div key={p} className="notice bad-text">{p}</div>)}
        </div>
      </div>
      {asking && (
        <Modal title="This file has a password" onClose={() => setAsking(null)} footer={<><button className="btn" onClick={() => setAsking(null)}>Cancel</button><button className="btn primary" disabled={!asking.password} onClick={() => void unlock()}>Open</button></>}>
          {asking.error && <div className="alert">{asking.error}</div>}
          <input className="input" type="password" autoFocus aria-label="File password" value={asking.password} onChange={(e) => setAsking({ ...asking, password: e.target.value })} onKeyDown={(e) => e.key === "Enter" && void unlock()} />
        </Modal>
      )}
    </>
  );
}
