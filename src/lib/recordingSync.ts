import { useEffect } from "react";
import { api } from "./api";
import { useSettings } from "./settings";

/** Tells the engine whether recordings hide secrets, at start and whenever the setting changes. */
export function useHideSecretsSync() {
  const on = useSettings((s) => s.hideSecretsInRecordings);
  useEffect(() => { void api.setHideSecrets(on).catch(() => {}); }, [on]);
}
