import { create } from "zustand";

// A guided tour dims nothing it doesn't have to: it draws a ring around a real
// control and explains it in a sentence, one step at a time. Controls are found
// by name (FINDERS), so a guide never holds a selector of its own and a test can
// check that every step points at something we know how to find.

export type FinderKey =
  | "addServer" | "serverList" | "home" | "settingsNav" | "activityNav" | "snippetsNav"
  | "tabs" | "tabAdd" | "tabFiles" | "tabMonitor" | "tabTerminal" | "tabServices" | "tabActivity" | "tabAlerts" | "tabDocker" | "tabNginx"
  | "dialog" | "dialogSearch" | "filesList" | "editor" | "help" | "page";

const visible = (e: Element | null | undefined): Element | null => (e instanceof HTMLElement && e.offsetParent !== null ? e : null);
const first = (sel: string) => visible([...document.querySelectorAll(sel)].find((e) => visible(e)));
const byText = (sel: string, re: RegExp) => visible([...document.querySelectorAll(sel)].find((e) => visible(e) && re.test(e.textContent ?? "")));
const tab = (re: RegExp) => byText("[role=tab]:not(.over)", re);

export const FINDERS: Record<FinderKey, () => Element | null> = {
  addServer: () => first('button[aria-label="Add server"]'),
  serverList: () => first(".sidebar .server"),
  home: () => byText(".sidebar .nav-item", /^\s*Home/),
  settingsNav: () => byText(".sidebar .nav-item", /Settings/),
  activityNav: () => byText(".sidebar .nav-item", /Activity log/),
  snippetsNav: () => byText(".sidebar .nav-item", /Snippets/),
  tabs: () => first("nav.tabs"),
  tabAdd: () => first(".tab-add"),
  tabFiles: () => tab(/^\s*Files/),
  tabMonitor: () => tab(/^\s*Monitor/),
  tabTerminal: () => tab(/^\s*Terminal/),
  tabServices: () => tab(/^\s*Services/),
  tabActivity: () => tab(/^\s*Activity/),
  tabAlerts: () => tab(/Server alerts/),
  tabDocker: () => tab(/^\s*Docker/),
  tabNginx: () => tab(/Nginx/i),
  dialog: () => first("[role=dialog]"),
  dialogSearch: () => first("[role=dialog] input"),
  filesList: () => first(".files .list, .files [role=listbox]"),
  editor: () => first(".files > .editor, .drawer"),
  help: () => first('.sidebar [data-nav="more"]'),
  page: () => first(".main .scroll, .main .view"),
};

/** Where to be before a step is shown. Applied by the overlay (needs the store). */
export interface Go {
  /** A fixed tab of the server in view. */
  tab?: "files" | "monitor" | "terminal" | "services" | "activity";
  /** A tool tab, opened from the + menu's list. */
  tool?: string;
  /** A global page. */
  page?: "settings" | "activity" | "snippets" | "uptime" | "domains" | "help" | "handbook";
  /** Open the + (Add a tab) dialog. */
  addTab?: boolean;
  /** Open the new-server form. */
  addServer?: boolean;
  /** Close any dialog first. */
  closeDialogs?: boolean;
}

export interface TourStep {
  title: string;
  body: string;
  /** The control to ring; none = a card in the middle. */
  target?: FinderKey;
  go?: Go;
}

export interface Guide {
  id: string;
  title: string;
  summary: string;
  /** Needs a connected SSH server to show anything real. */
  needsServer: boolean;
  steps: TourStep[];
}

interface TourState {
  guide: Guide | null;
  index: number;
  start(g: Guide): void;
  go(delta: number): void;
  jump(i: number): void;
  stop(): void;
}

export const useTour = create<TourState>((set, get) => ({
  guide: null,
  index: 0,
  start: (guide) => set({ guide, index: 0 }),
  go: (d) => {
    const { guide, index } = get();
    if (!guide) return;
    const next = index + d;
    if (next < 0) return;
    if (next >= guide.steps.length) return set({ guide: null, index: 0 });
    set({ index: next });
  },
  jump: (index) => set({ index }),
  stop: () => set({ guide: null, index: 0 }),
}));

export interface Box { x: number; y: number; w: number; h: number }

/** Where to put the card: below the ring if there's room, else above, else centred. Pure; tested. */
export function cardPlace(box: Box | null, view: { w: number; h: number }, card = { w: 340, h: 190 }): { left: number; top: number; centred: boolean } {
  if (!box) return { left: Math.round((view.w - card.w) / 2), top: Math.round((view.h - card.h) / 3), centred: true };
  const clampX = (x: number) => Math.max(12, Math.min(view.w - card.w - 12, x));
  const below = box.y + box.h + 14;
  if (below + card.h <= view.h - 12) return { left: clampX(box.x), top: below, centred: false };
  const above = box.y - card.h - 14;
  if (above >= 12) return { left: clampX(box.x), top: above, centred: false };
  // A big control: the card sits over its lower part.
  return { left: clampX(box.x + 16), top: Math.max(12, view.h - card.h - 24), centred: false };
}
