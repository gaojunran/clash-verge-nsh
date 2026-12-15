// The app shell: a window of the app's own title bar, the sidebar of the eight
// pages, and the page the sidebar selects.
import { cleanup, effect, mount, setColorScheme, signal, Clipboard, Notifications, UrlScheme } from "nsh";
import { Application, Tray, Window } from "nsh/desktop";
import { Native } from "clash-verge-native";
import trayIcon from "./assets/icons/tray.svg";
import { applyLanguage, language, startupLanguage } from "./src/i18n";
import { receiveDeepLink } from "./src/deep-link";
import { clearHotkeys, hotkeysVersion, syncHotkeys } from "./src/hotkeys";
import { Shell } from "./src/Shell";
import { themeMode } from "./src/theme";
import { pollProfileAutoUpdate } from "./src/profile-auto-update";
import { buildTrayMenu, createTrayModel, type TrayEnvironment } from "./src/tray";
import { mainWindowOpen, showMainWindow } from "./src/window";

// The user's language and appearance, or the system's, before the first frame.
applyLanguage(startupLanguage());
setColorScheme(themeMode());

// What the tray reads and calls: the live core and the stored switches, so the
// menu's check marks follow what the pages show.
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

function AppRoot() {
  // The proxy guard runs in Rust; this starts its timer once per process, inside
  // the mounted tree so the spawned task has a reactive owner.
  effect(() => {
    Native.startProxyGuard();
    Native.startProfileAutoUpdate();
    void Native.resumeTunCore().catch((error) =>
      console.warn(`resuming the TUN core failed: ${error}`),
    );
    void Native.replayProxyChain().catch((error) =>
      console.warn(`replaying the persisted proxy chain failed: ${error}`),
    );
  });

  // The tray lives above the window: it must exist when the window is hidden by
  // a silent start, so it is set here rather than in the Shell.
  const trayModel = createTrayModel(trayEnvironment(), () => showMainWindow());
  const trayState = signal(trayModel.state());
  cleanup(trayModel.subscribe((state) => trayState.set(state)));
  const trayTick = setInterval(() => void trayModel.refresh(), 1000);
  cleanup(() => clearInterval(trayTick));
  void pollProfileAutoUpdate();
  const autoUpdateTick = setInterval(() => void pollProfileAutoUpdate(), 1000);
  cleanup(() => clearInterval(autoUpdateTick));
  void trayModel.refresh();

  effect(() => {
    language();
    Tray.set({
      icon: trayIcon,
      tooltip: "Clash Verge",
      onClick: () => showMainWindow(),
      menu: buildTrayMenu(trayState(), trayModel.actions),
    });
  });
  cleanup(() => Tray.set(null));

  Application.on("reopen", () => showMainWindow());

  const stopLinks = UrlScheme.on("open", ({ url }) => {
    receiveDeepLink(url);
  });
  cleanup(stopLinks);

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
