import { ShortcutEditor } from "../components/ShortcutEditor";
import { LANGUAGES, savedLanguage } from "../i18n";
import { DataTransfer } from "../components/DataTransfer";
import { ClosedAlerts } from "../components/ClosedAlerts";
import { TERM_TEXT, TERM_THEME_NAMES, themeLabel } from "../lib/termThemes";
import { Download, Lock, Monitor, Moon, RefreshCw, RotateCcw, Search, Sun, X } from "lucide-react";
import { isMac, isWindows, KEYS } from "../lib/platform";
import { LOCK_CHOICES, lockChoiceText } from "../lib/appLock";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { AI_NAMES, AiSetup } from "../components/AiSetup";
import { AiSettings, api, asApiError } from "../lib/api";
import { settingMatches, useSettingsSearch } from "../lib/settingsSearch";
import { ColorGrid } from "../components/ColorGrid";
import { confirm, Modal } from "../components/ui";
import { NotifyChannels } from "../components/NotifyChannels";
import { SharedCredentials } from "../components/SharedCredentials";
import { AgentConnect } from "../components/AgentAccess";
import { AGENTS, useAgentAccess } from "../lib/agentAccess";
import { HighlightRules } from "../components/HighlightRules";
import { ACCENTS, codeFont, DEFAULT_THRESHOLDS, ThemePref, useResolvedTheme, useSettings } from "../lib/settings";
import { bytes } from "../lib/format";
import { useUpdates } from "../lib/updates";
import { useStore, useStoreKeys } from "../store";
import { STATS_WHAT, useStats } from "../lib/stats";
import { currentRelease } from "../lib/whatsNew";
import { RELEASES, showWhatsNew } from "../components/WhatsNew";

function Row({ title, hint, children }: { title: string; hint?: string; children: React.ReactNode }) {
  return (
    <div className="setting">
      <div className="setting-text">
        <b>{title}</b>
        {hint && <small>{hint}</small>}
      </div>
      <div className="setting-control">{children}</div>
    </div>
  );
}

function Stepper({ value, min, max, onChange, unit, show }: { value: number; min: number; max: number; onChange: (v: number) => void; unit: string; show?: (v: number) => string }) {
  return (
    <div className="stepper">
      <button className="btn" aria-label="Smaller" disabled={value <= min} onClick={() => onChange(value - 1)}>−</button>
      <span className="mono">{show ? show(value) : `${value} ${unit}`}</span>
      <button className="btn" aria-label="Larger" disabled={value >= max} onClick={() => onChange(value + 1)}>+</button>
    </div>
  );
}

/** Release notes are a CHANGELOG section: "### Heading" lines and "- item" bullets. Shown as text, never as HTML. */
function Notes({ text }: { text: string }) {
  const plain = (s: string) => s.replace(/\*\*(.+?)\*\*/g, "$1").replace(/`([^`]+)`/g, "$1");
  return (
    <div className="update-notes-body">
      {text.split("\n").map((l, i) => {
        const h = /^#{1,6}\s+(.*)/.exec(l);
        if (h) return <b key={i}>{plain(h[1])}</b>;
        const li = /^\s*[-*]\s+(.*)/.exec(l);
        if (li) return <div key={i} className="note-item">{plain(li[1])}</div>;
        return l.trim() ? <p key={i}>{plain(l)}</p> : null;
      })}
    </div>
  );
}

/** The current version, and a new one when there is one: check, download, restart. */
function UpdateRow({ version }: { version: string }) {
  const u = useUpdates();
  const pct = u.total ? Math.min(100, Math.round((u.got / u.total) * 100)) : null;
  const when = u.checkedAt ? new Date(u.checkedAt).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" }) : null;
  const hint = {
    idle: "Updates are downloaded from Orbital's releases and checked against Orbital's signing key before they are installed.",
    checking: "Looking for a new version…",
    upToDate: `You have the latest version${when ? ` (checked at ${when})` : ""}.`,
    available: `Orbital ${u.version} is available. It is downloaded now and used the next time Orbital starts.`,
    downloading: `Downloading Orbital ${u.version}… ${pct !== null ? `${pct}%` : bytes(u.got)}`,
    ready: `Orbital ${u.version} is installed. Restart to use it; open connections and terminals are closed.`,
    error: `Couldn't check for updates: ${u.error ?? "unknown error"}`,
  }[u.status];
  return (
    <>
      <div className="setting">
        <div className="setting-text">
          <b>Orbital {version}</b>
          <small>{hint}</small>
          {currentRelease(RELEASES, version) && <button className="wn-link" style={{ marginTop: 4 }} onClick={() => showWhatsNew(currentRelease(RELEASES, version))}>What's new in this version</button>}
          {u.status === "downloading" && <div className="progress"><span style={pct === null ? { width: "30%" } : { transform: `scaleX(${pct / 100})` }} className={pct === null ? "indeterminate" : ""} /></div>}
        </div>
        <div className="setting-control">
          {u.status === "available" && <button className="btn primary" onClick={() => u.install()}><Download size={13} /> Update to {u.version}</button>}
          {u.status === "ready" && <button className="btn primary" onClick={() => u.restart()}><RefreshCw size={13} /> Restart now</button>}
          {!["available", "ready", "downloading"].includes(u.status) && (
            <button className="btn" disabled={u.status === "checking"} onClick={() => u.check()}>{u.status === "checking" ? "Checking…" : "Check for updates"}</button>
          )}
        </div>
      </div>
      {u.notes && (u.status === "available" || u.status === "ready") && (
        <div className="setting update-notes"><div className="setting-text"><b>What's new in {u.version}</b><Notes text={u.notes} /></div></div>
      )}
    </>
  );
}

/** Preferences for the app itself (this computer), not for any server. */
export function SettingsView() {
  const ag = useAgentAccess();
  const st = useSettings();
  const stats = useStats((x) => x.state);
  const resolved = useResolvedTheme();
  const { toast, setGlobalView } = useStoreKeys("toast", "setGlobalView");
  const [pickAccent, setPickAccent] = useState(false);
  const [version, setVersion] = useState("1.0.0");
  const [lockAvailable, setLockAvailable] = useState(false);
  useEffect(() => { api.presenceStatus().then((p) => setLockAvailable(p.available)).catch(() => {}); }, []);
  const { q, set: setQ } = useSettingsSearch();
  const list = useRef<HTMLDivElement>(null);
  const [none, setNone] = useState(false);
  // One section at a time (the list on the left); a search looks through all of them.
  const [section, setSection] = useState(() => {
    try { return localStorage.getItem("orbital.settingsSection") ?? "Appearance"; } catch { return "Appearance"; }
  });
  const [sections, setSections] = useState<string[]>([]);
  const pick = (name: string) => {
    setSection(name);
    setQ("");
    try { localStorage.setItem("orbital.settingsSection", name); } catch { /* this run only */ }
    list.current?.closest(".scroll")?.scrollTo({ top: 0 });
  };
  // Filters the rows that are really on the page, so every setting is covered,
  // then hides headings with nothing under them. Runs after every render: rows come and go.
  useLayoutEffect(() => {
    const names = [...(list.current?.querySelectorAll<HTMLElement>(":scope > .settings-title") ?? [])].map((h) => h.dataset.en ?? h.textContent ?? "");
    if (names.join("|") !== sections.join("|")) setSections(names);
    const shown = names.includes(section) ? section : names[0];
    let heading: HTMLElement | null = null;
    let under = 0;
    let found = 0;
    const endSection = () => { if (heading) heading.hidden = under === 0; };
    for (const el of list.current?.children ?? []) {
      if (!(el instanceof HTMLElement)) continue;
      if (el.classList.contains("settings-title")) {
        endSection();
        heading = el;
        under = 0;
      } else if (el.classList.contains("setting")) {
        const title = heading?.dataset.en ?? heading?.textContent ?? "";
        // The English of translated words too, so a search finds a row in either language.
        const english = [...el.querySelectorAll<HTMLElement>("[data-en]")].map((x) => x.dataset.en).join(" ");
        const show = q ? settingMatches(q, title, `${el.textContent ?? ""} ${english}`) : title === shown;
        el.hidden = !show;
        if (show) { under++; found++; }
      }
    }
    endSection();
    setNone(found === 0);
  });
  useEffect(() => {
    import("@tauri-apps/api/app").then((m) => m.getVersion()).then(setVersion).catch(() => {});
  }, []);

  const [ai, setAi] = useState<AiSettings | null>(null);
  const [aiSetup, setAiSetup] = useState(false);
  const [models, setModels] = useState<{ id: string; name: string }[] | null>(null);
  useEffect(() => { api.aiSettings().then(setAi).catch(() => {}); }, []);
  const aiFailed = (e: unknown) => toast({ kind: "error", title: "AI explanations", body: asApiError(e).message });
  async function loadModels() {
    try { setModels(await api.aiModels()); } catch (e) { aiFailed(e); }
  }
  async function pickModel(model: string) {
    try { setAi(await api.setAiModel(model)); } catch (e) { aiFailed(e); }
  }
  async function removeAi() {
    if (!(await confirm({ title: ai?.provider === "local" ? "Stop using your own model?" : "Remove the AI key?", body: ai?.provider === "local" ? "Ask AI will offer to set it up again. The model itself stays on your computer." : "It's deleted from this computer. Ask AI will offer to set it up again. To stop the key working anywhere, delete it at the provider too.", confirmLabel: ai?.provider === "local" ? "Stop using it" : "Remove key", danger: true }))) return;
    try {
      await api.removeAiKey();
      setAi(null);
      setModels(null);
    } catch (e) { aiFailed(e); }
  }

  async function forgetTabs() {
    const ok = await confirm({ title: "Forget remembered tabs?", body: "Each server opens with its default tabs next time you connect.", confirmLabel: "Forget tabs" });
    if (!ok) return;
    try {
      Object.keys(localStorage).filter((k) => k.startsWith("orbital.toolTabs.")).forEach((k) => localStorage.removeItem(k));
    } catch { /* nothing stored */ }
    toast({ kind: "success", title: "Remembered tabs cleared" });
  }

  const themes: [ThemePref, string, typeof Sun][] = [["system", isMac ? "Match macOS" : "Match system", Monitor], ["light", "Light", Sun], ["dark", "Dark", Moon]];
  return (
    <div className="view">
      <div className="scroll settings-page">
        <nav className="settings-nav" aria-label="Settings sections">
          {sections.map((name) => (
            <button key={name} className={!q && (section === name || (!sections.includes(section) && name === sections[0])) ? "on" : ""} aria-current={!q && section === name ? "page" : undefined} onClick={() => pick(name)}>{name}</button>
          ))}
        </nav>
        <div className="settings-main">
        <div className="settings-search">
          <div className="search">
            <Search size={14} />
            <input className="input" aria-label="Search settings" placeholder="Search settings" value={q} onChange={(e) => setQ(e.target.value)} onKeyDown={(e) => { if (e.key === "Escape" && q) { e.stopPropagation(); setQ(""); } }} />
            {q && <button className="icon-btn" aria-label="Clear the search" title="Show all settings" onClick={() => setQ("")}><X size={13} /></button>}
          </div>
        </div>
        {none && <div className="empty" style={{ flex: "none" }}><div><p>No setting matches “{q}”.</p><button className="btn" onClick={() => setQ("")}>Show all settings</button></div></div>}
        <div className="settings" ref={list}>
          <h3 className="settings-title">Appearance</h3>
          <Row title="Language" hint="Takes effect when Orbital restarts. Messages from your servers stay as the server wrote them.">
            <LanguagePicker />
          </Row>
          <Row title="Theme" hint={isMac ? "Match macOS follows System Settings, including automatic dark mode at night." : "Follows the light or dark mode set in Windows."}>
            <div className="segmented">
              {themes.map(([id, label, Icon]) => (
                <button key={id} className={st.theme === id ? "on" : ""} onClick={() => st.set({ theme: id })}><Icon size={12} /> {label}</button>
              ))}
            </div>
          </Row>
          <Row title="Interface style" hint="Mono is black, white and grey, in your computer's own font, with colour only where something needs you. Orbital is the earlier look: slate and amber.">
            <div className="segmented">
              {([["mono", "Mono"], ["orbital", "Orbital"]] as const).map(([id, label]) => (
                <button key={id} className={st.look === id ? "on" : ""} onClick={() => st.set({ look: id })}>{label}</button>
              ))}
            </div>
          </Row>
          <Row title="Dark style" hint="Colours of the dark theme. Midnight, Graphite and Nord are on trial: tell us in Feedback which you'd keep.">
            <div className="segmented">
              {([["orbital", "Orbital"], ["midnight", "Midnight"], ["graphite", "Graphite"], ["nord", "Nord"]] as const).map(([id, label]) => (
                <button key={id} disabled={st.look === "mono"} title={st.look === "mono" ? "Mono has its own dark colours" : undefined} className={st.darkStyle === id ? "on" : ""} onClick={() => st.set({ darkStyle: id })}>{label}</button>
              ))}
            </div>
          </Row>
          <Row title="Density" hint="Compact puts more rows, tabs and buttons on screen; comfortable gives them more room.">
            <div className="segmented">
              <button className={st.density !== "compact" ? "on" : ""} onClick={() => st.set({ density: "comfortable" })}>Comfortable</button>
              <button className={st.density === "compact" ? "on" : ""} onClick={() => st.set({ density: "compact" })}>Compact</button>
            </div>
          </Row>
          <Row title="Interface size" hint={`Everything in Orbital's window. Or ${KEYS.zoomIn} and ${KEYS.zoomOut} anywhere outside a terminal or the editor; ${KEYS.zoomReset} goes back to 100 %.`}>
            <Stepper value={Math.round(st.uiZoom * 10)} min={7} max={16} unit="%" show={(v) => `${v * 10} %`} onChange={(v) => st.set({ uiZoom: v / 10 })} />
          </Row>
          <Row title="Motion" hint="Sliding tabs, fading pages and dialogs. Match system follows the Reduce motion setting of your computer; Reduce keeps them to a minimum.">
            <div className="segmented">
              {([["system", "Match system"], ["reduce", "Reduce"], ["full", "Full"]] as const).map(([id, label]) => (
                <button key={id} className={st.motion === id ? "on" : ""} onClick={() => st.set({ motion: id })}>{label}</button>
              ))}
            </div>
          </Row>
          <Row title="Addresses in the sidebar" hint="Each server's user@host under its name. Off fits more servers in the list; the address still shows when you point at one.">
            <input type="checkbox" className="switch" checked={st.sidebarAddresses} onChange={(e) => st.set({ sidebarAddresses: e.target.checked })} />
          </Row>
          <Row title="Clock" hint="How times are written across Orbital: activity, charts, jobs and logs Orbital formats itself. Server output (journal, ps) keeps the server's own format.">
            <div className="segmented">
              {([["system", "Match system"], ["12", "12-hour"], ["24", "24-hour"]] as const).map(([id, label]) => (
                <button key={id} className={st.clock === id ? "on" : ""} onClick={() => st.set({ clock: id })}>{label}</button>
              ))}
            </div>
          </Row>
          <Row title="Interface font" hint={`IBM Plex Sans comes with Orbital; System uses ${isMac ? "San Francisco, like other Mac apps" : isWindows ? "Segoe UI, like other Windows apps" : "your desktop's font"}.`}>
            <div className="segmented">
              <button disabled={st.look === "mono"} title={st.look === "mono" ? "Mono uses your system's font" : undefined} className={st.uiFont !== "system" && st.look !== "mono" ? "on" : ""} style={{ fontFamily: '"IBM Plex Sans"' }} onClick={() => st.set({ uiFont: "plex" })}>IBM Plex Sans</button>
              <button className={st.uiFont === "system" || st.look === "mono" ? "on" : ""} style={{ fontFamily: "-apple-system, BlinkMacSystemFont, 'Segoe UI', system-ui, sans-serif" }} onClick={() => st.set({ uiFont: "system" })}>System</button>
            </div>
          </Row>
          <Row title="Code font" hint="For terminals, the editor, paths and commands. JetBrains Mono comes with Orbital; System uses your computer's monospace font.">
            <div className="segmented">
              <button className={st.codeFont !== "system" ? "on" : ""} style={{ fontFamily: codeFont("jetbrains") }} onClick={() => st.set({ codeFont: "jetbrains" })}>JetBrains Mono</button>
              <button className={st.codeFont === "system" ? "on" : ""} style={{ fontFamily: codeFont("system") }} onClick={() => st.set({ codeFont: "system" })}>System</button>
            </div>
          </Row>
          <Row title="Accent colour" hint="The one highlight colour: primary buttons, the selected row, live charts and running jobs.">
            <div className="accent-swatches" role="radiogroup" aria-label="Accent colour">
              {(st.look === "mono" ? [{ id: ACCENTS[0].id, name: "None", dark: "#efefef", light: "#1a1a1a" }, ...ACCENTS.slice(1)] : ACCENTS).map((a) => (
                <button key={a.id} role="radio" aria-checked={st.accent === a.id} aria-label={a.name} title={a.name} className={`swatch ${st.accent === a.id ? "on" : ""}`} style={{ background: resolved === "light" ? a.light : a.dark }} onClick={() => st.set({ accent: a.id })} />
              ))}
              {st.accent === "custom" && (
                <button role="radio" aria-checked aria-label={`Custom ${st.accentCustom}`} title={`Custom ${st.accentCustom}`} className="swatch on" style={{ background: st.accentCustom }} />
              )}
              <button className="btn small" onClick={() => setPickAccent(true)} title="All 256 colours">More…</button>
            </div>
          </Row>

          <h3 className="settings-title">Editor</h3>
          <Row title="Font size" hint={`Or ${KEYS.zoomIn} and ${KEYS.zoomOut} in the editor; ${KEYS.zoomReset} goes back to 13 pt.`}><Stepper value={st.editorFontSize} min={8} max={32} unit="pt" onChange={(v) => st.set({ editorFontSize: v })} /></Row>
          <Row title="Wrap long lines" hint="Long lines continue on the next line instead of scrolling sideways.">
            <input type="checkbox" className="switch" checked={st.editorWordWrap} onChange={(e) => st.set({ editorWordWrap: e.target.checked })} />
          </Row>
          <Row title="Minimap" hint="A small overview of the whole file on the right.">
            <input type="checkbox" className="switch" checked={st.editorMinimap} onChange={(e) => st.set({ editorMinimap: e.target.checked })} />
          </Row>
          <Row title="Tab width" hint="How many spaces a tab character takes up, for files that don't set their own.">
            <div className="segmented">
              {[2, 4, 8].map((n) => <button key={n} className={st.editorTabSize === n ? "on" : ""} onClick={() => st.set({ editorTabSize: n })}>{n}</button>)}
            </div>
          </Row>
          <Row title="Show spaces and tabs" hint="Faint dots for spaces and arrows for tabs, which matter in YAML and Makefiles. Edges shows them where they're easy to miss: at the start and end of lines and in runs.">
            <div className="segmented">
              {([["none", "Never"], ["boundary", "Edges"], ["trailing", "Line ends"], ["all", "Always"]] as const).map(([id, label]) => (
                <button key={id} className={st.editorWhitespace === id ? "on" : ""} onClick={() => st.set({ editorWhitespace: id })}>{label}</button>
              ))}
            </div>
          </Row>

          <h3 className="settings-title">Terminal</h3>
          <Row title="Terminal theme" hint="The terminal's background and colours. Orbital follows the app's light or dark theme.">
            <select className="input" style={{ width: 170 }} value={st.terminalTheme} onChange={(e) => st.set({ terminalTheme: e.target.value as typeof st.terminalTheme })} aria-label="Terminal theme">
              {TERM_THEME_NAMES.map((n) => <option key={n} value={n}>{themeLabel(n)}</option>)}
            </select>
          </Row>
          <Row title="Text colour" hint="The colour of ordinary terminal text on a dark background. Programs' own colours stay.">
            <select className="input" style={{ width: 170 }} value={st.terminalText} onChange={(e) => st.set({ terminalText: e.target.value as typeof st.terminalText })} aria-label="Text colour">
              {TERM_TEXT.map((t) => <option key={t.id} value={t.id}>{t.label}</option>)}
            </select>
          </Row>
          <Row title="Terminal background" hint="In a dark app, the app's own background (Midnight stays midnight) or the terminal theme's.">
            <select className="input" style={{ width: 170 }} value={st.terminalBackground} onChange={(e) => st.set({ terminalBackground: e.target.value as typeof st.terminalBackground })} aria-label="Terminal background">
              <option value="app">Same as the app</option>
              <option value="theme">The theme's own</option>
            </select>
          </Row>
          <Row title="Colour the command you type" hint="Commands, options and arguments get the terminal theme's colours. Only on screen; shells that colour their own line are left alone.">
            <input type="checkbox" className="switch" checked={st.terminalHighlight} onChange={(e) => st.set({ terminalHighlight: e.target.checked })} />
          </Row>
          <Row title="Colour what commands print" hint="Errors and failures, warnings, IP addresses, links and times in a command's output get colours from the terminal theme. Only on screen: the text, copying and recordings are unchanged. Programs that colour their own output keep their colours, and full-screen programs like vim are left alone.">
            <input type="checkbox" className="switch" checked={st.terminalOutputColours} onChange={(e) => st.set({ terminalOutputColours: e.target.checked })} />
          </Row>
          <div className="setting setting-block">
            <div className="setting-text">
              <b>Your own highlight words</b>
              <small>Words to colour in command output, like "OOM killed" as an error or "deployed" as done. Plain words, separated by commas, any case. They win over the built-in colours, need "Colour what commands print" on, and can be exported to share with a team.</small>
            </div>
            <HighlightRules />
          </div>
          <Row title="Record every new terminal" hint="Off unless you turn it on; each terminal also has its own record button. Saves what a terminal shows (never what you type) to a recording on this computer, to replay later under Terminal recordings. Passwords you type aren't shown by the server, so they aren't recorded; anything a command prints is.">
            <input type="checkbox" className="switch" checked={st.recordTerminals} onChange={(e) => st.set({ recordTerminals: e.target.checked })} />
          </Row>
          <Row title="Hide secrets in recordings" hint="While recording, passwords, tokens, keys and private key blocks that show on screen are saved as [hidden]. It catches the usual shapes (password=…, tokens, Authorization headers, cloud keys, logins in addresses), not everything: a secret in an unusual form can still be recorded.">
            <input type="checkbox" className="switch" checked={st.hideSecretsInRecordings} onChange={(e) => st.set({ hideSecretsInRecordings: e.target.checked })} />
          </Row>
          <Row title="Open as root when sudo is set up" hint="New terminals start a root shell (sudo -i) on servers whose settings allow sudo, typing a saved sudo password for you. The other kind is one click away in the Terminal tab.">
            <input type="checkbox" className="switch" checked={st.terminalAsRoot} onChange={(e) => st.set({ terminalAsRoot: e.target.checked })} />
          </Row>
          <Row title="Font size" hint={`Or ${KEYS.zoomIn} and ${KEYS.zoomOut} in a terminal; ${KEYS.zoomReset} goes back to 13 pt.`}><Stepper value={st.terminalFontSize} min={8} max={32} unit="pt" onChange={(v) => st.set({ terminalFontSize: v })} /></Row>
          <Row title="Cursor" hint="The shape of the terminal's cursor.">
            <div className="segmented">
              {([["block", "Block"], ["bar", "Bar"], ["underline", "Underline"]] as const).map(([id, label]) => (
                <button key={id} className={st.terminalCursor === id ? "on" : ""} onClick={() => st.set({ terminalCursor: id })}>{label}</button>
              ))}
            </div>
          </Row>
          <Row title="Blinking cursor">
            <input type="checkbox" className="switch" checked={st.terminalCursorBlink} onChange={(e) => st.set({ terminalCursorBlink: e.target.checked })} />
          </Row>
          <Row title="Scrollback" hint="How many lines of earlier output each terminal keeps to scroll back to. More uses more memory per terminal.">
            <div className="segmented">
              {[1000, 5000, 10000, 50000].map((n) => <button key={n} className={st.terminalScrollback === n ? "on" : ""} onClick={() => st.set({ terminalScrollback: n })}>{n.toLocaleString()}</button>)}
            </div>
          </Row>
          <Row title="Copy on select" hint="Selecting text in a terminal copies it at once, as in many Linux terminals. Paste with ⌘V / Ctrl+Shift+V as usual.">
            <input type="checkbox" className="switch" checked={st.terminalCopyOnSelect} onChange={(e) => st.set({ terminalCopyOnSelect: e.target.checked })} />
          </Row>
          <Row title="Keep finished jobs" hint="How long the Jobs list in the sidebar remembers what ran, across restarts. Only names and outcomes are kept, not command output.">
            <div className="segmented">
              {[1, 3, 7].map((n) => <button key={n} className={st.jobDays === n ? "on" : ""} onClick={() => st.set({ jobDays: n })}>{n} {n === 1 ? "day" : "days"}</button>)}
            </div>
          </Row>
          <Row title="Ask before closing with open terminals" hint="Quitting Orbital, or closing a window that doesn't stay open in the background, ends its terminals and whatever runs in them. Orbital asks first; terminals in tmux keep running and aren't counted.">
            <input type="checkbox" className="switch" checked={st.confirmClose} onChange={(e) => st.set({ confirmClose: e.target.checked })} />
          </Row>
          <Row title="Ask before closing a tab" hint="Closing a tool tab (Docker, Nginx, …) asks first. Closing a terminal tab always asks while “Ask before closing with open terminals” is on, unless the terminal runs in tmux.">
            <input type="checkbox" className="switch" checked={st.confirmTabClose} onChange={(e) => st.set({ confirmTabClose: e.target.checked })} />
          </Row>
          <Row title="Open terminals in tmux" hint="New terminals run inside tmux (sessions orbital-1, orbital-2, …), so a long command keeps going when the connection drops, and opening a terminal again picks the session up. Needs tmux on the server; without it you get a normal shell.">
            <input type="checkbox" className="switch" checked={st.terminalTmux} onChange={(e) => st.set({ terminalTmux: e.target.checked })} />
          </Row>
          <Row title="Say when a long command finishes" hint="When a command ran at least this long and its terminal isn't in view, a message says it's done, how long it took and, if the shell reports it, whether it failed. Only the program's name is shown, never its arguments.">
            <div className="segmented">
              {([[0, "Never"], [10, "10 s"], [30, "30 s"], [60, "1 min"], [300, "5 min"]] as const).map(([n, label]) => (
                <button key={n} className={st.terminalAlertSecs === n ? "on" : ""} onClick={() => st.set({ terminalAlertSecs: n })}>{label}</button>
              ))}
            </div>
          </Row>
          <Row title="Say when an AI session needs you" hint="A message when Claude Code, Codex or another AI program in the AI sessions tab has finished, or is waiting for your answer, and you aren't looking at it. Works while Orbital is running and connected to that server.">
            <input type="checkbox" className="switch" checked={st.aiSessionNotices} onChange={(e) => st.set({ aiSessionNotices: e.target.checked })} />
          </Row>
          <Row title="Show typing at once" hint="What you type at a shell prompt appears immediately, without waiting for the server, so a distant server feels like a local one. The server's own echo then confirms it; if it differs, the server's version replaces it. Not used for passwords (they aren't echoed), in full-screen programs like vim or htop, or for keys other than plain characters.">
            <input type="checkbox" className="switch" checked={st.terminalLocalEcho} onChange={(e) => st.set({ terminalLocalEcho: e.target.checked })} />
          </Row>
          <Row title="Copy from the server" hint="Programs on the server, such as tmux or vim, can put text on this computer's clipboard. A note shows what was copied. They can never read your clipboard. tmux needs set -g set-clipboard on.">
            <input type="checkbox" className="switch" checked={st.terminalOsc52} onChange={(e) => st.set({ terminalOsc52: e.target.checked })} />
          </Row>
          <Row title="Completion list" hint="A small list at the cursor, as in a code editor: commands, subcommands, options, files under a path and lines from history. ↓ to choose, then Tab types it; until then Tab goes to the shell. Esc closes it for the line.">
            <input type="checkbox" className="switch" checked={st.terminalPopup} onChange={(e) => st.set({ terminalPopup: e.target.checked })} />
          </Row>
          <Row title="Suggest commands" hint="Under the terminal: commands from the server's shell history that start with what you typed, and common next steps (after nginx -t, reload nginx). → or a click types one; Enter is always yours. History lines that look like they hold a password are left out.">
            <input type="checkbox" className="switch" checked={st.terminalSuggestions} onChange={(e) => st.set({ terminalSuggestions: e.target.checked })} />
          </Row>

          <h3 className="settings-title">Shortcuts</h3>
          <Row title="Keyboard shortcuts" hint="Click one and press the keys you want instead. They work on any keyboard layout. Changes stay on this computer.">
            <ShortcutEditor />
          </Row>

          <h3 className="settings-title">Starting Orbital</h3>
          <Row title="Keep running when the window is closed" hint={isMac ? "Closing the window leaves Orbital running in the menu bar, with its connections, terminals, jobs and uptime checks. Quit from the menu bar icon or with ⌘Q." : isWindows ? "Closing the window leaves Orbital running in the notification area, with its connections, terminals, jobs and uptime checks. Right-click its icon to quit." : "Closing the window leaves Orbital running in the panel, with its connections, terminals, jobs and uptime checks. Quit from its icon. On a desktop without tray icons, closing quits."}>
            <input type="checkbox" className="switch" checked={st.keepRunning} onChange={(e) => st.set({ keepRunning: e.target.checked })} />
          </Row>
          <Row title="Reopen the servers you had open" hint="The default for every server; each one can differ in its own settings (Edit server → Connect when Orbital starts). At launch, Orbital connects again to the servers that were open when it closed, on the same tab and folder, with their tool tabs, open files and terminals (a plain shell starts again empty in its folder; one in tmux picks its session up). Servers that need a password or a new host key are left for you to open.">
            <input type="checkbox" className="switch" checked={st.restoreSession} onChange={(e) => st.set({ restoreSession: e.target.checked })} />
          </Row>
          <Row title="Connect in the background at launch" hint="A while after launch, Orbital may open a connection by itself to a server that has the alert script, to update it when Orbital has a newer one, and closes it again. Turn this off and no server is contacted until you open it (or reopen it with the switch above). A server set to connect at launch is still visited.">
            <input type="checkbox" className="switch" checked={st.backgroundVisits} onChange={(e) => st.set({ backgroundVisits: e.target.checked })} />
          </Row>
          <Row title="Servers open on" hint="The tab a server shows when you connect to it. Servers reopened at launch go back to the tab they were on; storage connections (S3, FTP, WebDAV) always open on Files.">
            <div className="segmented">
              {([["files", "Files"], ["monitor", "Monitor"], ["terminal", "Terminal"]] as const).map(([id, label]) => (
                <button key={id} className={st.startTab === id ? "on" : ""} onClick={() => st.set({ startTab: id })}>{label}</button>
              ))}
            </div>
          </Row>
          <Row title="Files opens in" hint={`The folder Files shows when a server connects. A server with its own start folder (in its settings) always opens there${st.restoreSession ? ", and servers reopened at launch go back to where you were" : ""}.`}>
            <div className="files-start">
              <div className="segmented">
                {([["home", "Home folder"], ["root", "/"], ["last", "Last folder"], ["custom", "This folder"]] as const).map(([id, label]) => (
                  <button key={id} className={st.filesStart === id ? "on" : ""} onClick={() => st.set({ filesStart: id })}>{label}</button>
                ))}
              </div>
              {st.filesStart === "custom" && (
                <input className="input mono" value={st.filesStartPath} placeholder="/var/www" aria-label="Folder Files opens in"
                  onChange={(e) => st.set({ filesStartPath: e.target.value })} />
              )}
              {st.filesStart === "custom" && st.filesStartPath.trim() && !st.filesStartPath.trim().startsWith("/") && <span className="hint warn-ink">Start it with / (a full path).</span>}
            </div>
          </Row>

          <h3 className="settings-title">Monitoring</h3>
          <Row title="When to warn" hint="A server's dot turns orange at the first number and red at the second (alerts go out when it stays red). Disk and memory in % used; load per CPU core.">
            <Thresholds />
          </Row>
          <Row title="Health alerts" hint="A notification when a connected server needs attention for a minute or more (a disk nearly full, memory or load high) or a service fails, and when it's back to normal. Mute one server from its card on Home.">
            <input type="checkbox" className="switch" checked={st.healthAlerts} onChange={(e) => st.set({ healthAlerts: e.target.checked })} />
          </Row>
          <div className="setting setting-block">
            <div className="setting-text">
              <b>Also send alerts to</b>
              <small>Telegram, email or the AI agent's bot, so you hear about a problem away from this window, while Orbital is open. Server alerts (+ on a server) send to Telegram from the server itself, also while it's closed.</small>
            </div>
            <NotifyChannels />
          </div>
          <ClosedAlerts />
          <Row title="Refresh every" hint="How often CPU, memory and network are sampled for the server in view. Longer means less load on it; servers in the background refresh every 30 seconds.">
            <div className="segmented">
              {[1, 2, 5, 10, 30].map((n) => <button key={n} className={st.refreshSecs === n ? "on" : ""} onClick={() => st.set({ refreshSecs: n })}>{n} s</button>)}
            </div>
          </Row>

          <h3 className="settings-title">AI explanations</h3>
          <Row title="AI provider" hint={ai?.provider === "local" ? "Ask AI can use a model of your own. You see what will be sent each time, before anything is sent." : ai ? "Ask AI can use your own API key. You see what will be sent each time, before anything is sent." : "Optional. Ask AI already works with your own AI program or any chat. Set this up to get answers inside Orbital instead, with an API key or a model on this computer."}>
            {ai ? <><span>{AI_NAMES[ai.provider]}</span>{ai.address && <span className="mono faint">{ai.address}</span>}<button className="btn" onClick={() => setAiSetup(true)}>Change</button><button className="btn danger" onClick={() => void removeAi()}>Remove</button></> : <button className="btn" onClick={() => setAiSetup(true)}>Set up</button>}
          </Row>
          {ai && (
            <Row title="Model" hint={ai.provider === "local" ? "Smaller models answer faster; larger ones are better at hard problems." : "Smaller models cost less; larger ones are better at hard problems."}>
              {models ? (
                <select className="input" aria-label="AI model" value={ai.model} onChange={(e) => void pickModel(e.target.value)}>
                  {!models.some((m) => m.id === ai.model) && <option value={ai.model}>{ai.model}</option>}
                  {models.map((m) => <option key={m.id} value={m.id}>{m.name}</option>)}
                </select>
              ) : <><span className="mono">{ai.model}</span><button className="btn" onClick={() => void loadModels()}>Change</button></>}
            </Row>
          )}

          <h3 className="settings-title">AI agents</h3>
          {ag.st && (
            <Row title="Let AI agents use my servers" hint="Claude Code, Codex, Gemini CLI and Cursor can look at the servers you choose below. Anything that changes a server waits for your Approve. Off until you turn it on.">
              <input type="checkbox" className="switch" role="switch" aria-label="Let AI agents use my servers" checked={ag.st.enabled} onChange={(e) => void ag.turn(e.target.checked)} />
            </Row>
          )}
          {ag.st?.enabled && ag.st.error && <div className="alert" role="alert">{ag.st.error}</div>}
          {ag.st?.enabled && ag.st.running && (
            <>
              <Row title="Connect an agent" hint="It reaches Orbital only on this computer, with a private key that only the commands below contain. Turning this off, and on again, makes a new key.">
                <div className="segmented">
                  {AGENTS.map((a) => <button key={a.id} className={ag.agent === a.id ? "on" : ""} aria-pressed={ag.agent === a.id} onClick={() => ag.setAgent(a.id)}>{a.name}</button>)}
                </div>
              </Row>
              <AgentConnect st={ag.st} agent={ag.agent} level={ag.level} Row={Row} />
            </>
          )}

          <h3 className="settings-title">Updates</h3>
          <UpdateRow version={version} />
          <Row title="Check automatically" hint="Look for a new version when Orbital starts, every hour, and when you come back to it. Nothing is installed until you click Update.">
            <input type="checkbox" className="switch" checked={st.autoUpdates} onChange={(e) => st.set({ autoUpdates: e.target.checked })} />
          </Row>

          {stats?.available && (
            <>
              <h3 className="settings-title">Privacy</h3>
              <Row title="Share anonymous usage statistics" hint={STATS_WHAT}>
                <input type="checkbox" className="switch" checked={stats.enabled} onChange={(e) => void useStats.getState().set(e.target.checked)} />
              </Row>
              <Row title="Report every" hint="How often the statistics are sent while Orbital is open.">
                <div className="segmented">
                  {[1, 3, 6, 12].map((n) => <button key={n} disabled={!stats.enabled} className={st.statsHours === n ? "on" : ""} onClick={() => st.set({ statsHours: n })}>{n} h</button>)}
                </div>
              </Row>
              <Row title="Share details" hint="Off unless you turn it on. Sends the name or contact you write here with the statistics, so the developers know who uses Orbital and can reach you about problems.">
                <StatsDetails />
              </Row>
            </>
          )}

          <h3 className="settings-title">Security</h3>
          <Row title={isMac ? "Touch ID and trusted hosts" : "Trusted hosts"} hint={isMac ? "Touch ID before saved passwords are used, and the host keys you have trusted." : "The host keys you have trusted."}>
            <button className="btn" onClick={() => setGlobalView("knownHosts")}>Open Security</button>
          </Row>
          {lockAvailable && (
            <>
              <Row title="Lock when idle" hint="Covers the window until Touch ID or your Mac password. Connections and terminals keep running behind it.">
                <div className="segmented">
                  {LOCK_CHOICES.map((m) => <button key={m} className={st.autoLockMinutes === m ? "on" : ""} onClick={() => st.set({ autoLockMinutes: m })}>{lockChoiceText(m)}</button>)}
                </div>
              </Row>
              <Row title="Lock when the computer sleeps" hint="Also when the screen locks or the screen saver starts.">
                <input type="checkbox" className="switch" checked={st.lockOnSleep} onChange={(e) => st.set({ lockOnSleep: e.target.checked })} />
              </Row>
              <Row title="Lock now" hint="Same as the lock, right away.">
                <button className="btn" onClick={() => void api.lockNow()}><Lock size={13} /> Lock</button>
              </Row>
            </>
          )}
          <div className="setting setting-block">
            <div className="setting-text">
              <b>Shared credentials</b>
              <small>One user name and password or key used by several servers. Change it once and every server that uses it follows. Pick one in Edit server.</small>
            </div>
            <SharedCredentials />
          </div>
          <Row title="SSH config to import from" hint={st.sshConfigPath ? `Import from SSH config reads ${st.sshConfigPath}. Its Include lines still look in ~/.ssh.` : "Import from SSH config reads ~/.ssh/config and the files it includes. Choose another file in the import dialog."}>
            {st.sshConfigPath ? <button className="btn" onClick={() => st.set({ sshConfigPath: "" })}>Use ~/.ssh/config</button> : <button className="btn" onClick={() => useStore.getState().setImportingSsh(true)}>Import…</button>}
          </Row>

          <h3 className="settings-title">Export and import</h3>
          <DataTransfer />

          <h3 className="settings-title">Reset</h3>
          <Row title="Remembered tabs" hint="Which tool tabs each server opens with.">
            <button className="btn" onClick={forgetTabs}>Forget</button>
          </Row>
          <Row title="All preferences on this page">
            <button className="btn" onClick={() => st.reset()}><RotateCcw size={13} /> Restore defaults</button>
          </Row>

          <h3 className="settings-title">About</h3>
          <Row title={`Orbital ${version}`} hint={`Servers, trusted host keys, the activity log and saved passwords (encrypted, readable only on this computer) are kept in ${isWindows ? "%LOCALAPPDATA%\\Orbital" : isMac ? "a hidden folder: ~/Library/Application Support/.orbital" : "~/.local/share/orbital"}`}>
            <span className="faint">{KEYS.commandMenu} command menu · {KEYS.back} back · {KEYS.forward} forward</span>
          </Row>
        </div>
        </div>
      </div>
      {aiSetup && (
        <Modal title="AI explanations" onClose={() => setAiSetup(false)} keepOnOutsideClick>
          <AiSetup onCancel={() => setAiSetup(false)} onSaved={(x) => { setAi(x); setModels(null); setAiSetup(false); toast({ kind: "success", title: `${AI_NAMES[x.provider]} is set up`, body: `Uses ${x.model}.` }); }} />
        </Modal>
      )}
      {pickAccent && (
        <Modal title="Accent colour" subtitle="Any of 256 colours. Orbital adjusts it a little where needed so text stays readable in both themes." onClose={() => setPickAccent(false)}>
          <ColorGrid value={st.accent === "custom" ? st.accentCustom : null} onPick={(c) => { st.set({ accent: "custom", accentCustom: c }); setPickAccent(false); }} />
        </Modal>
      )}
    </div>
  );
}

/** Warning and alarm levels for disk, memory and load (health dots, cards and alerts). */
function StatsDetails() {
  const stats = useStats((s) => s.state);
  const [name, setName] = useState(stats?.name ?? "");
  const on = !!stats?.details;
  const save = (details: boolean) =>
    api.setStatsDetails(details, name).then((state) => useStats.setState({ state })).catch((e) => useStore.getState().toast({ kind: "error", title: "Couldn't save that", body: asApiError(e).message }));
  return (
    <div className="stats-details">
      <input type="checkbox" className="switch" aria-label="Share details" checked={on} disabled={!stats?.enabled} onChange={(e) => void save(e.target.checked)} />
      {on && <input className="input" aria-label="Your name or contact" placeholder="Your name or contact" maxLength={80} value={name} onChange={(e) => setName(e.target.value)} onBlur={() => void save(true)} />}
    </div>
  );
}

/** The language chosen, with the restart that applies it. */
function LanguagePicker() {
  const language = useSettings((x) => x.language);
  const [running] = useState(savedLanguage);
  async function restart() {
    if (!(await confirm({ title: "Restart Orbital now?", body: "Open terminals close and servers disconnect.", confirmLabel: "Restart" }))) return;
    try {
      const { relaunch } = await import("@tauri-apps/plugin-process");
      await relaunch();
    } catch {
      window.location.reload();
    }
  }
  return (
    <div className="stats-details">
      <div className="segmented">
        {LANGUAGES.map((l) => <button key={l.id} className={language === l.id ? "on" : ""} onClick={() => useSettings.getState().set({ language: l.id })}>{l.name}</button>)}
      </div>
      {language !== running && <button className="btn primary" onClick={() => void restart()}>Restart to apply</button>}
    </div>
  );
}

function Thresholds() {
  const th = useSettings((x) => x.thresholds);
  const set = useSettings((x) => x.set);
  const field = (k: keyof typeof th, step: number, max: number) => (
    <input
      className="input mono threshold"
      type="number"
      step={step}
      min={step}
      max={max}
      value={th[k]}
      onChange={(e) => {
        const v = Number(e.target.value);
        if (Number.isFinite(v) && v > 0 && v <= max) set({ thresholds: { ...th, [k]: v } });
      }}
    />
  );
  return (
    <div className="thresholds">
      <span>Disk</span>{field("diskWarn", 1, 100)}<span className="faint">/</span>{field("diskBad", 1, 100)}<span className="faint">%</span>
      <span>Memory</span>{field("memWarn", 1, 100)}<span className="faint">/</span>{field("memBad", 1, 100)}<span className="faint">%</span>
      <span>Load</span>{field("loadWarn", 0.1, 20)}<span className="faint">/</span>{field("loadBad", 0.1, 20)}<span className="faint">× cores</span>
      <button className="btn ghost" onClick={() => set({ thresholds: DEFAULT_THRESHOLDS })}>Defaults</button>
    </div>
  );
}
