import type { SessionInfo } from "./api";

/** `user@host:port` without the user: signing in as someone else is still the same server. */
const machine = (label: string) => label.slice(label.lastIndexOf("@") + 1).toLowerCase();

/** Whether a new connection reaches the machine the old one did (its settings may have been edited in between). Pure; tested. */
export function sameMachine(a: Pick<SessionInfo, "label" | "protocol">, b: Pick<SessionInfo, "label" | "protocol">): boolean {
  return (a.protocol ?? "sftp") === (b.protocol ?? "sftp") && machine(a.label) === machine(b.label);
}
