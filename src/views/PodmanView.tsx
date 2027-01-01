import { useState } from "react";
import { api } from "../lib/api";
import { runJob } from "../lib/jobs";
import { SessionState, useStore } from "../store";

/** Podman without its `docker` command: one package, and the Docker tab works with it. Gone once it's there. */
export function PodmanView({ s }: { s: SessionState }) {
  const [busy, setBusy] = useState(false);
  const sid = s.info.id;
  const ready = useStore((x) => x.sessions[sid]?.tools?.some((t) => t.id === "docker"));
  const openTool = useStore((x) => x.openTool);
  const install = async () => {
    setBusy(true);
    try {
      await runJob((p) => api.installSoftware(sid, "podman", false, p), { key: `install:${sid}:podman`, title: "Adding Podman's docker command", sid, done: () => `Podman's containers are ready on ${s.profile.name}` });
      await useStore.getState().detectTools(sid);
      openTool(sid, "docker");
    } catch { /* The job reports the error. */ } finally {
      setBusy(false);
    }
  };
  return (
    <div className="empty">
      <div>
        <h3>This server runs Podman</h3>
        {ready ? (
          <>
            <p>Its containers are in their own tab.</p>
            <button className="btn primary" onClick={() => openTool(sid, "docker")}>Show containers</button>
          </>
        ) : (
          <>
            <p>Orbital manages its containers through the <span className="mono">docker</span> command that Podman's makers provide: the package <span className="mono">podman-docker</span>, from the server's own repositories. Your containers stay as they are.</p>
            <button className="btn primary" disabled={busy} onClick={() => void install()}>{busy ? "Installing…" : "Show Podman's containers"}</button>
            <p className="faint" style={{ marginTop: 14 }}>Stacks and Apps need Docker Compose, which works with Docker only.</p>
          </>
        )}
      </div>
    </div>
  );
}
