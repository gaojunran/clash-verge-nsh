// The window and the frame around every page: the app's own title bar, the
// sidebar of the eight routes, and the tray icon that keeps the app running
// with no window (`application.quitMode: "explicit"` in nsh.json).
import { Clipboard, cleanup, colorScheme, effect, Notifications, signal, View } from "nsh";
import { Scrollbar } from "nsh/base";
import { Application, Tray, currentWindow, isAvailable } from "nsh/desktop";
import { Native } from "clash-verge-native";
import tray from "../assets/icons/tray.svg";
import { RoutePage } from "./pages/RoutePage";
import { routes, type RouteId } from "./routes";
import { Sidebar } from "./sidebar/Sidebar";
import { TitleBar } from "./titlebar/TitleBar";
import { buildTrayMenu, createTrayModel, type TrayEnvironment } from "./tray";

function trayEnvironment(): TrayEnvironment {
  return {
    readAppInfo: () => {
      const info = Native.appInfo();
      return { mixedPort: info?.mixedPort ?? 0, externalController: info?.externalController ?? "" };
    },
    readVerge: () => Native.verge(),
    mihomoConfigs: () => Native.mihomoConfigs(),
    serviceStatus: () => Native.serviceStatus(),
    patchMode: (mode) => Native.mihomoPatchConfig(JSON.stringify({ mode })),
    setSystemProxy: (enabled) => Native.enableSystemProxy(enabled),
    patchVerge: (patch) => Native.patchVerge(patch),
    restartCore: () => Native.coreRestart(),
    copyText: (text) => Clipboard.writeText(text),
    notify: (message) => {
      Notifications.show({ id: "clash-verge-tray", title: "Clash Verge", body: message }).catch(() => {});
    },
  };
}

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

  const trayModel = createTrayModel(trayEnvironment(), () => win?.focus());
  const trayState = signal(trayModel.state());
  cleanup(trayModel.subscribe((state) => trayState.set(state)));
  const trayTick = setInterval(() => void trayModel.refresh(), 1000);
  cleanup(() => clearInterval(trayTick));
  void trayModel.refresh();

  effect(() => {
    Tray.set({
      icon: tray,
      tooltip: "Clash Verge",
      onClick: () => win?.focus(),
      menu: buildTrayMenu(trayState(), trayModel.actions),
    });
  });
  cleanup(() => Tray.set(null));

  effect(() => {
    const thumb = colorScheme() === "dark" ? "bg-[#555555]" : "bg-[#90939980]";
    Scrollbar.setTheme({
      vertical: {
        class: "absolute inset-y-0 right-0 w-2",
        thumbClass: `w-full rounded-full ${thumb}`,
      },
      horizontal: {
        class: "absolute inset-x-0 bottom-0 h-2",
        thumbClass: `h-full rounded-full ${thumb}`,
      },
    });
  });
  cleanup(() => Scrollbar.setTheme(null));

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
