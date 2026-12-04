import { setDictionary } from "./translate";

export { tr } from "./translate";

export type Language = "en" | "ru" | "uz";

export const LANGUAGES: { id: Language; name: string }[] = [
  { id: "en", name: "English" },
  { id: "ru", name: "Русский" },
  { id: "uz", name: "Oʻzbekcha" },
];

/** The chosen language, read straight from storage so it's known before the first screen. */
export function savedLanguage(): Language {
  try {
    const v = JSON.parse(localStorage.getItem("orbital.settings") ?? "{}").language;
    return v === "ru" || v === "uz" ? v : "en";
  } catch {
    return "en";
  }
}

/** Load a language's dictionary (its own file, so English launches carry none). */
export async function loadLanguage(language: Language) {
  if (language === "en") return setDictionary(null);
  try {
    const d = language === "ru" ? await import("./ru.json") : await import("./uz.json");
    setDictionary(d.default);
    document.documentElement.lang = language;
  } catch {
    setDictionary(null);
  }
}
