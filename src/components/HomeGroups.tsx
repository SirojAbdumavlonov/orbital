import { ChevronRight, Folder, FolderPlus, Pencil, Trash2 } from "lucide-react";
import { Fragment, type ReactNode } from "react";
import type { Profile } from "../lib/api";
import { deleteGroup } from "../lib/groupFolders";
import { crumbs, findGroup, useGroupPage } from "../lib/groupPage";
import { serversUnder, type GroupNode } from "../lib/groups";
import { Animated } from "./ui";

/**
 * Home's Groups view, one level at a time: a card for each group (click to go inside),
 * then the servers that are right here. Drag a server onto a card, or onto the path
 * above, to move it there.
 */
export function HomeGroups({ tree, live, over, tile, onAsk }: {
  tree: GroupNode[];
  live: Record<string, unknown>;
  /** The group a dragged server is over, if any. */
  over: string | null;
  tile: (p: Profile, group: string) => ReactNode;
  onAsk: (ask: { path: string; inside: boolean }) => void;
}) {
  const { path, open } = useGroupPage();
  const here = findGroup(tree, path);
  const at = here?.path ?? "";
  const groups = here ? here.children : tree.filter((n) => n.path);
  const servers = here ? here.servers : tree.find((n) => !n.path)?.servers ?? [];
  const drop = (p: string) => (over === `group:${p}` ? "drop-into" : "");
  return (
    <div className="group-page" key={at}>
      {here && (
        <nav className="group-crumbs" aria-label="Group path">
          <button className={drop("")} data-drop-group="" onClick={() => open("")}>All groups</button>
          {crumbs(at).map((c) => (
            <Fragment key={c.path}>
              <ChevronRight size={12} className="faint" />
              <button className={c.path === at ? "on" : drop(c.path)} data-drop-group={c.path === at ? undefined : c.path} onClick={() => open(c.path)}>{c.name}</button>
            </Fragment>
          ))}
          <span className="spacer" />
          <button className="btn ghost" onClick={() => onAsk({ path: at, inside: false })}><Pencil size={13} /> Edit group</button>
          <button className="btn ghost" onClick={() => onAsk({ path: at, inside: true })}><FolderPlus size={13} /> New group inside</button>
          <button className="icon-btn" aria-label={`Delete group ${here.name}`} title="Delete the group; its servers are kept" onClick={() => void deleteGroup(at)}><Trash2 size={13} /></button>
        </nav>
      )}
      {groups.length > 0 && (
        <Animated className="overview-grid tiles">
          {groups.map((n) => {
            const all = serversUnder(n);
            const on = all.filter((p) => live[p.id]).length;
            return (
              <button key={n.path} className={`server-tile group-card ${drop(n.path)}`} data-drop-group={n.path} title={`Open ${n.name}`} onClick={() => open(n.path)}>
                <span className="group-icon"><Folder size={16} /></span>
                <span className="server-card-name">
                  <b>{n.name}</b>
                  <span className="faint server-card-addr">
                    {all.length} server{all.length === 1 ? "" : "s"}{on ? `, ${on} connected` : ""}{n.children.length ? ` · ${n.children.length} group${n.children.length === 1 ? "" : "s"}` : ""}
                  </span>
                </span>
                <ChevronRight size={14} className="faint" />
              </button>
            );
          })}
        </Animated>
      )}
      {servers.length > 0 && (
        <>
          {groups.length > 0 && <h4 className="overview-group-name">{here ? "Servers" : "Without a group"}</h4>}
          <Animated className="overview-grid tiles">{servers.map((p) => tile(p, `in:${at}`))}</Animated>
        </>
      )}
      {here && !groups.length && !servers.length && <p className="faint group-empty">Nothing here yet. Use Edit group to choose its servers.</p>}
    </div>
  );
}
