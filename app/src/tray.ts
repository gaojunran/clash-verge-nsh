// The tray icon's menu (`app/src/Shell.tsx`): upstream's order, with the mode,
// system proxy and TUN checks kept in step with what the pages write. The native
// calls are reached through `TrayEnvironment` so the builder and every action can
// be tested without a desktop tray.
import type { MenuItem } from "nsh/desktop";
import { t } from "nsh/i18n";
import { byteRate } from "./proxy-view";
import { perfMark } from "./perf";

export type TrayMode = "rule" | "global" | "direct";

export interface TrayState {
  mode: string;
  coreRunning: boolean;
  systemProxy: boolean;
  tunEnabled: boolean;
  tunAvailable: boolean;
  mixedPort: number;
  externalController: string;
}

export interface TrayActions {
  show: () => void;
  setMode: (mode: TrayMode) => Promise<void>;
  toggleSystemProxy: () => Promise<void>;
  toggleTun: () => Promise<void>;
  copyMixedPort: () => Promise<void>;
  copyExternalController: () => Promise<void>;
  restartCore: () => Promise<void>;
}

export interface TrayEnvironment {
  readAppInfo: () => { mixedPort: number; externalController: string };
  readVerge: () => string;
  mihomoConfigs: () => Promise<{ mode: string }>;
  serviceStatus: () => Promise<{ state: string }>;
  patchMode: (mode: string) => Promise<unknown>;
  setSystemProxy: (enabled: boolean) => Promise<unknown>;
  patchVerge: (patch: string) => Promise<unknown>;
  restartCore: () => Promise<unknown>;
  copyText: (text: string) => Promise<string>;
  notify: (message: string) => void;
}

export interface TrayModel {
  state: () => TrayState;
  subscribe: (listener: (state: TrayState) => void) => () => void;
  refresh: () => Promise<TrayState>;
  actions: TrayActions;
}

export interface TrafficRate {
  up: number;
  down: number;
}

/** The tray tooltip: the app name and the live upload/download rates. */
export function formatTrayTooltip(up: number, down: number): string {
  return `Clash Verge\n↑ ${byteRate(up)} · ↓ ${byteRate(down)}`;
}

/** Publishes the tooltip on a 1-second cadence, only when its text changed. */
export function startTrayTooltip(
  read: () => TrafficRate,
  publish: (tooltip: string) => void,
  schedule: (tick: () => void, ms: number) => () => void = (tick, ms) => {
    const id = setInterval(tick, ms);
    return () => clearInterval(id);
  },
): () => void {
  let last = "";
  const tick = () => {
    perfMark("tray-tooltip-tick");
    const { up, down } = read();
    const next = formatTrayTooltip(up, down);
    if (next === last) return;
    last = next;
    publish(next);
  };
  tick();
  return schedule(tick, 1000);
}

function parseObject(raw: unknown): Record<string, unknown> {
  try {
    const value = typeof raw === "string" ? JSON.parse(raw) : raw;
    return value !== null && typeof value === "object" ? (value as Record<string, unknown>) : {};
  } catch {
    return {};
  }
}

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** Reads the settings that live in `verge.yaml` and `config.yaml` synchronously. */
function readSyncState(env: TrayEnvironment): Pick<
  TrayState,
  "systemProxy" | "tunEnabled" | "mixedPort" | "externalController"
> {
  let info: { mixedPort?: unknown; externalController?: unknown } = {};
  try {
    info = env.readAppInfo() ?? {};
  } catch {
    // The web target and a failed store read keep the defaults.
  }
  const verge = parseObject(env.readVerge());
  const mixedPort = typeof info.mixedPort === "number" && info.mixedPort > 0 ? info.mixedPort : 7897;
  const externalController =
    typeof info.externalController === "string" && info.externalController !== ""
      ? info.externalController
      : "127.0.0.1:9097";
  return {
    systemProxy: verge.enable_system_proxy === true,
    tunEnabled: verge.enable_tun_mode === true,
    mixedPort,
    externalController,
  };
}

/** Builds the menu in upstream's order; each checked item follows the state we last read. */
export function buildTrayMenu(state: TrayState, actions: TrayActions): MenuItem[] {
  const mode = (value: TrayMode) => () => {
    void actions.setMode(value);
  };
  const tunChecked = state.tunEnabled && state.tunAvailable;
  return [
    { label: t("shell.tray.showWindow"), onSelect: actions.show },
    { type: "separator" },
    {
      label: t("shell.tray.ruleMode"),
      checked: state.mode === "rule",
      disabled: !state.coreRunning,
      onSelect: mode("rule"),
    },
    {
      label: t("shell.tray.globalMode"),
      checked: state.mode === "global",
      disabled: !state.coreRunning,
      onSelect: mode("global"),
    },
    {
      label: t("shell.tray.directMode"),
      checked: state.mode === "direct",
      disabled: !state.coreRunning,
      onSelect: mode("direct"),
    },
    { type: "separator" },
    {
      label: t("shell.tray.systemProxy"),
      checked: state.systemProxy,
      onSelect: () => {
        void actions.toggleSystemProxy();
      },
    },
    {
      label: t("shell.tray.tunMode"),
      checked: tunChecked,
      disabled: !state.tunAvailable,
      onSelect: () => {
        void actions.toggleTun();
      },
    },
    { type: "separator" },
    {
      label: t("shell.tray.copyMixedPort"),
      onSelect: () => {
        void actions.copyMixedPort();
      },
    },
    {
      label: t("shell.tray.copyExternalController"),
      onSelect: () => {
        void actions.copyExternalController();
      },
    },
    { type: "separator" },
    {
      label: t("shell.tray.restartCore"),
      onSelect: () => {
        void actions.restartCore();
      },
    },
    { type: "separator" },
    { role: "quit", label: t("shell.tray.quit") },
  ];
}

/** The tray's state and its actions, shared by the menu and a poll for page edits. */
export function createTrayModel(env: TrayEnvironment, show: () => void): TrayModel {
  const sync = readSyncState(env);
  let current: TrayState = {
    mode: "",
    coreRunning: false,
    tunAvailable: false,
    ...sync,
  };
  const listeners = new Set<(state: TrayState) => void>();
  let generation = 0;

  const publish = (next: TrayState) => {
    if (
      next.mode === current.mode &&
      next.coreRunning === current.coreRunning &&
      next.systemProxy === current.systemProxy &&
      next.tunEnabled === current.tunEnabled &&
      next.tunAvailable === current.tunAvailable &&
      next.mixedPort === current.mixedPort &&
      next.externalController === current.externalController
    ) {
      return;
    }
    current = next;
    for (const listener of listeners) listener(next);
  };

  const refresh = async (): Promise<TrayState> => {
    const id = ++generation;
    const latest = readSyncState(env);
    let mode = "";
    let coreRunning = false;
    try {
      const configs = await env.mihomoConfigs();
      if (configs && typeof configs.mode === "string" && configs.mode !== "") {
        mode = configs.mode;
        coreRunning = true;
      }
    } catch {
      // No core is running: the mode items stay unchecked and disabled.
    }
    let tunAvailable = false;
    try {
      const status = await env.serviceStatus();
      tunAvailable = status?.state === "installed";
    } catch {
      tunAvailable = false;
    }
    if (id === generation) {
      publish({ ...latest, mode, coreRunning, tunAvailable });
    }
    return current;
  };

  const report = (error: unknown) => {
    env.notify(errorMessage(error));
  };

  const copy = async (
    labelKey: "shell.tray.copyMixedPort" | "shell.tray.copyExternalController",
    value: string,
  ) => {
    try {
      const result = await env.copyText(value);
      if (result === "failed") {
        env.notify(`${t(labelKey)}: ${t("shell.tray.copyFailed")}`);
      } else {
        env.notify(`${t(labelKey)}: ${value}`);
      }
    } catch (error) {
      report(error);
    }
  };

  const actions: TrayActions = {
    show,
    setMode: async (mode) => {
      if (!current.coreRunning) return;
      try {
        await env.patchMode(mode);
      } catch (error) {
        report(error);
      }
      await refresh();
    },
    toggleSystemProxy: async () => {
      const enabled = !current.systemProxy;
      try {
        await env.setSystemProxy(enabled);
      } catch (error) {
        report(error);
      }
      await refresh();
    },
    toggleTun: async () => {
      if (!current.tunAvailable) return;
      const enabled = !current.tunEnabled;
      try {
        await env.patchVerge(JSON.stringify({ enable_tun_mode: enabled }));
      } catch (error) {
        report(error);
      }
      await refresh();
    },
    copyMixedPort: async () => {
      await copy("shell.tray.copyMixedPort", String(readSyncState(env).mixedPort));
    },
    copyExternalController: async () => {
      await copy("shell.tray.copyExternalController", readSyncState(env).externalController);
    },
    restartCore: async () => {
      try {
        await env.restartCore();
      } catch (error) {
        report(error);
      }
      await refresh();
    },
  };

  return {
    state: () => current,
    subscribe: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    refresh,
    actions,
  };
}
