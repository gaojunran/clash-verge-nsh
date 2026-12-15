// The window and the frame around every page: the app's own title bar, the
// sidebar of the eight routes, and the tray icon that keeps the app running
// with no window (`application.quitMode: "explicit"` in nsh.json).
import { cleanup, signal, View } from "nsh";
import { currentWindow, isAvailable } from "nsh/desktop";
import { Native } from "clash-verge-native";
import { perfMark } from "./perf";
import { DeepLinkImportDialog } from "./components/DeepLinkImportDialog";
import { RoutePage } from "./pages/RoutePage";
import { routes, type RouteId } from "./routes";
import { shellChrome } from "./platform";
import { Sidebar } from "./sidebar/Sidebar";
import { TitleBar } from "./titlebar/TitleBar";

// The page `verge.yaml` opens at: upstream stores it as a route path (`"/"`, then
// `"/profiles"`), and anything this build has no route for is the home page.
function startRoute(): RouteId {
  const stored = String(JSON.parse(Native.verge())?.start_page ?? "/").replace(/^\//, "");
  return routes.find((route) => route.id === stored)?.id ?? "home";
}

export function Shell() {
  perfMark("shell-render-start");
  // The browser is the app's one surface, with no window of its own
  // (`nsh/desktop`'s `isAvailable`); the tray keeps the app running there too.
  const win = isAvailable ? currentWindow() : null;
  const route = signal<RouteId>(startRoute());
  const collapsed = signal(false);

  // The close button hides the window; the app keeps running in the tray.
  win?.on("closePress", () => win?.hide());

  const chrome = shellChrome();
  return (
    <View class={`flex-1 flex-row ${chrome.rootClass}`}>
      <Sidebar
        current={route}
        onSelect={(id) => route.set(id)}
        collapsed={collapsed}
        onToggleCollapsed={() => collapsed.update((c) => !c)}
      />
      <View class="flex-1 min-w-0 flex-col">
        <TitleBar />
        <RoutePage
          route={() => routes.find((r) => r.id === route()) ?? routes[0]}
          onNavigate={(id) => route.set(id)}
        />
      </View>
      <DeepLinkImportDialog />
    </View>
  );
}
