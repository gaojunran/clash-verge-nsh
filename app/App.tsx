// The app shell: a window of the app's own title bar, the sidebar of the eight
// pages, and the page the sidebar selects.
import { perfEnabled, perfMark, perfMode } from "./src/perf";
import { cleanup, effect, mount, setColorScheme, signal, Clipboard, UrlScheme } from "nsh";
import { Application, Tray, Window } from "nsh/desktop";
import { t } from "nsh/i18n";
import { Native } from "clash-verge-native";
import trayIcon from "./assets/icons/tray.svg";
import { applyLanguage, language, startupLanguage } from "./src/i18n";
import { receiveDeepLink } from "./src/deep-link";
import { clearHotkeys, hotkeysVersion, syncHotkeys } from "./src/hotkeys";
import { Shell } from "./src/Shell";
import { bumpCoreStart } from "./src/core-start";
import { notifyEvent, startCoreExitWatcher } from "./src/notify";
import { themeMode } from "./src/theme";
import { pollProfileAutoUpdate } from "./src/profile-auto-update";
import { afterFirstFrame } from "./src/first-frame";
import { startStreams, traffic } from "./src/streams";
import {
  buildTrayMenu,
  createTrayModel,
  formatTrayTooltip,
  startTrayTooltip,
  type TrayEnvironment,
} from "./src/tray";
import { mainWindowOpen, showMainWindow } from "./src/window";

perfMark("app-body-start");
// The user's language and appearance, or the system's, before the first frame.
applyLanguage(startupLanguage());
perfMark("app-language-done");
setColorScheme(themeMode());
perfMark("app-theme-done");
perfMark("app-ready");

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
    notify: (message) => notifyEvent("clash-verge-tray", message),
  };
}

function AppRoot() {
  perfMark("approot-render-start");
  // The tray lives above the window: it must exist when the window is hidden by
  // a silent start, so it is set here rather than in the Shell.
  const trayModel = createTrayModel(trayEnvironment(), () => showMainWindow());
  perfMark("tray-model-built");
  const trayState = signal(trayModel.state());
  cleanup(trayModel.subscribe((state) => trayState.set(state)));
  const experiments = new Set(perfMode.split(/[,+]/).map((entry) => entry.trim()));
  const trayTick = experiments.has("no-poll")
    ? 0
    : setInterval(() => {
        perfMark("tray-tick");
        void trayModel.refresh().then(() => perfMark("tray-refresh-done"));
      }, 1000);
  if (trayTick !== 0) cleanup(() => clearInterval(trayTick));
  const autoUpdateTick = experiments.has("no-poll")
    ? 0
    : setInterval(() => {
        perfMark("autoupdate-tick");
        void pollProfileAutoUpdate();
      }, 1000);
  if (autoUpdateTick !== 0) cleanup(() => clearInterval(autoUpdateTick));

  // The proxy guard, streams and launch core start after the first frame, so
  // the first render waits for none of their work. The guard runs in Rust; its
  // timer starts inside the mounted tree so the spawned task has a reactive owner.
  effect(() => {
    afterFirstFrame(() => {
      perfMark("launch-effect-start");
      if (!experiments.has("no-streams")) startStreams();
      Native.startProxyGuard();
      Native.startProfileAutoUpdate();
      void Native.startCoreOnLaunch()
        .then(() => {
          perfMark("core-launch-js-resolved");
          bumpCoreStart();
        })
        .catch((error) => console.warn(`starting the core on launch failed: ${error}`));
      void Native.replayProxyChain().catch((error) =>
        console.warn(`replaying the persisted proxy chain failed: ${error}`),
      );
      if (!experiments.has("no-poll")) {
        void pollProfileAutoUpdate();
        void trayModel.refresh();
      }
    });
  });

  const trayTooltip = signal(formatTrayTooltip(0, 0));
  if (!experiments.has("no-poll")) {
    cleanup(
      startTrayTooltip(
        () => ({ up: traffic().up, down: traffic().down }),
        (tooltip) => trayTooltip.set(tooltip),
      ),
    );

    cleanup(
      startCoreExitWatcher(
        () => Native.coreStatus(),
        (message) =>
          notifyEvent("clash-verge-core", t("shell.notify.coreExited", { message })),
      ),
    );
  }

  effect(() => {
    perfMark("tray-effect-start");
    language();
    Tray.set({
      icon: trayIcon,
      tooltip: trayTooltip(),
      onClick: () => showMainWindow(),
      menu: buildTrayMenu(trayState(), trayModel.actions),
    });
    perfMark("tray-effect-done");
  });
  cleanup(() => Tray.set(null));

  Application.on("reopen", () => showMainWindow());

  const stopLinks = UrlScheme.on("open", ({ url }) => {
    receiveDeepLink(url);
  });
  cleanup(stopLinks);

  effect(() => {
    perfMark("hotkeys-effect-start");
    hotkeysVersion();
    syncHotkeys();
    perfMark("hotkeys-effect-done");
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

perfMark("app-before-mount");
mount(() => <AppRoot />);
perfMark("mount-returned");
if (perfEnabled) requestAnimationFrame(() => perfMark("first-raf"));
