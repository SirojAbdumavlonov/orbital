import { useEffect } from "react";
import { create } from "zustand";
import { api, SshImportPreview } from "./api";
import { useSettings } from "./settings";
import { useStore } from "../store";

// Import from ~/.ssh/config is offered only when that file lists servers
// Orbital doesn't have yet: for people who add servers in Orbital itself
// (an empty or missing config) the button only got in the way.

/** Hosts in the config that could be imported now. Pure; tested. */
export function importableCount(p: SshImportPreview | null): number {
  if (!p || !p.found) return 0;
  return p.candidates.filter((c) => c.importable && !c.existingId && !c.jumpOnly).length;
}

let inFlight: Promise<void> | null = null;

/** null until checked; a failed check counts as "offer it" (the dialog explains). */
export const useSshImportable = create<{ count: number | null; check(): Promise<void> }>((set) => ({
  count: null,
  async check() {
    // The main page, the sidebar and ⌘K all ask at once: one read answers them.
    inFlight ??= (async () => {
      try {
        set({ count: importableCount(await api.sshConfigPreview(useSettings.getState().sshConfigPath || null)) });
      } catch {
        set({ count: 1 });
      } finally {
        inFlight = null;
      }
    })();
    return inFlight;
  },
}));

/** Checks once when shown; true while there is something to import. */
export function useOfferSshImport(): boolean {
  const count = useSshImportable((s) => s.count);
  // Servers added or removed (an import, a deletion) change what's left to import.
  const servers = useStore((s) => s.profiles.length);
  const path = useSettings((s) => s.sshConfigPath);
  useEffect(() => {
    void useSshImportable.getState().check();
  }, [servers, path]);
  return (count ?? 0) > 0;
}
