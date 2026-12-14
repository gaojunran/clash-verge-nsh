// The eight pages of the upstream Tauri app, in its order.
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
}

export const routes: Route[] = [
  { id: "home", label: "layout.components.navigation.tabs.home", icon: home },
  { id: "proxies", label: "layout.components.navigation.tabs.proxies", icon: proxies },
  { id: "profiles", label: "layout.components.navigation.tabs.profiles", icon: profiles },
  { id: "connections", label: "layout.components.navigation.tabs.connections", icon: connections },
  { id: "rules", label: "layout.components.navigation.tabs.rules", icon: rules },
  { id: "logs", label: "layout.components.navigation.tabs.logs", icon: logs },
  { id: "unlock", label: "layout.components.navigation.tabs.unlock", icon: unlock },
  { id: "settings", label: "layout.components.navigation.tabs.settings", icon: settings },
];
