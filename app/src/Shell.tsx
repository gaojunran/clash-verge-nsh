// The window and the frame around every page: the app's own title bar, the
// sidebar of the eight routes, and the tray icon that keeps the app running
// with no window (`application.quitMode: "explicit"` in nsh.json).
import { cleanup, colorScheme, effect, signal, View } from "nsh";
import { Scrollbar } from "nsh/base";
import { currentWindow, isAvailable } from "nsh/desktop";
import { Native } from "clash-verge-native";
import { perfMark } from "./perf";
import { DeepLinkImportDialog } from "./components/DeepLinkImportDialog";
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
  perfMark("shell-render-start");
  // The browser is the app's one surface, with no window of its own
  // (`nsh/desktop`'s `isAvailable`); the tray keeps the app running there too.
  const win = isAvailable ? currentWindow() : null;
  const route = signal<RouteId>(startRoute());
  const collapsed = signal(false);

  // The close button hides the window; the app keeps running in the tray.
  win?.on("closePress", () => win?.hide());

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
      <DeepLinkImportDialog />
    </View>
  );
}
