import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { AppCrashGuard } from "./components/CrashGuard";
import "./styles.css";
import "./mono.css";
import { loadLanguage, savedLanguage } from "./i18n";
import { disableTextFixing } from "./lib/textInput";
import { markPlatform } from "./lib/platform";

markPlatform();
disableTextFixing();

if (import.meta.env.VITE_DEMO) {
  (await import("./demo/mock")).install();
}

// The words for the chosen language, before the first screen is drawn.
await loadLanguage(savedLanguage());

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <AppCrashGuard>
      <App />
    </AppCrashGuard>
  </React.StrictMode>,
);
