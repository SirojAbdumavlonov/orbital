import { useStore } from "../store";
import type { ExplainSubject } from "./api";
import { useAskAi } from "./askAi";

/** Opens "Ask AI" about something on a server, or with `null` for a question of your own. */
export function askAbout(sid: string | null, explain: ExplainSubject | null) {
  const s = sid ? useStore.getState().sessions[sid] : null;
  // Agents use servers over SSH, not S3 or FTP connections.
  const server = s && s.info.protocol === "sftp" ? { profileId: s.profile.id, name: s.profile.name } : null;
  useAskAi.getState().open({ server, explain });
}
