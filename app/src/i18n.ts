// The app's language: the six pieces the shell needs from `nsh/i18n`, plus the
// upstream app's tag for the language the system prefers (the Rust extension
// answers with it, through the same `clash-verge-i18n` crate the Tauri app uses).
import { signal } from "nsh";
import { availableLocales, setLocale } from "nsh/i18n";
import { Native } from "clash-verge-native";

/** The languages upstream ships (`src/services/i18n.ts`), named as the system names them. */
const names: Record<string, string> = {
  en: "English",
  "zh-CN": "简体中文",
  "zh-TW": "繁體中文",
  ja: "日本語",
  ko: "한국어",
  ru: "Русский",
  de: "Deutsch",
  es: "Español",
  pt: "Português",
  vi: "Tiếng Việt",
  id: "Bahasa Indonesia",
  tr: "Türkçe",
  ar: "العربية",
  fa: "فارسی",
  tt: "Татарча",
};

/** Upstream's tag (which spells Japanese `jp` and Traditional Chinese `zhtw`) as a BCP 47 one. */
const bcp47 = (tag: string) => {
  const normalized = tag.toLowerCase();
  if (normalized === "jp" || normalized === "ja") return "ja";
  if (normalized === "zhtw" || normalized === "zh-tw") return "zh-TW";
  if (normalized === "zh" || normalized === "zh-cn") return "zh-CN";
  return tag;
};

/** The languages the app has translations for, as the editor and the menu list them. */
export const languages = () =>
  availableLocales()
    .map((tag) => ({ tag, name: names[tag] ?? tag }))
    .sort((a, b) => (a.tag === "en" ? -1 : b.tag === "en" ? 1 : a.tag.localeCompare(b.tag)));

/** The language currently shown, so the settings page can display it. */
export const language = signal("en");

/** Shows the app in `tag`; the whole window follows at once. */
export const applyLanguage = (tag: string) => {
  language.set(tag);
  setLocale(tag);
};

/** Shows the app in `tag` and keeps it in `verge.yaml` for the next launch. */
export const setLanguage = (tag: string) => {
  applyLanguage(tag);
  Native.patchVerge(JSON.stringify({ language: tag })).catch((error) =>
    console.warn(`language=${tag} is shown but not saved: ${error}`),
  );
};

const savedLanguage = () => {
  try {
    const value = JSON.parse(Native.verge())?.language;
    return typeof value === "string" ? bcp47(value) : "";
  } catch {
    return "";
  }
};

/** The language to start in: `verge.yaml`'s, else the system's (upstream falls back to Chinese too). */
export const startupLanguage = () => {
  const have = availableLocales();
  const saved = savedLanguage();
  if (have.includes(saved)) return saved;
  const preferred = bcp47(Native.systemLanguage());
  return have.includes(preferred) ? preferred : have.includes("zh-CN") ? "zh-CN" : have[0];
};
