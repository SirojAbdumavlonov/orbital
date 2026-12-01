import type { ApiError, Profile } from "../lib/api";
import { ConnectHelp, ConnectTarget, explainConnect } from "../lib/connectHelp";
import { isMac, isWindows } from "../lib/platform";

const OS: ConnectTarget["os"] = isMac ? "mac" : isWindows ? "windows" : "linux";

type Server = Pick<Profile, "host" | "port" | "username" | "authMethod" | "protocol" | "keyPath" | "jumpProfileId">;

/** Why connecting to `p` failed, in plain words. */
export function connectProblem(e: ApiError, p: Server, profiles: Profile[]): ConnectHelp {
  return explainConnect(e, {
    host: p.host, port: p.port, username: p.username, authMethod: p.authMethod, protocol: p.protocol ?? "sftp", keyPath: p.keyPath,
    jump: profiles.find((x) => x.id === p.jumpProfileId)?.name ?? null,
    os: OS,
  });
}

/** What happened, what to try, and the system's own words folded away. */
export function ConnectProblem({ help }: { help: ConnectHelp }) {
  return (
    <div className="connect-problem">
      <p>{help.what}</p>
      <div className="faint">What to try</div>
      <ul>{help.tries.map((t) => <li key={t}>{t}</li>)}</ul>
      {help.detail && (
        <details>
          <summary>Technical details</summary>
          <pre className="output">{help.detail}</pre>
        </details>
      )}
    </div>
  );
}
