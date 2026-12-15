import { confirm } from "../components/ui";
import { useStore, type SessionState } from "../store";
import { api, asApiError } from "./api";

/** Ask (the server's name has to be typed), restart the server, and close the connection. */
export async function rebootNow(s: SessionState): Promise<void> {
  const sid = s.info.id;
  const ok = await confirm({
    title: `Reboot ${s.profile.name}?`,
    body: "Everything on the server stops for a minute or two: websites, databases and your terminals here. Orbital disconnects; connect again once it's back.",
    confirmLabel: "Reboot now",
    danger: true,
    requireText: s.profile.name,
  });
  if (!ok) return;
  try {
    await api.rebootServer(sid);
    useStore.getState().toast({ kind: "info", title: `${s.profile.name} is rebooting`, body: "Connect again in a minute or two." });
    await useStore.getState().disconnect(sid);
  } catch (e) {
    useStore.getState().toast({ kind: "error", title: "Couldn't reboot", body: asApiError(e).message });
  }
}
