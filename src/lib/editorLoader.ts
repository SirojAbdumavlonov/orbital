/** Loads the code editor (Monaco), once. */
export const loadEditors = () => import("../components/MonacoEditors");

/**
 * Starts loading the editor while the file is still being read from the
 * server, so it's usually ready when the file is. A failure shows when the
 * editor itself is needed.
 */
export function preloadEditor() {
  void loadEditors().catch(() => {});
}
