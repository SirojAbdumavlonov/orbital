import { CSSProperties } from "react";
import { Toaster, useSonner } from "sonner";
import { useResolvedTheme } from "../lib/settings";

/**
 * Notifications, drawn by Sonner and styled to match the app (see .toast in styles.css).
 * One card at a time: the ones behind it are a small "+2" on its corner, and pointing at it
 * opens them all. What went by unseen is behind the bell (NoticesMenu).
 */
export function Toasts() {
  const theme = useResolvedTheme();
  const behind = useSonner().toasts.length - 1;
  return (
    <Toaster
      theme={theme}
      position="bottom-right"
      closeButton
      visibleToasts={4}
      style={{ "--toasts-behind": behind > 0 ? `"+${behind}"` : "none" } as CSSProperties}
      toastOptions={{ unstyled: true, classNames: { toast: "toast", title: "toast-title", description: "toast-body", actionButton: "btn primary toast-action", cancelButton: "btn toast-action", closeButton: "toast-close", success: "success", error: "error", icon: "toast-icon" } }}
    />
  );
}
