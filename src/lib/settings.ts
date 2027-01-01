import { deriveAccent, validColour } from "./accentColour";
import { TERM_TEXT, TERM_THEME_NAMES, TermText, TermThemeName } from "./termThemes";
import { useEffect, useState } from "react";
import { Clock, setClock } from "./timeFormat";
import { create } from "zustand";
import { isFreshInstall, setHintState } from "./autoConnect";
import type { FilesStart } from "./startFolder";

export type ThemePref = "system" | "light" | "dark";

/** The one highlight colour (primary buttons, selection, live signal). */
export const ACCENTS = [
  { id: "amber", name: "Amber", dark: "#f2b544", light: "#e3a32c" },
  { id: "blue", name: "Blue", dark: "#6ea8ff", light: "#2f6fe0" },
  { id: "teal", name: "Teal", dark: "#3cc6c0", light: "#1a9690" },
  { id: "green", name: "Green", dark: "#4fc78f", light: "#1e9a62" },
  { id: "violet", name: "Violet", dark: "#a98bff", light: "#7b55e0" },
  { id: "rose", name: "Rose", dark: "#ff7a93", light: "#d9465f" },
  { id: "graphite", name: "Graphite", dark: "#c7cfdd", light: "#4a5670" },
] as const;
export type Accent = (typeof ACCENTS)[number]["id"] | "custom";

/** When disk and memory (% used) and load (per core) count as a warning or an alarm (Settings → Monitoring). */
export interface Thresholds { diskWarn: number; diskBad: number; memWarn: number; memBad: number; loadWarn: number; loadBad: number }
export const DEFAULT_THRESHOLDS: Thresholds = { diskWarn: 85, diskBad: 95, memWarn: 90, memBad: 95, loadWarn: 1.2, loadBad: 2 };

export interface Settings {
  theme: ThemePref;
  accent: Accent;
  /** The colour picked from the 256-colour palette; used when `accent` is "custom". */
  accentCustom: string;
  /** The whole interface's size (1 = 100 %), ⌘+ ⌘− ⌘0 outside the terminal and editor. */
  uiZoom: number;
  /** Comfortable (default) or compact rows, buttons and tabs: more on screen. */
  density: "comfortable" | "compact";
  editorFontSize: number;
  editorWordWrap: boolean;
  editorMinimap: boolean;
  terminalFontSize: number;
  /** Seconds between metric samples for the server in view. */
  refreshSecs: number;
  sidebarHidden: boolean;
  /** New terminals open as root when the server's profile can use sudo. */
  terminalAsRoot: boolean;
  /** Look for a new version of Orbital at launch and every few hours. */
  autoUpdates: boolean;
  /** The SSH config "Import from ~/.ssh/config" reads; empty means ~/.ssh/config. */
  sshConfigPath: string;
  /** Suggest commands under the terminal (from the server's shell history and common next steps). */
  terminalSuggestions: boolean;
  /** The completion list at the cursor. */
  terminalPopup: boolean;
  /** Programs on the server may copy to this computer's clipboard (OSC 52). */
  terminalOsc52: boolean;
  /** A command that ran at least this many seconds says when it finishes, if its terminal is out of view; 0 = never. */
  terminalAlertSecs: number;
  /** Say when an AI session on a server finishes or asks something. */
  aiSessionNotices: boolean;
  /** Draw typed keys at once instead of waiting for the server's echo (local echo). */
  terminalLocalEcho: boolean;
  /** New terminals run in tmux, so they survive disconnects and can be reattached. */
  terminalTmux: boolean;
  /** At launch, reopen the servers that were open, on the same tab and folder. */
  restoreSession: boolean;
  /** Where Files opens when a server connects (a server's own start folder wins). */
  filesStart: FilesStart;
  /** The folder for `filesStart: "custom"`. */
  filesStartPath: string;
  /** New terminals are recorded (output only) to a .cast file on this computer. */
  recordTerminals: boolean;
  /** Recordings replace passwords, tokens and keys that show on screen with [hidden]. */
  hideSecretsInRecordings: boolean;
  /** Notify when a connected server needs attention (and when it's fine again). */
  healthAlerts: boolean;
  /** When disk, memory and load count as a warning or an alarm. */
  thresholds: Thresholds;
  /** Animations: follow the system's Reduce motion, always fewer, or always on. */
  motion: "system" | "reduce" | "full";
  /** Show each server's user@host under its name in the sidebar. */
  sidebarAddresses: boolean;
  /** The tab a server opens on when it connects (servers reopened at launch keep theirs). */
  startTab: "files" | "monitor" | "terminal";
  terminalCursor: "block" | "bar" | "underline";
  terminalCursorBlink: boolean;
  terminalTheme: TermThemeName;
  terminalText: TermText;
  /** In a dark app, draw on the app's background rather than the theme's. */
  terminalBackground: "app" | "theme";
  terminalHighlight: boolean;
  /** Colour errors, warnings, addresses, links and times in what commands print. */
  terminalOutputColours: boolean;
  /** Lines a terminal keeps to scroll back through. */
  terminalScrollback: number;
  /** Spaces a tab stands for in the editor, when the file doesn't say. */
  editorTabSize: number;
  /** Show spaces and tabs as faint dots and arrows: everywhere, only at line ends, or not at all. */
  editorWhitespace: "all" | "trailing" | "boundary" | "none";
  /** Selecting text in a terminal copies it. */
  terminalCopyOnSelect: boolean;
  /** Ask before closing a window would end terminals that aren't in tmux. */
  confirmClose: boolean;
  /** Ask before closing a tool tab (Docker, Nginx, …). Terminals follow `confirmClose`. */
  confirmTabClose: boolean;
  /** Home lists the servers under their group names instead of one grid. */
  homeByGroup: boolean;
  /** Orbital may open a connection by itself at launch to update the alert script on servers that have it. */
  backgroundVisits: boolean;
  /** Closing the main window hides it and Orbital keeps running in the menu bar or tray. */
  keepRunning: boolean;
  /** Minutes without input before the window locks; 0 = never. Needs Touch ID or the login password. */
  autoLockMinutes: number;
  /** Also lock when the computer sleeps or the screen locks. */
  lockOnSleep: boolean;
  /** How long finished jobs stay in the Jobs list. */
  jobDays: number;
  /** Hours between usage statistics reports while Orbital is open. */
  statsHours: number;
  /** The interface's language; applies at the next start. */
  language: "en" | "ru" | "uz";
  /** The whole interface's style: Mono (black, white and grey), or Orbital's first one (slate and amber). */
  look: "orbital" | "mono";
  /** The look of the dark theme (new ones are being tried out). */
  darkStyle: "orbital" | "midnight" | "graphite" | "nord";
  /** 12- or 24-hour times, or what the system uses. */
  clock: Clock;
  /** The interface's font: IBM Plex Sans (built in) or the system's. */
  uiFont: "plex" | "system";
  /** Terminal, editor and paths: JetBrains Mono (built in) or the system's monospace font. */
  codeFont: "jetbrains" | "system";
}

const DEFAULTS: Settings = {
  theme: "system",
  accent: "amber",
  accentCustom: "#6ea8ff",
  uiZoom: 1,
  density: "comfortable",
  editorFontSize: 13,
  editorWordWrap: false,
  editorMinimap: false,
  terminalFontSize: 13,
  refreshSecs: 5,
  sidebarHidden: false,
  terminalAsRoot: true,
  autoUpdates: true,
  sshConfigPath: "",
  terminalSuggestions: true,
  terminalPopup: true,
  terminalOsc52: true,
  terminalAlertSecs: 30,
  aiSessionNotices: true,
  terminalLocalEcho: true,
  terminalTmux: false,
  restoreSession: true,
  filesStart: "home",
  filesStartPath: "",
  recordTerminals: false,
  hideSecretsInRecordings: true,
  healthAlerts: true,
  thresholds: DEFAULT_THRESHOLDS,
  motion: "system",
  sidebarAddresses: true,
  startTab: "files",
  terminalCursor: "block",
  terminalCursorBlink: true,
  terminalTheme: "orbital",
  terminalText: "theme",
  terminalBackground: "app",
  terminalHighlight: true,
  terminalOutputColours: true,
  terminalScrollback: 10000,
  editorTabSize: 4,
  editorWhitespace: "boundary",
  terminalCopyOnSelect: false,
  confirmClose: true,
  confirmTabClose: false,
  homeByGroup: true,
  backgroundVisits: true,
  keepRunning: true,
  autoLockMinutes: 0,
  lockOnSleep: false,
  jobDays: 7,
  statsHours: 3,
  language: "en",
  look: "mono",
  darkStyle: "orbital",
  clock: "system",
  uiFont: "plex",
  codeFont: "jetbrains",
};

/** Allowed values for the settings that are a choice; anything else in an imported file is dropped. */
const CHOICES: Partial<Record<keyof Settings, readonly unknown[]>> = {
  theme: ["system", "light", "dark"],
  density: ["comfortable", "compact"],
  filesStart: ["home", "root", "last", "custom"],
  motion: ["system", "reduce", "full"],
  startTab: ["files", "monitor", "terminal"],
  terminalCursor: ["block", "bar", "underline"],
  terminalTheme: TERM_THEME_NAMES,
  terminalText: TERM_TEXT.map((t) => t.id),
  terminalBackground: ["app", "theme"],
  editorWhitespace: ["all", "trailing", "boundary", "none"],
  clock: ["system", "12", "24"],
  uiFont: ["plex", "system"],
  codeFont: ["jetbrains", "system"],
  refreshSecs: [1, 2, 5, 10, 30],
  autoLockMinutes: [0, 5, 10, 15, 30, 60],
  terminalScrollback: [1000, 5000, 10000, 50000],
  terminalAlertSecs: [0, 10, 30, 60, 300],
  editorTabSize: [2, 4, 8],
  jobDays: [1, 3, 7],
  statsHours: [1, 3, 6, 12],
  language: ["en", "ru", "uz"],
  look: ["mono", "orbital"],
  darkStyle: ["orbital", "midnight", "graphite", "nord"],
};
/** Numbers kept within these bounds. */
const RANGES: Partial<Record<keyof Settings, [number, number]>> = {
  uiZoom: [0.7, 1.6],
  editorFontSize: [8, 32],
  terminalFontSize: [8, 32],
};

/** What an exported preferences file holds. */
export function exportSettings(st: Settings, version: string): string {
  const values = Object.fromEntries(Object.keys(DEFAULTS).map((k) => [k, st[k as keyof Settings]]));
  return JSON.stringify({ kind: "orbital-settings", version, settings: values }, null, 2) + "\n";
}

/**
 * The preferences in an exported file, checked one by one: unknown names, wrong types,
 * values outside a choice or range are left out (and counted), so a hand-edited or newer
 * file can't put the app in a state it doesn't know. Throws when it isn't such a file. Pure; tested.
 */
export function parseSettingsFile(text: string): { values: Partial<Settings>; skipped: number } {
  let doc: unknown;
  try { doc = JSON.parse(text); } catch { throw new Error("This isn't a preferences file (it isn't JSON)."); }
  const raw = (doc as { kind?: unknown; settings?: unknown })?.settings;
  if ((doc as { kind?: unknown })?.kind !== "orbital-settings" || !raw || typeof raw !== "object") throw new Error("This isn't an Orbital preferences file.");
  const values: Record<string, unknown> = {};
  let skipped = 0;
  for (const [k, v] of Object.entries(raw as Record<string, unknown>)) {
    const key = k as keyof Settings;
    if (!(k in DEFAULTS)) { skipped++; continue; }
    const def = DEFAULTS[key];
    if (key === "thresholds") {
      const t = v as Record<string, unknown>;
      const ok = t && typeof t === "object" && Object.keys(DEFAULT_THRESHOLDS).every((n) => typeof t[n] === "number" && Number.isFinite(t[n]) && (t[n] as number) > 0);
      if (ok) values.thresholds = Object.fromEntries(Object.keys(DEFAULT_THRESHOLDS).map((n) => [n, t[n]]));
      else skipped++;
      continue;
    }
    const choices = CHOICES[key];
    const range = RANGES[key];
    const fine = typeof v === typeof def
      && (typeof v !== "number" || Number.isFinite(v))
      && (!choices || choices.includes(v))
      && (!range || ((v as number) >= range[0] && (v as number) <= range[1]))
      && (key !== "accent" || v === "custom" || ACCENTS.some((a) => a.id === v))
      && (key !== "accentCustom" || validColour(v));
    if (fine) values[k] = v;
    else skipped++;
  }
  return { values: values as Partial<Settings>, skipped };
}

/** The font-family for code (terminal, editor), following Settings → Appearance → Code font. */
export function codeFont(choice: Settings["codeFont"] = useSettings.getState().codeFont): string {
  return choice === "system" ? "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace" : '"JetBrains Mono", ui-monospace, Menlo, monospace';
}

/** Whether animations should be kept to a minimum: the setting, or the system's when it's "system". */
export function reducedMotion(): boolean {
  const m = useSettings.getState().motion;
  return m === "reduce" || (m !== "full" && !!window.matchMedia?.("(prefers-reduced-motion: reduce)").matches);
}

/** Preferences saved before Mono existed get it, unless they hold a dark style picked by hand: Mono has none. */
export const lookFor = (saved: Partial<Settings>): Partial<Settings> =>
  !saved.look && saved.darkStyle && saved.darkStyle !== DEFAULTS.darkStyle ? { look: "orbital" } : {};

const KEY = "orbital.settings";

function load(): Settings {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? "{}");
    // A first start connects to nothing by itself (a hint on Home says how to
    // turn it on). Anyone with Orbital data already keeps what they had.
    let first: Partial<Settings> = {};
    if (isFreshInstall(Object.keys(localStorage))) {
      first = { restoreSession: false, backgroundVisits: false };
      setHintState("show");
      // Saved now: the next start isn't a first one, and must find these.
      localStorage.setItem(KEY, JSON.stringify({ ...v, ...first }));
    }
    // 2 s was the old default and is saved with everyone's preferences: move to
    // the gentler 5 s once. Choosing 2 s again afterwards stays.
    if (localStorage.getItem("orbital.gentlePolling") !== "1") {
      localStorage.setItem("orbital.gentlePolling", "1");
      if (v.refreshSecs === 2) {
        v.refreshSecs = 5;
        localStorage.setItem(KEY, JSON.stringify(v));
      }
    }
    return { ...DEFAULTS, ...first, ...lookFor(v), ...v, thresholds: { ...DEFAULT_THRESHOLDS, ...(v.thresholds ?? {}) } };
  } catch {
    return DEFAULTS;
  }
}

/** App preferences. They describe this computer, not a server, so they live in local storage. */
export const useSettings = create<Settings & { set(p: Partial<Settings>): void; reset(): void }>((set, get) => ({
  ...load(),
  set(p) {
    set(p);
    const { set: _s, reset: _r, ...values } = { ...get() };
    try {
      localStorage.setItem(KEY, JSON.stringify(values));
    } catch {
      /* private mode: preferences last until the app closes */
    }
  },
  reset() {
    get().set(DEFAULTS);
  },
}));

// Times on the very first screen already follow the clock setting.
setClock(useSettings.getState().clock ?? "system");

const dark = () => window.matchMedia?.("(prefers-color-scheme: dark)").matches ?? true;

/** The theme in effect: the user's choice, or the system's when it is "system". */
export function useResolvedTheme(): "light" | "dark" {
  const pref = useSettings((s) => s.theme);
  const [system, setSystem] = useState<"light" | "dark">(dark() ? "dark" : "light");
  useEffect(() => {
    const mq = window.matchMedia?.("(prefers-color-scheme: dark)");
    const on = () => setSystem(mq.matches ? "dark" : "light");
    mq?.addEventListener("change", on);
    return () => mq?.removeEventListener("change", on);
  }, []);
  return pref === "system" ? system : pref;
}

/** Puts the theme and accent on <html data-theme data-accent>, which the stylesheet keys off. */
export function useApplyTheme() {
  const theme = useResolvedTheme();
  const accent = useSettings((s) => s.accent);
  const custom = useSettings((s) => s.accentCustom);
  const density = useSettings((s) => s.density);
  const motion = useSettings((s) => s.motion);
  const addresses = useSettings((s) => s.sidebarAddresses);
  const uiFont = useSettings((s) => s.uiFont);
  const code = useSettings((s) => s.codeFont);
  const clock = useSettings((s) => s.clock);
  const darkStyle = useSettings((s) => s.darkStyle);
  const look = useSettings((s) => s.look);
  useEffect(() => {
    const root = document.documentElement;
    root.dataset.dark = look === "mono" ? "orbital" : darkStyle ?? "orbital"; // Mono has its own dark colours
    root.dataset.uiFont = uiFont ?? "plex";
    root.dataset.codeFont = code ?? "jetbrains";
    setClock(clock ?? "system");
    root.dataset.motion = motion ?? "system";
    root.dataset.addresses = addresses === false ? "off" : "on";
    const apply = () => {
      root.dataset.look = look;
      root.dataset.theme = theme;
      root.dataset.accent = accent;
      // A picked colour is set on <html> itself, which beats the stylesheet's per-theme values.
      const vars = ["--amber", "--accent-text", "--amber-ink", "--amber-soft"];
      if (accent === "custom" && validColour(custom)) {
        const d = deriveAccent(custom, theme);
        root.style.setProperty("--amber", d.amber);
        root.style.setProperty("--accent-text", d.text);
        root.style.setProperty("--amber-ink", d.ink);
        root.style.setProperty("--amber-soft", d.soft);
      } else vars.forEach((v) => root.style.removeProperty(v));
      root.dataset.density = density ?? "comfortable";
    };
    // A theme or accent change cross-fades instead of snapping (where the
    // browser can, and not on the first paint or with reduced motion).
    const changed = root.dataset.theme && (root.dataset.theme !== theme || root.dataset.accent !== accent || root.dataset.look !== look);
    const start = (document as Document & { startViewTransition?: (f: () => void) => { ready: Promise<void> } }).startViewTransition;
    if (changed && start && !reducedMotion()) start.call(document, apply).ready.catch(() => {}); // skipped when another follows at once
    else apply();
  }, [theme, accent, custom, density, motion, addresses, uiFont, code, clock, darkStyle, look]);
}

/** The accent colour in effect, for places that need a value rather than a CSS variable (the terminal). */
export function useAccentColor(): string {
  const theme = useResolvedTheme();
  const accent = useSettings((s) => s.accent);
  const custom = useSettings((s) => s.accentCustom);
  const mono = useSettings((s) => s.look) === "mono";
  if (accent === "custom" && validColour(custom)) return deriveAccent(custom, theme).amber;
  // Mono has no accent of its own until one is picked.
  if (mono && accent === ACCENTS[0].id) return theme === "light" ? "#1a1a1a" : "#efefef";
  const a = ACCENTS.find((x) => x.id === accent) ?? ACCENTS[0];
  return theme === "light" ? a.light : a.dark;
}

/** The dark terminal background of the look in effect: a key of APP_TERM_BG. */
export const useTermBase = () => useSettings((s) => (s.look === "mono" ? "mono" : s.darkStyle));

/** The editor's colour theme (lib/monaco.ts). */
export const useEditorTheme = () => {
  const theme = useResolvedTheme();
  return useSettings((s) => `${s.look === "mono" ? "mono" : "orbital"}-${theme}`);
};
