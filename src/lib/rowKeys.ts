import { useEffect } from "react";

/** Rows that do something when clicked; the views only need the class. */
const ROWS = "tr.click, .sidebar .server";

/** Where a key moves in a list of `count` rows, or null when it isn't a moving key. */
export function nextRow(key: string, at: number, count: number): number | null {
  if (count < 1) return null;
  switch (key) {
    case "ArrowDown": return Math.min(count - 1, at + 1);
    case "ArrowUp": return Math.max(0, at - 1);
    case "Home": return 0;
    case "End": return count - 1;
    default: return null;
  }
}

/** The one row Tab stops at: the one in use, else the selected one, else the first. */
export function tabStop(rows: { focused: boolean; selected: boolean }[]): number {
  const focused = rows.findIndex((r) => r.focused);
  return focused >= 0 ? focused : Math.max(0, rows.findIndex((r) => r.selected));
}

const listOf = (row: Element) => row.closest("table, .sidebar-scroll");
const shown = (list: Element) => [...list.querySelectorAll<HTMLElement>(ROWS)].filter((r) => r.offsetParent !== null && listOf(r) === list);

function setStops(rows: HTMLElement[]) {
  const stop = tabStop(rows.map((r) => ({ focused: r === document.activeElement, selected: r.matches(".sel, .active") })));
  rows.forEach((r, i) => {
    const v = i === stop ? "0" : "-1";
    if (r.getAttribute("tabindex") !== v) r.setAttribute("tabindex", v);
  });
}

/**
 * Makes every clickable row work from the keyboard: Tab reaches the list once,
 * arrows, Home and End move between rows, Enter or Space does what a click does.
 * Buttons inside a row keep their own keys.
 */
export function useRowKeys() {
  useEffect(() => {
    let frame = 0;
    const run = () => {
      frame = 0;
      const lists = new Set<Element>();
      document.querySelectorAll(ROWS).forEach((r) => { const l = listOf(r); if (l) lists.add(l); });
      lists.forEach((l) => setStops(shown(l)));
      // A row that stopped being clickable isn't a stop any more.
      document.querySelectorAll("tr[tabindex]:not(.click)").forEach((r) => r.removeAttribute("tabindex"));
    };
    const schedule = () => {
      frame ||= requestAnimationFrame(run);
    };
    const onKey = (e: KeyboardEvent) => {
      const row = e.target;
      if (!(row instanceof HTMLElement) || !row.matches(ROWS) || e.metaKey || e.ctrlKey || e.altKey || e.shiftKey) return;
      if (e.key === "Enter" || e.key === " ") {
        e.preventDefault();
        if (!e.repeat) row.click();
        return;
      }
      const list = listOf(row);
      if (!list) return;
      const rows = shown(list);
      const to = nextRow(e.key, rows.indexOf(row), rows.length);
      if (to === null) return;
      e.preventDefault();
      rows[to].focus();
      rows[to].scrollIntoView({ block: "nearest" });
    };
    const onFocus = (e: FocusEvent) => {
      if (e.target instanceof HTMLElement && e.target.matches(ROWS)) schedule();
    };
    const mo = new MutationObserver(schedule);
    mo.observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ["class"] });
    document.addEventListener("keydown", onKey);
    document.addEventListener("focusin", onFocus);
    run();
    return () => {
      cancelAnimationFrame(frame);
      mo.disconnect();
      document.removeEventListener("keydown", onKey);
      document.removeEventListener("focusin", onFocus);
    };
  }, []);
}
