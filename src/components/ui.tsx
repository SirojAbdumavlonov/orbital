import { X } from "lucide-react";
import NumberFlow from "@number-flow/react";
import * as Dialog from "@radix-ui/react-dialog";
import { ReactNode, useEffect, useState, useId } from "react";
import { useAutoAnimate } from "@formkit/auto-animate/react";
import { create } from "zustand";
import { reducedMotion, useSettings } from "../lib/settings";

/**
 * A dialog, built on Radix Dialog: focus stays inside while it is open, Esc and
 * a click outside close it (when `onClose` is given), and screen readers get
 * its title and description.
 */
/** `keepOnOutsideClick`: for multi-step dialogs, where a stray click shouldn't throw the progress away. */
export function Modal(props: { title: string; subtitle?: ReactNode; children: ReactNode; footer?: ReactNode; wide?: boolean; onClose?: () => void; keepOnOutsideClick?: boolean }) {
  return (
    <Dialog.Root open onOpenChange={(open) => !open && props.onClose?.()}>
      <Dialog.Portal>
        <Dialog.Overlay className="scrim">
          <Dialog.Content
            className={`modal ${props.wide ? "wide" : ""}`}
            {...(props.subtitle ? {} : { "aria-describedby": undefined })}
            onEscapeKeyDown={(e) => !props.onClose && e.preventDefault()}
            onPointerDownOutside={(e) => (!props.onClose || props.keepOnOutsideClick) && e.preventDefault()}
          >
            <div className="modal-head">
              <Dialog.Title asChild><h2>{props.title}</h2></Dialog.Title>
              {props.subtitle && <Dialog.Description asChild><p>{props.subtitle}</p></Dialog.Description>}
            </div>
            <div className="modal-body">{props.children}</div>
            {props.footer && <div className="modal-foot">{props.footer}</div>}
          </Dialog.Content>
        </Dialog.Overlay>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

// ---- promise-based confirmation dialog ----
interface ConfirmReq {
  title: string;
  body?: ReactNode;
  confirmLabel: string;
  danger?: boolean;
  /** User must type this to enable the button (for irreversible actions). */
  requireText?: string;
  resolve: (ok: boolean) => void;
}
const useConfirmStore = create<{ req: ConfirmReq | null; set: (r: ConfirmReq | null) => void }>((set) => ({
  req: null,
  set: (req) => set({ req }),
}));

export function confirm(req: Omit<ConfirmReq, "resolve">): Promise<boolean> {
  return new Promise((resolve) => useConfirmStore.getState().set({ ...req, resolve }));
}

export function ConfirmHost() {
  const { req, set } = useConfirmStore();
  const [typed, setTyped] = useState("");
  useEffect(() => setTyped(""), [req]);
  if (!req) return null;
  const done = (ok: boolean) => {
    req.resolve(ok);
    set(null);
  };
  const blocked = !!req.requireText && typed !== req.requireText;
  return (
    <Modal
      title={req.title}
      onClose={() => done(false)}
      footer={
        <>
          <button className="btn" onClick={() => done(false)}>Cancel</button>
          <button className={`btn ${req.danger ? "danger" : "primary"}`} disabled={blocked} autoFocus={!req.requireText} onClick={() => done(true)}>
            {req.confirmLabel}
          </button>
        </>
      }
    >
      {req.body && <div className="muted" style={{ whiteSpace: "pre-line" }}>{req.body}</div>}
      {req.requireText && (
        <label className="field">
          <span>Type <b className="mono">{req.requireText}</b> to confirm</span>
          <input className="input mono" autoFocus value={typed} onChange={(e) => setTyped(e.target.value)} onKeyDown={(e) => e.key === "Enter" && !blocked && done(true)} />
        </label>
      )}
    </Modal>
  );
}

export function Sparkline({ values, max = 100, width = 96, height = 22, fluid, tone = "var(--amber)" }: { values: number[]; max?: number; width?: number; height?: number; fluid?: boolean; /** The line's colour: a CSS variable. */ tone?: string }) {
  const fade = useId();
  const size = fluid ? { width: "100%", height, viewBox: `0 0 ${width} ${height}`, preserveAspectRatio: "none" } : { width, height };
  if (values.length < 2) return <svg {...size} aria-hidden />;
  const m = Math.max(max, ...values, 1);
  const step = width / (values.length - 1);
  const pts = values.map((v, i) => `${(i * step).toFixed(1)},${(height - 2 - (v / m) * (height - 4)).toFixed(1)}`);
  return (
    <svg {...size} aria-hidden>
      <defs>
        <linearGradient id={fade} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" style={{ stopColor: tone, stopOpacity: 0.3 }} />
          <stop offset="1" style={{ stopColor: tone, stopOpacity: 0 }} />
        </linearGradient>
      </defs>
      <polygon points={`0,${height} ${pts.join(" ")} ${width},${height}`} fill={`url(#${fade})`} />
      <polyline points={pts.join(" ")} fill="none" style={{ stroke: tone }} strokeWidth="1.75" strokeLinejoin="round" vectorEffect="non-scaling-stroke" />
    </svg>
  );
}

/** A share as a ring, filled clockwise from the top; the number is drawn beside it by the caller. */
export function Ring({ value, tone, size = 44 }: { value: number; tone: "ok" | "warn" | "bad"; size?: number }) {
  const r = (size - 6) / 2;
  const c = 2 * Math.PI * r;
  return (
    <svg className={`ring ${tone}`} width={size} height={size} viewBox={`0 0 ${size} ${size}`} aria-hidden>
      <circle className="ring-track" cx={size / 2} cy={size / 2} r={r} />
      <circle className="ring-fill" cx={size / 2} cy={size / 2} r={r} strokeDasharray={c} strokeDashoffset={c * (1 - Math.min(100, Math.max(0, value)) / 100)} transform={`rotate(-90 ${size / 2} ${size / 2})`} />
    </svg>
  );
}

export function StateDot({ state, label, nonzero }: { state: string; label?: string; nonzero?: boolean }) {
  return (
    <span className={`state ${state} ${nonzero ? "nonzero" : ""}`}>
      <i />
      {label ?? state}
    </span>
  );
}

export function Bar({ value, cache, hot }: { value: number; cache?: number; hot?: boolean }) {
  return (
    <div className={`bar ${hot ? "hot" : ""}`}>
      <i style={{ width: `${Math.min(100, Math.max(0, value))}%` }} />
      {cache != null && <i className="cache" style={{ width: `${Math.min(100, Math.max(0, cache))}%` }} />}
    </div>
  );
}

/** Closes a detail panel; Esc does the same unless a dialog is open or the user is typing. */
export function DrawerClose({ onClose }: { onClose: () => void }) {
  useEffect(() => {
    const h = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || document.querySelector(".modal")) return;
      if ((e.target as Element).closest?.("input, textarea, select, .monaco-editor, .xterm")) return;
      onClose();
    };
    window.addEventListener("keydown", h);
    return () => window.removeEventListener("keydown", h);
  }, [onClose]);
  return (
    <button className="icon-btn drawer-close" aria-label="Close details" title="Close (Esc)" onClick={onClose}>
      <X size={14} />
    </button>
  );
}

/** --dur-slow and --ease-out; NumberFlow takes most of a second by itself. */
const ROLL = { duration: 250, easing: "cubic-bezier(.23,1,.32,1)" };

/** A live number that rolls to its new value (NumberFlow). Shows "—" while unknown. */
export function LiveNumber({ value, decimals = 0, suffix }: { value: number | null | undefined; decimals?: number; suffix?: string }) {
  // Settings → Motion decides, not only the system's preference (NumberFlow's default).
  useSettings((x) => x.motion);
  if (value == null || !Number.isFinite(value)) return <>—</>;
  return <NumberFlow value={value} format={{ minimumFractionDigits: decimals, maximumFractionDigits: decimals }} suffix={suffix} transformTiming={ROLL} spinTiming={ROLL} opacityTiming={ROLL} animated={!reducedMotion()} respectMotionPreference={false} willChange />;
}

/** auto-animate for one list, off when Settings or the system ask for less motion. */
function useListMotion<T extends HTMLElement>() {
  const [ref, enable] = useAutoAnimate<T>({ duration: 165 /* a new row takes half as long again: --dur-slow */, easing: "cubic-bezier(.23,1,.32,1)" });
  const motion = useSettings((x) => x.motion);
  useEffect(() => { enable(!reducedMotion()); }, [motion, enable]);
  return ref;
}

/**
 * A table body whose rows slide in, out and into their new place instead of
 * jumping (auto-animate; off when the system asks for reduced motion).
 * For lists that change a row at a time, not ones that reshuffle every second.
 */
export function Rows({ children }: { children: ReactNode }) {
  const ref = useListMotion<HTMLTableSectionElement>();
  return <tbody ref={ref}>{children}</tbody>;
}

/** Grey shimmering lines where content is about to appear. */
export function Skeleton({ rows = 5, className = "" }: { rows?: number; className?: string }) {
  return (
    <div className={`skeleton-block ${className}`} aria-busy="true" aria-label="Loading">
      {Array.from({ length: rows }, (_, i) => (
        <div key={i} className="skeleton-row">
          <span className="skeleton" style={{ width: `${28 + ((i * 37) % 30)}%` }} />
          <span className="skeleton" style={{ width: `${14 + ((i * 23) % 16)}%` }} />
          <span className="skeleton" style={{ width: `${10 + ((i * 13) % 12)}%` }} />
        </div>
      ))}
    </div>
  );
}

/** A plain block whose children animate in, out and when they move (auto-animate). */
export function Animated({ children, className, as = "div", ...data }: { children: ReactNode; className?: string; as?: "div" | "ul"; [data: `data-${string}`]: string | number }) {
  const ref = useListMotion<HTMLElement>();
  const Tag = as as "div";
  return <Tag ref={ref as React.Ref<HTMLDivElement>} className={className} {...data}>{children}</Tag>;
}
