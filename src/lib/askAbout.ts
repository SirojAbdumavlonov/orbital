import { useStore } from "../store";
import type { ExplainSubject } from "./api";
import { useAskAi } from "./askAi";
import { filePart, lineDiff } from "./lineDiff";

/** Opens "Ask AI" about something on a server, or with `null` for a question of your own. */
export function askAbout(sid: string | null, explain: ExplainSubject | null) {
  const s = sid ? useStore.getState().sessions[sid] : null;
  // Agents use servers over SSH, not S3 or FTP connections.
  const server = s && s.info.protocol === "sftp" ? { profileId: s.profile.id, name: s.profile.name } : null;
  useAskAi.getState().open({ server, explain });
}

/** A file as it is in the editor: the selected part, or all of it. */
export function askAboutFile(sid: string, path: string, content: string, selected: string, cursor: number) {
  const { text, lines } = filePart(content, selected, cursor);
  askAbout(sid, { kind: "file", name: path, facts: [...(lines ? [["Shown", lines] as [string, string]] : []), ["Question", "What does this do, is anything in it wrong or risky, and what would you change?"]], log: text });
}

/** Edits that aren't saved yet; with `failure` when the check refused them. */
export function askAboutChange(sid: string, path: string, before: string, after: string, failure: string | null) {
  askAbout(sid, {
    kind: "change", name: path,
    facts: [["Question", failure ? "The check refused this change. What is wrong with it, and how should these lines read?" : "Is this change right, what does it do, and what could it break?"], ...(failure ? [["The check said", failure] as [string, string]] : [])],
    log: lineDiff(before, after),
  });
}
