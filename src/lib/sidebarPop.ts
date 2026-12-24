import { useEffect, useRef, useState } from "react";

/**
 * A panel opened from a sidebar item. It sits beside the sidebar, which clips
 * whatever leaves it, so draw it on <body> with `style={at()}`. A click
 * elsewhere and Escape close it.
 */
export function useSidebarPop() {
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const pop = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const away = (e: MouseEvent) => ![box.current, pop.current].some((el) => el?.contains(e.target as Node)) && setOpen(false);
    const esc = (e: KeyboardEvent) => e.key === "Escape" && setOpen(false);
    document.addEventListener("mousedown", away);
    document.addEventListener("keydown", esc);
    return () => {
      document.removeEventListener("mousedown", away);
      document.removeEventListener("keydown", esc);
    };
  }, [open]);
  const at = () => {
    const button = box.current?.getBoundingClientRect();
    const side = box.current?.closest(".sidebar")?.getBoundingClientRect();
    return button && side ? { left: side.right + 8, bottom: window.innerHeight - button.bottom } : undefined;
  };
  return { open, setOpen, box, pop, at };
}
