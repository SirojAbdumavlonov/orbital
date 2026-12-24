import { useLiveMetrics } from "../lib/liveMetrics";
import { Activity, ChevronLeft, ChevronRight, EyeOff, HeartPulse, History, LucideIcon, PackageCheck, ShieldCheck, SlidersHorizontal, Undo2 } from "lucide-react";
import { ReactNode, useCallback, useEffect, useRef, useState } from "react";
import { openContextMenu, openMenuFrom, TearGhost, useMenuOpen } from "./ContextMenu";
import { Animated, LiveNumber } from "./ui";
import { api, CheckStatus, Profile } from "../lib/api";
import { activityBounds } from "../lib/activityRange";
import { useFleet } from "../lib/fleet";
import { assess, useFailed } from "../lib/health";
import { HomeCard, orderedCards, useHomeCards } from "../lib/homeCards";
import { useSettings } from "../lib/settings";
import { useTearOff } from "../lib/tearOff";
import { useUptimeEvents } from "../lib/uptime";
import { isSsh, SessionState, useStore } from "../store";

/** More than this many entries in a day is shown as "500+". */
const MOST = 500;

/**
 * Home, across every server: what needs a look, and a click to get there.
 * Health, updates and certificates come from connected servers; uptime checks
 * and the activity log work with none connected.
 */
export function HomeSummary({ list, live }: { list: Profile[]; live: Record<string, SessionState> }) {
  const failed = useFailed();
  const samples = useLiveMetrics();
  const th = useSettings((x) => x.thresholds);
  const fleet = useFleet();
  const [checks, setChecks] = useState<CheckStatus[] | null>(null);
  const [today, setToday] = useState<number | null>(null);
  const loadChecks = useCallback(() => { api.listUptime().then(setChecks, () => {}); }, []);
  useEffect(() => {
    loadChecks();
    api.auditQuery({ ...activityBounds("today", "", ""), hideRoutine: true, limit: MOST }).then((r) => setToday(r.length), () => {});
  }, [loadChecks]);
  useUptimeEvents(loadChecks);

  const connected = list.filter((p) => live[p.id] && isSsh(live[p.id]));
  const troubled = connected.filter((p) => {
    const s = live[p.id];
    const level = assess(samples.by[s.info.id]?.slice(-1)[0], failed.bySession[s.info.id], failed.containers[s.info.id], th).level;
    return level === "warn" || level === "bad";
  });
  const checked = connected.filter((p) => fleet.updates[p.id]);
  const waiting = checked.filter((p) => fleet.updates[p.id].count > 0 || fleet.updates[p.id].reboot);
  const updates = checked.reduce((n, p) => n + fleet.updates[p.id].count, 0);
  const security = checked.reduce((n, p) => n + fleet.updates[p.id].security, 0);
  const certs = connected.filter((p) => fleet.certs[p.id]?.length);
  const expiring = certs.reduce((n, p) => n + fleet.certs[p.id].length, 0);
  const active = (checks ?? []).filter((c) => !c.check.paused);
  const down = active.filter((c) => c.state === "down").length;
  const up = active.filter((c) => c.state === "up").length;

  const go = (p: Profile, tool?: string) => {
    const st = useStore.getState();
    const sid = live[p.id].info.id;
    st.setActive(sid);
    if (tool) st.openTool(sid, tool);
    else st.setTab(sid, "monitor");
  };
  const page = (view: "uptime" | "activity") => useStore.getState().setGlobalView(view);
  const none = connected.length === 0;

  const { order, hidden, move } = useHomeCards();
  const shown = orderedCards(order).filter((c) => !hidden.includes(c));
  // A card dropped on another goes there; it never leaves the page.
  const drag = useTearOff(".home-summary", null, "y", (id, over, after) => move(id as HomeCard, over as HomeCard, after));

  /** Green once we know there is nothing to do. */
  const calm = (known: boolean, count: number) => (known && count === 0 ? "ok" : "");

  const tile: Record<HomeCard, () => ReactNode> = {
    attention: () => (
      <Tile
        icon={HeartPulse} label="Need attention" tone={troubled.length ? "bad" : calm(!none, 0)}
        value={none ? "–" : <LiveNumber value={troubled.length} />}
        note={none ? "Connect a server to see" : troubled.length ? troubled[0].name : "All connected are fine"}
        onClick={troubled.length ? () => go(troubled[0]) : undefined}
      />
    ),
    updates: () => (
      <Tile
        icon={PackageCheck} label="Updates waiting" tone={security ? "warn" : calm(checked.length > 0, waiting.length)}
        value={checked.length ? <LiveNumber value={updates} /> : "–"}
        note={!checked.length ? "Not checked yet" : security ? `${security} for security` : waiting.length ? waiting[0].name : "Up to date"}
        onClick={waiting.length ? () => go(waiting[0], "updates") : undefined}
      />
    ),
    certificates: () => (
      <Tile
        icon={ShieldCheck} label="Certificates expiring" tone={expiring ? "warn" : calm(!none, expiring)}
        value={none ? "–" : <LiveNumber value={expiring} />}
        note={certs.length ? certs[0].name : "In the next 21 days"}
        onClick={certs.length ? () => go(certs[0], "certbot") : undefined}
      />
    ),
    uptime: () => (
      <Tile
        icon={Activity} label="Uptime checks" tone={down ? "bad" : up ? "ok" : ""}
        value={!active.length ? "–" : down ? `${down} down` : `${up} up`}
        note={active.length ? `${active.length} watched` : "Add a check"}
        onClick={() => page("uptime")}
      />
    ),
    changes: () => (
      <Tile
        icon={History} label="Changes today" tone=""
        value={today === null ? "–" : today >= MOST ? `${MOST}+` : <LiveNumber value={today} />}
        note="In the activity log"
        onClick={() => page("activity")}
      />
    ),
  };
  if (!shown.length) return null;
  return (
    <Animated className="home-summary" data-n={shown.length}>
      {shown.map((id) => {
        const over = drag.ghost?.over?.id === id ? (drag.ghost.over.after ? "drop-after" : "drop-before") : "";
        const i = shown.indexOf(id);
        return (
          <div key={id} className={`home-card ${drag.ghost?.id === id ? "dragging" : ""} ${over}`} data-tear-id={id} data-order-group="home-cards" data-order-dir="x" {...drag.handlers}
            onContextMenu={(e) => openContextMenu(e, [
              ...(i > 0 ? [{ label: "Move left", icon: ChevronLeft, run: () => move(id, shown[i - 1], false) }] : []),
              ...(i < shown.length - 1 ? [{ label: "Move right", icon: ChevronRight, run: () => move(id, shown[i + 1], true) }] : []),
              { label: "Hide this card", icon: EyeOff, run: () => useHomeCards.getState().toggle(id) },
            ])}>
            {tile[id]()}
          </div>
        );
      })}
      <TearGhost ghost={drag.ghost} label={drag.ghost ? CARD_NAMES[drag.ghost.id as HomeCard] : ""} />
    </Animated>
  );
}

const CARD_NAMES: Record<HomeCard, string> = {
  attention: "Need attention", updates: "Updates waiting", certificates: "Certificates expiring", uptime: "Uptime checks", changes: "Changes today",
};

/** Which cards Home shows, beside its other buttons: the way back for a hidden one. */
export function HomeCardsButton() {
  const { order, hidden } = useHomeCards();
  const ref = useRef<HTMLButtonElement>(null);
  const open = useMenuOpen(ref);
  return (
    <button ref={ref} className="icon-btn" aria-label="Choose the cards" title="Choose the cards shown here. Drag a card to move it." aria-haspopup="menu" aria-expanded={open}
      onClick={(e) => openMenuFrom(e.currentTarget, [
        ...orderedCards(order).map((id) => ({ label: CARD_NAMES[id], on: !hidden.includes(id), run: () => useHomeCards.getState().toggle(id) })),
        ...(order.length || hidden.length ? ["separator" as const, { label: "Show all, usual order", icon: Undo2, run: () => useHomeCards.getState().reset() }] : []),
      ])}>
      <SlidersHorizontal size={14} />
    </button>
  );
}

function Tile({ icon: Icon, label, value, note, tone, onClick }: { icon: LucideIcon; label: string; value: ReactNode; note: string; tone: "" | "ok" | "warn" | "bad" | string; onClick?: () => void }) {
  return (
    <button className={`home-tile ${tone}`} aria-disabled={!onClick} onClick={onClick}>
      <span className="home-tile-head"><Icon size={13} /><small>{label}</small></span>
      <b>{value}</b>
      <small>{note}</small>
    </button>
  );
}
