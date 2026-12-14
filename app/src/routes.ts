// The eight pages of the upstream Tauri app, in its order. P1 draws each as a
// placeholder; the pages themselves arrive in P3 and later.
import type { TranslationKey } from "nsh/i18n";
import connections from "../assets/icons/nav/connections.svg";
import home from "../assets/icons/nav/home.svg";
import logs from "../assets/icons/nav/logs.svg";
import profiles from "../assets/icons/nav/profiles.svg";
import proxies from "../assets/icons/nav/proxies.svg";
import rules from "../assets/icons/nav/rules.svg";
import settings from "../assets/icons/nav/settings.svg";
import unlock from "../assets/icons/nav/unlock.svg";

/** The upstream route each page stands for (`src/pages/_navigation-meta.ts`). */
export type RouteId = "home" | "proxies" | "profiles" | "connections" | "rules" | "logs" | "unlock" | "settings";

export interface Route {
  id: RouteId;
  label: TranslationKey;
  icon: { url: string; size: { width: number; height: number } };
  /** What the page holds once it is built (upstream `§5`): P1 lists it instead. */
  planned: TranslationKey;
}

export const routes: Route[] = [
  { id: "home", label: "layout.components.navigation.tabs.home", icon: home, planned: "shell.placeholder.home" },
  { id: "proxies", label: "layout.components.navigation.tabs.proxies", icon: proxies, planned: "shell.placeholder.proxies" },
  { id: "profiles", label: "layout.components.navigation.tabs.profiles", icon: profiles, planned: "shell.placeholder.profiles" },
  {
    id: "connections",
    label: "layout.components.navigation.tabs.connections",
    icon: connections,
    planned: "shell.placeholder.connections",
  },
  { id: "rules", label: "layout.components.navigation.tabs.rules", icon: rules, planned: "shell.placeholder.rules" },
  { id: "logs", label: "layout.components.navigation.tabs.logs", icon: logs, planned: "shell.placeholder.logs" },
  { id: "unlock", label: "layout.components.navigation.tabs.unlock", icon: unlock, planned: "shell.placeholder.unlock" },
  {
    id: "settings",
    label: "layout.components.navigation.tabs.settings",
    icon: settings,
    planned: "shell.placeholder.settings",
  },
];
