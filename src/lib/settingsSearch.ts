import { create } from "zustand";
import { useStore } from "../store";

/** What's typed in Settings' search box; cleared when Settings closes. */
export const useSettingsSearch = create<{ q: string; set: (q: string) => void }>((set) => ({ q: "", set: (q) => set({ q }) }));
useStore.subscribe((st, prev) => {
  if (prev.globalView === "settings" && st.globalView !== "settings") useSettingsSearch.getState().set("");
});

/** Opens Settings showing one setting. */
export function openSetting(s: SettingEntry) {
  useStore.getState().setGlobalView("settings");
  useSettingsSearch.getState().set(`${s.section} ${s.title}`.toLowerCase());
}

/** Whether a row is found: every word typed is somewhere in its section, name, explanation or other words for it. */
export function settingMatches(q: string, section: string, text: string): boolean {
  const words = q.toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return true;
  const extra = SETTINGS.filter((s) => s.section.toLowerCase() === section.toLowerCase() && text.includes(s.title)).map((s) => s.words).join(" ");
  const all = `${section} ${text} ${extra}`.toLowerCase();
  return words.every((w) => all.includes(w));
}

export interface SettingEntry {
  section: string;
  title: string;
  /** Other words people look for. */
  words: string;
}

/** Every setting, for ⌘K. A test compares this with the Settings page. */
export const SETTINGS: SettingEntry[] = [
  { section: "Appearance", title: "Language", words: "russian uzbek english язык русский til oʻzbekcha translate" },
  { section: "Appearance", title: "Theme", words: "dark light mode night colour color" },
  { section: "Appearance", title: "Interface style", words: "look design mono monochrome minimal black white grey" },
  { section: "Appearance", title: "Dark style", words: "theme midnight graphite nord colours black" },
  { section: "Appearance", title: "Density", words: "compact spacing rows size small" },
  { section: "Appearance", title: "Interface size", words: "zoom scale bigger smaller text font" },
  { section: "Appearance", title: "Motion", words: "animation reduce motion transitions accessibility" },
  { section: "Appearance", title: "Addresses in the sidebar", words: "host user compact server list" },
  { section: "Appearance", title: "Clock", words: "time format 12 24 hour am pm" },
  { section: "Appearance", title: "Interface font", words: "typeface plex system san francisco segoe text" },
  { section: "Appearance", title: "Code font", words: "monospace jetbrains mono terminal editor typeface" },
  { section: "Appearance", title: "Accent colour", words: "color highlight theme" },
  { section: "Editor", title: "Font size", words: "text bigger smaller zoom" },
  { section: "Editor", title: "Wrap long lines", words: "word wrap" },
  { section: "Editor", title: "Minimap", words: "overview" },
  { section: "Editor", title: "Tab width", words: "indent spaces tab size" },
  { section: "Editor", title: "Show spaces and tabs", words: "whitespace invisible characters indent yaml" },
  { section: "Terminal", title: "Terminal theme", words: "colour color scheme background dark bilibili nord solarized gruvbox" },
  { section: "Terminal", title: "Text colour", words: "font color green amber white blue" },
  { section: "Terminal", title: "Terminal background", words: "colour color midnight graphite same as app" },
  { section: "Terminal", title: "Colour the command you type", words: "highlight highlighting syntax color options arguments" },
  { section: "Terminal", title: "Colour what commands print", words: "syntax highlight output errors warnings logs ip address url" },
  { section: "Terminal", title: "Your own highlight words", words: "colour colors rules keywords errors patterns share export import" },
  { section: "Terminal", title: "Record every new terminal", words: "recording asciinema playback" },
  { section: "Terminal", title: "Hide secrets in recordings", words: "recording redact password token key mask privacy" },
  { section: "Terminal", title: "Open as root when sudo is set up", words: "admin administrator" },
  { section: "Terminal", title: "Font size", words: "text bigger smaller zoom" },
  { section: "Terminal", title: "Cursor", words: "caret shape block bar underline" },
  { section: "Terminal", title: "Blinking cursor", words: "blink caret" },
  { section: "Terminal", title: "Scrollback", words: "history lines buffer memory" },
  { section: "Terminal", title: "Copy on select", words: "clipboard selection copy paste" },
  { section: "Terminal", title: "Keep finished jobs", words: "history retention days sidebar" },
  { section: "Terminal", title: "Ask before closing with open terminals", words: "quit close window confirm warn lose" },
  { section: "Terminal", title: "Ask before closing a tab", words: "close tab confirm warn terminal tool" },
  { section: "Terminal", title: "Open terminals in tmux", words: "keep running session reconnect" },
  { section: "Terminal", title: "Say when an AI session needs you", words: "claude codex opencode agent notification alert finished waiting question answer notify" },
  { section: "Terminal", title: "Say when a long command finishes", words: "notification alert done exit build long running notify" },
  { section: "Terminal", title: "Show typing at once", words: "lag latency slow echo ping" },
  { section: "Terminal", title: "Copy from the server", words: "osc 52 clipboard tmux vim yank" },
  { section: "Terminal", title: "Completion list", words: "autocomplete popup intellisense tab path" },
  { section: "Terminal", title: "Suggest commands", words: "autocomplete history completion" },
  { section: "Security", title: "Lock when idle", words: "auto lock screen idle timeout inactivity touch id password away" },
  { section: "Security", title: "Lock when the computer sleeps", words: "sleep screen lock hibernate lid screensaver" },
  { section: "Security", title: "Lock now", words: "lock screen away" },
  { section: "Starting Orbital", title: "Keep running when the window is closed", words: "tray menu bar background quit exit close minimise notification area" },
  { section: "Starting Orbital", title: "Reopen the servers you had open", words: "restore session launch startup" },
  { section: "Starting Orbital", title: "Connect in the background at launch", words: "auto connect startup update alert script watcher servers" },
  { section: "Shortcuts", title: "Keyboard shortcuts", words: "keys hotkeys keybindings remap change shortcut" },
  { section: "Starting Orbital", title: "Servers open on", words: "default tab start monitor terminal files connect" },
  { section: "Starting Orbital", title: "Files opens in", words: "start folder home directory" },
  { section: "Monitoring", title: "When to warn", words: "threshold limit disk memory load alert" },
  { section: "Monitoring", title: "Health alerts", words: "notification notify" },
  { section: "Monitoring", title: "Also send alerts to", words: "telegram email smtp notification channel server alerts closed offline" },
  { section: "Monitoring", title: "Refresh every", words: "interval seconds metrics" },
  { section: "AI explanations", title: "AI provider", words: "ask claude openai chatgpt api key explain model local ollama lm studio offline" },
  { section: "AI explanations", title: "Model", words: "claude gpt opus haiku" },
  { section: "AI agents", title: "Let AI agents use my servers", words: "mcp claude code codex cursor agent assistant approve permission" },
  { section: "AI agents", title: "Connect an agent", words: "mcp token command claude code codex gemini cursor" },
  { section: "Updates", title: "Check automatically", words: "update version upgrade" },
  { section: "Privacy", title: "Report every", words: "statistics interval hours telemetry" },
  { section: "Privacy", title: "Share details", words: "name contact telemetry statistics" },
  { section: "Privacy", title: "Share anonymous usage statistics", words: "telemetry tracking analytics" },
  { section: "Security", title: "Touch ID and trusted hosts", words: "fingerprint password credentials host keys" },
  { section: "Security", title: "Shared credentials", words: "password key user name account several servers reuse" },
  { section: "Security", title: "SSH config to import from", words: "import ~/.ssh/config" },
  { section: "Reset", title: "Remembered tabs", words: "forget clear" },
  { section: "Reset", title: "All preferences on this page", words: "restore defaults" },
];
