import { X } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { cardPlace, FINDERS, Go, useTour, Box } from "../lib/tour";
import { reducedMotion } from "../lib/settings";
import { useStore } from "../store";

let closing = false;

/** Applies a step's `go`: open the place the step is about. */
function arrive(go: Go | undefined) {
  if (!go) return;
  const st = useStore.getState();
  const sid = st.active && st.sessions[st.active] ? st.active : Object.values(st.sessions).find((s) => !s.lost)?.info.id;
  if (go.closeDialogs && document.querySelector("[role=dialog]:not(.tour-card)")) {
    // The same Escape a person would press; our own key handler ignores it.
    closing = true;
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    (document.activeElement as HTMLElement | null)?.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    closing = false;
  }
  if (go.page) { st.setGlobalView(go.page === "handbook" ? "handbook" : go.page); return; }
  if (!sid) return;
  if (st.globalView) st.setGlobalView(null);
  if (st.active !== sid) st.setActive(sid);
  if (go.tab) st.setTab(sid, go.tab);
  if (go.tool) st.openTool(sid, go.tool);
  if (go.addServer) st.setEditing("new");
  if (go.addTab) requestAnimationFrame(() => (FINDERS.tabAdd() as HTMLElement | null)?.click());
}

/** Rings the control a tour step is about and explains it. Clicks go through to the page. */
export function TourOverlay() {
  const { guide, index, go, stop } = useTour();
  const [box, setBox] = useState<Box | null>(null);
  const [missing, setMissing] = useState(false);
  const step = guide?.steps[index];
  const card = useRef<HTMLDivElement>(null);
  // The card is shown once its control is found, never in the middle first. After that,
  // a new step glides the ring and the card to their next place instead of jumping.
  const [seen, setSeen] = useState(false);
  const [armed, setArmed] = useState(false);
  const lastPos = useRef<{ left: number; top: number } | null>(null);

  // Go where the step is, then look for its control for a couple of seconds.
  useEffect(() => {
    if (!guide || !step) return;
    // The old ring stays until the new control is found, so it can glide there.
    setMissing(false);
    arrive(step.go);
    // "page" means the screen itself: nothing to ring, the card waits in the corner.
    if (!step.target || step.target === "page") { setBox(null); return; }
    let alive = true;
    const find = FINDERS[step.target];
    const started = Date.now();
    // A control that is still sliding or fading in is not ringed until it has held
    // still for a few frames (or 700 ms passed), then the ring follows it every frame.
    let stillSince = 0;
    let last = "";
    let shown = false;
    let foundAt = 0;
    let lastEl: Element | null = null;
    const tick = () => {
      if (!alive) return;
      const el = find();
      const r = el?.getBoundingClientRect();
      if (el && r && r.width > 0 && r.height > 0) {
        // A different element (the finder matched another one first) starts the wait over.
        if (el !== lastEl) {
          lastEl = el; foundAt = Date.now(); stillSince = foundAt; shown = false;
          el.scrollIntoView({ block: "nearest", behavior: reducedMotion() ? "auto" : "smooth" });
        }
        const next = { x: r.left, y: r.top, w: r.width, h: r.height };
        const sig = `${next.x}|${next.y}|${next.w}|${next.h}`;
        // Still sliding or fading in (the control or a dialog around it)? Then it isn't there yet.
        const animating = document.getAnimations().some((a) => {
          const t = (a.effect as KeyframeEffect | null)?.target;
          return a.playState === "running" && !!t && t.contains(el) && !t.closest(".tour");
        });
        if (sig !== last || animating) stillSince = Date.now();
        last = sig;
        if (shown || Date.now() - stillSince >= 200 || Date.now() - foundAt > 900) {
          shown = true;
          setBox((b) => (b && b.x === next.x && b.y === next.y && b.w === next.w && b.h === next.h ? b : next));
          setMissing(false);
        }
      } else if (Date.now() - started > 2000) {
        setBox(null);
        setMissing(true);
      }
      raf = requestAnimationFrame(tick);
    };
    let raf = requestAnimationFrame(tick);
    return () => { alive = false; cancelAnimationFrame(raf); };
  }, [guide?.id, index]);

  const onPage = step?.target === "page";
  const noTarget = !!step && !step.target;
  // Looking for the control: keep the card where it was, or hide it the very first time.
  const waiting = !!step && !onPage && !noTarget && !box && !missing;
  const hidden = waiting && !seen;
  // The first placement happens without transitions; they switch on two frames later.
  useEffect(() => {
    if (!guide) { setSeen(false); setArmed(false); return; }
    if (hidden) return;
    setSeen(true);
    let b = 0;
    const a = requestAnimationFrame(() => { b = requestAnimationFrame(() => setArmed(true)); });
    return () => { cancelAnimationFrame(a); cancelAnimationFrame(b); };
  }, [guide?.id, hidden]);

  useEffect(() => {
    if (!guide) return;
    const key = (e: KeyboardEvent) => {
      if (closing) return;
      if (e.key === "Escape") { e.preventDefault(); stop(); }
      else if (e.key === "ArrowRight" && !(e.target as Element | null)?.closest?.("input, textarea, select")) go(1);
      else if (e.key === "ArrowLeft" && !(e.target as Element | null)?.closest?.("input, textarea, select")) go(-1);
    };
    window.addEventListener("keydown", key, true);
    return () => window.removeEventListener("keydown", key, true);
  }, [guide?.id]);

  useLayoutEffect(() => { card.current?.focus({ preventScroll: true }); }, [index, guide?.id]);

  if (!guide || !step) { lastPos.current = null; return null; }
  const view = { w: window.innerWidth, h: window.innerHeight };
  const place = onPage ? { left: view.w - 340 - 20, top: view.h - 200 - 20 } : waiting && lastPos.current ? lastPos.current : cardPlace(box, view);
  if (!hidden) lastPos.current = { left: place.left, top: place.top };
  const last = index === guide.steps.length - 1;
  const pad = 5;
  return (
    <div className={`tour ${armed ? "glide" : ""}`} role="presentation">
      {onPage ? null : box ? <div className="tour-ring" style={{ left: box.x - pad, top: box.y - pad, width: box.w + pad * 2, height: box.h + pad * 2 }} /> : <div className="tour-dim" />}
      <div ref={card} tabIndex={-1} className={`tour-card ${hidden ? "wait" : ""}`} role="dialog" aria-label={guide.title} style={{ left: place.left, top: place.top }}>
        <div className="tour-head">
          <span className="faint">{guide.title} · {index + 1} of {guide.steps.length}</span>
          <button className="icon-btn" aria-label="End the tour" title="End the tour (Esc)" onClick={stop}><X size={14} /></button>
        </div>
        <b>{step.title}</b>
        <p>{step.body}</p>
        {missing && <p className="tour-missing">This isn't on screen right now. {step.go ? "Try the step again, or " : ""}go on and come back to it.</p>}
        <div className="tour-foot">
          <div className="tour-dots" aria-hidden>{guide.steps.map((_, i) => <span key={i} className={i === index ? "on" : i < index ? "done" : ""} />)}</div>
          <span className="spacer" />
          <button className="btn" disabled={index === 0} onClick={() => go(-1)}>Back</button>
          <button className="btn primary" onClick={() => go(1)}>{last ? "Done" : "Next"}</button>
        </div>
      </div>
    </div>
  );
}
