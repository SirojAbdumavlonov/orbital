import { ArrowLeft, ArrowRight } from "lucide-react";
import { useEffect, useRef } from "react";
import { SWIPE_CHIP } from "../lib/navigation";
import type { Chip } from "../lib/swipe";

/**
 * The arrow at the window's edge that follows a Back/Forward swipe. It is moved by hand
 * (no React state), so it keeps up with the fingers; on release CSS eases it away.
 */
export function SwipeChip() {
  const el = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const show = (e: Event) => {
      const chip = (e as CustomEvent<Chip | null>).detail;
      const node = el.current;
      if (!node) return;
      if (!chip) {
        node.classList.add("leaving");
        node.style.transform = "";
        node.style.opacity = "";
        return;
      }
      node.classList.remove("leaving");
      node.dataset.side = chip.side < 0 ? "back" : "forward";
      node.classList.toggle("armed", chip.armed);
      node.style.transform = `translate3d(${-chip.side * chip.offset}px, 0, 0)`;
      node.style.opacity = String(Math.min(1, chip.offset / 24));
    };
    window.addEventListener(SWIPE_CHIP, show);
    return () => window.removeEventListener(SWIPE_CHIP, show);
  }, []);
  return (
    <div className="swipe-chip leaving" ref={el} data-side="back" aria-hidden>
      <span className="swipe-fill" />
      <ArrowLeft className="swipe-back" size={18} />
      <ArrowRight className="swipe-forward" size={18} />
    </div>
  );
}
