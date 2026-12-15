// The app shell: a window of the app's own title bar, the sidebar of the eight
// pages, and the page the sidebar selects.
import { cleanup, effect, mount, setColorScheme } from "nsh";
import { t } from "nsh/i18n";
import { Application, Tray, Window } from "nsh/desktop";
import { Native } from "clash-verge-native";
import trayIcon from "./assets/icons/tray.svg";
import { applyLanguage, language, startupLanguage } from "./src/i18n";
import { clearHotkeys, hotkeysVersion, syncHotkeys } from "./src/hotkeys";
import { Shell } from "./src/Shell";
import { themeMode } from "./src/theme";
import { mainWindowOpen, showMainWindow } from "./src/window";

// The user's language and appearance, or the system's, before the first frame.
applyLanguage(startupLanguage());
setColorScheme(themeMode());

function AppRoot() {
  // The proxy guard runs in Rust; this starts its timer once per process, inside
  // the mounted tree so the spawned task has a reactive owner.
  effect(() => {
    Native.startProxyGuard();
  });

  effect(() => {
    language();
    Tray.set({
      icon: trayIcon,
      tooltip: "Clash Verge",
      onClick: () => showMainWindow(),
      menu: [
        { label: t("shell.tray.show"), onSelect: () => showMainWindow() },
        { label: t("shell.tray.hide"), onSelect: () => Window.get("main")?.hide() },
        { type: "separator" },
        { role: "quit", label: t("shell.tray.quit") },
      ],
    });
  });
  cleanup(() => Tray.set(null));

  Application.on("reopen", () => showMainWindow());

  effect(() => {
    hotkeysVersion();
    syncHotkeys();
  });
  cleanup(() => clearHotkeys());

  return (
    <Window
      id="main"
      open={mainWindowOpen()}
      closeOnPress={false}
      onOpenChange={(event) => {
        if (!event.open) mainWindowOpen.set(false);
      }}
    >
      <Shell />
    </Window>
  );
}

mount(() => <AppRoot />);
