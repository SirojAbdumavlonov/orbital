import { create } from "zustand";
import { useStore } from "../store";
import type { FeedbackKind } from "./api";
import { addReport, crashReport } from "./crash";

// The Feedback page's draft, apart from the page itself: other places fill it
// in (a change in Changes, a page that crashed) without loading the page.

export const MAX_MESSAGE = 4000;

/** The parts of Orbital people usually write about; a change from the Changes page adds its own. */
export const FEEDBACK_AREAS = [
  "Orbital in general", "Connecting and servers", "Files", "Editor and safe save", "Terminal", "Monitor", "Services",
  "Docker", "Moving containers", "Nginx and websites", "HTTPS certificates", "Domains (DNS)", "Databases",
  "Firewall and security", "Users and SSH keys", "Cron", "Logs", "Port forwarding", "Deploy", "Uptime",
  "AI agent (Telegram)", "Snippets", "Updates and installing", "Something else",
];

interface Draft {
  kind: FeedbackKind;
  about: string;
  message: string;
  contact: string;
  set(p: Partial<Omit<Draft, "set">>): void;
}

/** The draft survives switching pages while Orbital is open. */
export const useFeedbackDraft = create<Draft>((set) => ({
  kind: "idea",
  about: FEEDBACK_AREAS[0],
  message: "",
  contact: "",
  set: (p) => set(p),
}));

/** Opens the Feedback page about one thing (a change from the Changes page, say). */
export function feedbackAbout(about: string, kind: FeedbackKind = "idea") {
  useFeedbackDraft.getState().set({ about: about.slice(0, 80), kind });
  useStore.getState().setGlobalView("feedback");
}

/** Opens the Feedback page with a report about a crashed page. Nothing is sent until the user clicks Send there. */
export function reportCrash(page: string, error: unknown) {
  const draft = useFeedbackDraft.getState();
  draft.set({ message: addReport(draft.message, crashReport(page, error), MAX_MESSAGE) });
  feedbackAbout(`Crash: ${page}`, "problem");
}
