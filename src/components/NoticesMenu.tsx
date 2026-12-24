import { Bell, CheckCircle2, Info, XCircle } from "lucide-react";
import { useEffect } from "react";
import { createPortal } from "react-dom";
import { relativeTime } from "../lib/format";
import { missed, useNotices } from "../lib/notices";
import { useSidebarPop } from "../lib/sidebarPop";
import { Animated } from "./ui";

const ICON = { info: Info, success: CheckCircle2, error: XCircle };

/** The bell in the sidebar: every notification since Orbital was opened, and how many went by unseen. */
export function NoticesMenu() {
  const list = useNotices((s) => s.list);
  const { open, setOpen, box, pop, at } = useSidebarPop();
  const count = missed(list);
  // Seen while the list is open, the ones that arrive meanwhile too.
  useEffect(() => { if (open) useNotices.getState().seenAll(); }, [open, list]);
  return (
    <div className="jobs-menu notices" ref={box}>
      <button className={`nav-item ${open ? "on" : ""}`} title="Notifications you may have missed" onClick={() => setOpen(!open)} aria-expanded={open}>
        <Bell size={15} /> Notifications
        {count > 0 && <span className="count">{count}</span>}
      </button>
      {open && createPortal(
        <div className="jobs-pop" role="dialog" aria-label="Notifications" ref={pop} style={at()}>
          <div className="jobs-pop-head">
            <b>Notifications</b>
            <span className="spacer" />
            {list.length > 0 && <button className="link" onClick={() => useNotices.getState().clear()}>Clear all</button>}
          </div>
          {list.length === 0 ? <p className="faint notices-none">Nothing yet. Notifications stay here until you close Orbital.</p> : (
            <Animated as="ul">
              {list.map((n) => {
                const Icon = ICON[n.kind];
                return (
                  <li key={n.id} className={`notice-row ${n.kind}`}>
                    <Icon size={14} />
                    <span className="jobs-text">
                      <span className="notice-title">{n.title}{n.times > 1 && <span className="faint"> ×{n.times}</span>}</span>
                      {n.body && <span className="notice-body">{n.body}</span>}
                      {n.action && <button className="link" onClick={() => { setOpen(false); n.action!.run(); }}>{n.action.label}</button>}
                    </span>
                    <span className="faint jobs-time" title={new Date(n.at).toLocaleString()}>{relativeTime(n.at / 1000)}</span>
                  </li>
                );
              })}
            </Animated>
          )}
        </div>,
        document.body,
      )}
    </div>
  );
}
