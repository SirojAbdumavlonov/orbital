import type { Container, DockerImage, DockerStorage, PruneChoice } from "./api";

/** Containers `docker container prune` removes: every one that isn't running, restarting or paused. */
export const stoppedOnes = (list: Container[]) => list.filter((c) => ["exited", "created", "dead"].includes(c.state));

export interface PrunePreview { containers: string[]; images: DockerImage[]; networks: string[]; cache: number; bytes: number }

/** What a choice would remove at most (an age limit can only make it less). Containers go first, so what only they used counts too. Pure; tested. */
export function prunePreview(choice: PruneChoice, containers: Container[], st: DockerStorage): PrunePreview {
  const gone = choice.containers ? stoppedOnes(containers).map((c) => c.names.split(",")[0]) : [];
  const free = (usedBy: string[]) => usedBy.every((u) => gone.includes(u));
  const images = choice.images === "none" ? [] : st.images.filter((i) => free(i.usedBy) && (choice.images === "unused" || !i.reference));
  const networks = choice.networks ? (st.networks ?? []).filter((n) => !n.builtin && free(n.usedBy)).map((n) => n.name) : [];
  const cache = choice.buildCache ? st.buildCache ?? 0 : 0;
  // One image under two names is listed twice, but takes its space once.
  const sizes = new Map(images.map((i) => [i.id, i.size]));
  return { containers: gone, images, networks, cache, bytes: cache + [...sizes.values()].reduce((n, b) => n + b, 0) };
}
