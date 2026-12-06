import { Service, problemHint } from "../lib/problemHint";

/** A one-sentence plain reason (and what to do in Orbital) under a raw error; nothing when the error isn't recognised. */
export function Why({ service, text }: { service: Service; text: string | null | undefined }) {
  const hint = problemHint(service, text);
  if (!hint) return null;
  return <p className="why"><b>What it means:</b> {hint}</p>;
}
