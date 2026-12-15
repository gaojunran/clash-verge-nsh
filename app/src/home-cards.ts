// `IVerge.home_cards`: the upstream home card switches (`src/pages/home.tsx:75`).
// A missing or non-object value means the defaults; an object is used as stored,
// so a key it leaves out is hidden, as upstream's dialog does.
import type { TranslationKey } from "nsh/i18n";

export type HomeCardKey =
  | "profile"
  | "proxy"
  | "network"
  | "mode"
  | "traffic"
  | "test"
  | "ip"
  | "clashinfo"
  | "systeminfo";

export const HOME_CARD_ORDER: { key: HomeCardKey; label: TranslationKey }[] = [
  { key: "profile", label: "home.page.settings.cards.profile" },
  { key: "proxy", label: "home.page.settings.cards.currentProxy" },
  { key: "network", label: "home.page.settings.cards.network" },
  { key: "mode", label: "home.page.settings.cards.proxyMode" },
  { key: "traffic", label: "home.page.settings.cards.traffic" },
  { key: "test", label: "home.page.settings.cards.tests" },
  { key: "ip", label: "home.page.settings.cards.ip" },
  { key: "clashinfo", label: "home.page.settings.cards.clashInfo" },
  { key: "systeminfo", label: "home.page.settings.cards.systemInfo" },
];

export const DEFAULT_HOME_CARDS: Record<string, boolean> = {
  info: false,
  profile: true,
  proxy: true,
  network: true,
  mode: true,
  traffic: true,
  clashinfo: true,
  systeminfo: true,
  test: true,
  ip: true,
};

export function parseHomeCards(raw: string): Record<string, boolean> {
  try {
    const value = JSON.parse(raw)?.home_cards;
    if (value !== null && typeof value === "object" && !Array.isArray(value)) {
      const cards: Record<string, boolean> = {};
      for (const [key, stored] of Object.entries(value)) cards[key] = Boolean(stored);
      return cards;
    }
  } catch {
    // A missing or unreadable store falls back to upstream's defaults.
  }
  return { ...DEFAULT_HOME_CARDS };
}
