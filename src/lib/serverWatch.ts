import { create } from "zustand";
import type { WatchStatus } from "./api";

// Server alerts: the watcher on the server sends Telegram alerts itself, so
// they arrive while Orbital is closed. This file holds the pure words for
// its state (tested) and which servers have one, so alerts from this
// computer don't go to the same Telegram chat twice.

export type Tone = "ok" | "warn" | "bad";

export interface DeliveryView {
  tone: Tone;
  title: string;
  body: string;
  /** What to do, when it's on the user. */
  fix?: string;
  /** "Send a test message" starts sending again once fixed. */
  testResumes?: boolean;
}

const STOPPED: Record<string, { title: string; fix: string }> = {
  blocked: { title: "Not sending: the bot was blocked in Telegram", fix: "Open the bot's chat in Telegram and tap Restart (or Unblock), then send a test message here. Until then nothing is sent, so the bot isn't knocking on a closed door." },
  not_started: { title: "Not sending: the chat with the bot was never started", fix: "Open the bot in Telegram and tap Start, then send a test message here." },
  deactivated: { title: "Not sending: that Telegram account was deleted", fix: "Pick another chat for this channel in Settings → Notifications, then click Save settings here." },
  removed: { title: "Not sending: the bot was removed from the group or can't post there", fix: "Add the bot to the group again (allowed to post), then send a test message here, or pick another chat in Settings → Notifications and save the settings here." },
  chat: { title: "Not sending: Telegram doesn't know that chat any more", fix: "Pick the chat again in Settings → Notifications (Find chats), then click Save settings here." },
  token: { title: "Not sending: Telegram no longer accepts the bot token", fix: "The token was revoked or regenerated in @BotFather. Paste the new one in Settings → Notifications, then click Save settings here." },
  forbidden: { title: "Not sending: Telegram refused the messages", fix: "Check the bot and the chat in Telegram, then send a test message here." },
};

const RETRY: Record<string, string> = {
  rate: "Telegram asked it to slow down",
  timeout: "Telegram didn't answer in time",
  dns: "the server can't look up api.telegram.org",
  tls: "the secure connection to Telegram couldn't be verified",
  network: "the server can't reach Telegram",
  server: "Telegram had a problem on its side",
};

function inMinutes(secs: number): string {
  const m = Math.max(1, Math.round(secs / 60));
  return m < 60 ? `${m} min` : `${Math.round(m / 60)} h`;
}

/** What the watcher's sending looks like, in words. Pure; tested. */
export function deliveryView(st: WatchStatus): DeliveryView {
  const d = st.delivery;
  const now = st.now ?? Date.now() / 1000;
  if (st.broken) return { tone: "bad", title: "The watcher can't run", body: st.broken };
  if (st.configError) return { tone: "bad", title: "Its settings can't be read", body: st.configError, fix: "Click Save settings to write them again." };
  if (d.state === "stopped") {
    const known = STOPPED[d.reason ?? ""];
    const s = known ?? STOPPED.forbidden;
    // A known reason is the title already; Telegram's own words help only for the others.
    return { tone: "bad", title: s.title, body: known && d.reason !== "forbidden" ? "" : d.words ?? "", fix: s.fix, testResumes: true };
  }
  if (d.state === "retrying") {
    const why = RETRY[d.reason ?? ""] ?? "sending failed";
    const since = d.since ? ` for ${inMinutes(now - d.since)}` : "";
    const next = d.nextTry && d.nextTry > now ? ` Next try in ${inMinutes(d.nextTry - now)}.` : " It tries again on the next check.";
    const waiting = st.outbox ? ` ${st.outbox} message${st.outbox === 1 ? "" : "s"} waiting; they're sent (marked late) once it works, for up to a day.` : "";
    const fix = d.reason === "dns" || d.reason === "network" || d.reason === "timeout" || d.reason === "tls"
      ? "The server itself must reach api.telegram.org over HTTPS (port 443): check its firewall, DNS and outgoing proxy."
      : undefined;
    return { tone: "warn", title: `Can't send right now: ${why}${since}`, body: `${d.words ?? ""}${next}${waiting}`.trim(), fix };
  }
  if (!st.active) return { tone: "warn", title: "Paused", body: "No checks, no messages, until you resume it." };
  const every = st.interval || 1;
  const pace = every === 1 ? "every minute" : `every ${every} minutes`;
  if (st.lastRun && now - st.lastRun > Math.max(5, every * 3) * 60) {
    return { tone: "bad", title: `No check for ${inMinutes(now - st.lastRun)}`, body: `It should run ${pace}.${st.lastResult ? ` Its last run ended with "${st.lastResult}".` : ""}`, fix: "Click Update to set it up again; if that doesn't help, look at journalctl -u orbital-watch on the server." };
  }
  return { tone: "ok", title: "Watching", body: st.lastSent ? `Checks ${pace}. Last message ${now - st.lastSent < 60 ? "just now" : `${inMinutes(now - st.lastSent)} ago`}.` : `Checks ${pace}. Nothing needed telling yet.` };
}

/** One line of the watcher's log, in words (null for lines not worth showing). Pure; tested. */
export function watchActivity(line: string): { time: string; text: string; tone?: Tone } | null {
  let r: Record<string, unknown>;
  try {
    r = JSON.parse(line);
  } catch {
    return null;
  }
  const time = String(r.time ?? "").replace("T", " ").slice(5, 16);
  const s = (k: string) => String(r[k] ?? "");
  const texts: Record<string, [string, Tone?]> = {
    alert: [`Found ${r.lines ?? ""} problem${r.lines === 1 ? "" : "s"} to report`.replace("  ", " "), "warn"],
    sent: ["Message sent", "ok"],
    test_sent: ["Test message sent", "ok"],
    test_failed: [`Test message failed: ${s("words")}`, "bad"],
    send_failed: [`Couldn't send: ${s("words")}`, "warn"],
    rate_limited: [`Telegram asked to wait ${s("wait")} s`, "warn"],
    stopped: [`Stopped sending: ${s("words")}`, "bad"],
    resumed: ["Sending again (a test message got through)", "ok"],
    delivery_back: ["Telegram reachable again", "ok"],
    chat_moved: ["The group became a supergroup; now using its new id", "ok"],
    message_refused: [`Telegram refused one message: ${s("words")}`, "warn"],
    held_back: ["Held a message back (more than 20 in an hour)", "warn"],
    dropped: [`Gave up on ${s("count")} old message(s)`, "warn"],
    restarted: ["The server restarted", "warn"],
    new_login: ["Reported a sign-in from a new address", "warn"],
    daily: ["Daily summary queued", "ok"],
    ignore_add: [`Ignoring: ${keyLabel(s("key"))}`],
    ignore_remove: [`Watching again: ${keyLabel(s("key"))}`],
    daily_set: [s("at") === "off" ? "Daily summary turned off" : `Daily summary at ${s("at")}`],
    check_failed: [`The ${s("check")} check failed: ${s("error")}`, "warn"],
    config_error: [`Settings unreadable: ${s("error")}`, "bad"],
    state_in_memory: ["The disk is full: keeping its state in memory", "warn"],
    state_not_saved: ["Couldn't save its state", "bad"],
    state_damaged: ["Its state file was damaged and set aside", "warn"],
  };
  const t = texts[s("event")];
  if (!t) return null;
  return { time, text: t[0], tone: t[1] };
}

const KEY = "orbital.serverWatch";

/** Servers (profile id → the Telegram channel its watcher uses) whose watcher is on. */
export const useWatched = create<{ byProfile: Record<string, string>; note(profileId: string, channelId: string | null): void }>((set, get) => ({
  byProfile: (() => {
    try {
      const v = JSON.parse(localStorage.getItem(KEY) ?? "{}");
      return v && typeof v === "object" && !Array.isArray(v) ? v : {};
    } catch {
      return {};
    }
  })(),
  note(profileId, channelId) {
    const cur = get().byProfile;
    if ((cur[profileId] ?? null) === channelId) return;
    const next = { ...cur };
    if (channelId) next[profileId] = channelId;
    else delete next[profileId];
    try {
      localStorage.setItem(KEY, JSON.stringify(next));
    } catch {
      /* this run only */
    }
    set({ byProfile: next });
  },
}));

/** A problem's key in words: "cert:old.example.com" → "Certificate old.example.com". Pure; tested. */
export function keyLabel(key: string): string {
  const [kind, ...rest] = key.split(":");
  const what = rest.join(":");
  const names: Record<string, string> = { disk: "Disk", inode: "Files on", memory: "Memory", load: "Load", service: "Service", stopped: "Not running:", firewall: "Firewall", container: "Container", cert: "Certificate", backup: "Backup", config: "Config of", smart: "Disk health", weberrors: "Web server errors:" };
  return `${names[kind] ?? kind}${what ? ` ${what.replace(/\.service$/, "")}` : ""}`;
}

/** The channel to leave out of this computer's alerts about a server: its own watcher sends there. */
export function skipFor(profileId: string): string[] {
  const c = useWatched.getState().byProfile[profileId];
  return c ? [c] : [];
}

/** The channel to leave out for this server, from its status: only while the watcher is on. Pure; tested. */
export function watchedChannel(st: WatchStatus): string | null {
  return st.installed && st.active && !st.broken ? st.channelId : null;
}
