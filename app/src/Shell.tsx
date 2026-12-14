// The window and the frame around every page: the app's own title bar, the
// sidebar of the eight routes, and the tray icon that keeps the app running
// with no window (`application.quitMode: "explicit"` in nsh.json).
import { cleanup, effect, signal, View } from "nsh";
import { Application, Tray, currentWindow, isAvailable } from "nsh/desktop";
import { t } from "nsh/i18n";
import { Native } from "clash-verge-native";
import tray from "../assets/icons/tray.svg";
import { RoutePage } from "./pages/RoutePage";
import { routes, type RouteId } from "./routes";
import { Sidebar } from "./sidebar/Sidebar";
import { TitleBar } from "./titlebar/TitleBar";

// The page `verge.yaml` opens at: upstream stores it as a route path (`"/"`, then
// `"/profiles"`), and anything this build has no route for is the home page.
function startRoute(): RouteId {
  const stored = String(JSON.parse(Native.verge())?.start_page ?? "/").replace(/^\//, "");
  return routes.find((route) => route.id === stored)?.id ?? "home";
}

export function Shell() {
  // The browser is the app's one surface, with no window of its own
  // (`nsh/desktop`'s `isAvailable`); the tray keeps the app running there too.
  const win = isAvailable ? currentWindow() : null;
  const route = signal<RouteId>(startRoute());
  const collapsed = signal(false);

  // The close button hides the window; the app keeps running in the tray.
  win?.on("closePress", () => win?.hide());
  // A later launch on Windows and Linux asks the app to show itself again.
  Application.on("reopen", () => win?.focus());

  effect(() => {
    Tray.set({
      icon: tray,
      tooltip: "Clash Verge",
      onClick: () => win?.focus(),
      menu: [
        { label: t("shell.tray.show"), onSelect: () => win?.focus() },
        { label: t("shell.tray.hide"), onSelect: () => win?.hide() },
        { type: "separator" },
        { role: "quit", label: t("shell.tray.quit") },
      ],
    });
  });
  cleanup(() => Tray.set(null));

  return (
    <View class="flex-1 bg-sidebar">
      <TitleBar />
      <View class="flex-1 flex-row">
        <Sidebar
          current={route}
          onSelect={(id) => route.set(id)}
          collapsed={collapsed}
          onToggleCollapsed={() => collapsed.update((c) => !c)}
        />
        <RoutePage
          route={() => routes.find((r) => r.id === route()) ?? routes[0]}
          onNavigate={(id) => route.set(id)}
        />
      </View>
    </View>
  );
}
