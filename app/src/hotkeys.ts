// Global hotkeys through NSH's `nsh/desktop` GlobalShortcut, using upstream's
// `verge.yaml` format (`{function},{keystroke}`) and its function table.
import { signal } from "nsh";
import { GlobalShortcut, isAvailable } from "nsh/desktop";
import type { TranslationKey } from "nsh/i18n";
import { Native } from "clash-verge-native";
import { enterLightweightMode, toggleMainWindow } from "./window";

export type HotkeyFunction =
  | "open_or_close_dashboard"
  | "clash_mode_rule"
  | "clash_mode_global"
  | "clash_mode_direct"
  | "toggle_system_proxy"
  | "toggle_tun_mode"
  | "entry_lightweight_mode"
  | "reactivate_profiles";

/** Upstream's `HOTKEY_FUNC` table (`hotkey-viewer.tsx:21-30`). */
export const HOTKEY_FUNCTIONS: { id: HotkeyFunction; label: TranslationKey }[] = [
  { id: "open_or_close_dashboard", label: "settings.modals.hotkey.functions.openOrCloseDashboard" },
  { id: "clash_mode_rule", label: "settings.modals.hotkey.functions.rule" },
  { id: "clash_mode_global", label: "settings.modals.hotkey.functions.global" },
  { id: "clash_mode_direct", label: "settings.modals.hotkey.functions.direct" },
  { id: "toggle_system_proxy", label: "settings.modals.hotkey.functions.toggleSystemProxy" },
  { id: "toggle_tun_mode", label: "settings.modals.hotkey.functions.toggleTunMode" },
  { id: "entry_lightweight_mode", label: "settings.modals.hotkey.functions.entryLightweightMode" },
  { id: "reactivate_profiles", label: "settings.modals.hotkey.functions.reactivateProfiles" },
];

/** Bumped after the settings dialog saves, so the app re-registers at once. */
export const hotkeysVersion = signal(0);

const FUNCTION_IDS = new Set<string>(HOTKEY_FUNCTIONS.map((entry) => entry.id));

function readVerge(): Record<string, unknown> {
  try {
    const value = JSON.parse(Native.verge());
    return value && typeof value === "object" ? value : {};
  } catch {
    return {};
  }
}

/** Turns `verge.yaml`'s hotkey list into `function → keystroke`. */
export function parseHotkeys(list: unknown): Record<string, string> {
  const map: Record<string, string> = {};
  if (!Array.isArray(list)) return map;
  for (const item of list) {
    if (typeof item !== "string") continue;
    const comma = item.indexOf(",");
    if (comma < 0) continue;
    const func = item.slice(0, comma).trim();
    const key = item.slice(comma + 1).trim();
    if (func && key && FUNCTION_IDS.has(func)) map[func] = key;
  }
  return map;
}

/** Builds the `{function},{keystroke}` strings saved in `verge.yaml`. */
export function formatHotkeys(map: Record<string, string>): string[] {
  return HOTKEY_FUNCTIONS.map(({ id }) => {
    const key = (map[id] ?? "").trim();
    return key ? `${id},${key}` : "";
  }).filter(Boolean);
}

function nshShortcut(key: string): string {
  return key
    .split("+")
    .map((part) => part.trim())
    .filter(Boolean)
    .map((part) => (part.toLowerCase() === "plus" ? "plus" : part))
    .join("+");
}

async function runAction(func: HotkeyFunction): Promise<void> {
  switch (func) {
    case "open_or_close_dashboard":
      toggleMainWindow();
      return;
    case "clash_mode_rule":
    case "clash_mode_global":
    case "clash_mode_direct":
      await Native.patchClashConfig(JSON.stringify({ mode: func.slice("clash_mode_".length) }));
      return;
    case "toggle_system_proxy": {
      const next = readVerge().enable_system_proxy !== true;
      await Native.enableSystemProxy(next);
      return;
    }
    case "toggle_tun_mode": {
      const next = readVerge().enable_tun_mode !== true;
      await Native.patchVerge(JSON.stringify({ enable_tun_mode: next }));
      return;
    }
    case "entry_lightweight_mode":
      enterLightweightMode();
      return;
    case "reactivate_profiles":
      await Native.generateConfig();
      if (Native.coreStatus().mode !== "notRunning") await Native.coreReload();
      return;
  }
}

let generation = 0;

/** Unregisters the old bindings and applies `verge.yaml`'s current table. */
export function syncHotkeys() {
  if (!isAvailable) return;
  const token = ++generation;
  try {
    GlobalShortcut.unregisterAll();
  } catch (error) {
    console.warn(`hotkeys: could not clear old bindings: ${error}`);
  }
  const verge = readVerge();
  if (verge.enable_global_hotkey === false) return;
  const map = parseHotkeys(verge.hotkeys);
  for (const { id } of HOTKEY_FUNCTIONS) {
    const key = map[id];
    if (!key) continue;
    const shortcut = nshShortcut(key);
    if (!shortcut) continue;
    try {
      const pending = GlobalShortcut.register(shortcut, () => {
        void runAction(id).catch((error) => console.warn(`hotkey ${id} (${shortcut}): ${error}`));
      });
      void Promise.resolve(pending)
        .then((registered) => {
          if (token !== generation) {
            try {
              GlobalShortcut.unregister(shortcut);
            } catch {
              // A newer save already cleared it.
            }
            return;
          }
          if (!registered) console.warn(`hotkey ${id}: ${shortcut} is taken by another app`);
        })
        .catch((error) => console.warn(`hotkey ${id} (${shortcut}): ${error}`));
    } catch (error) {
      console.warn(`hotkey ${id} (${shortcut}): ${error}`);
    }
  }
}

export function clearHotkeys() {
  generation += 1;
  if (!isAvailable) return;
  try {
    GlobalShortcut.unregisterAll();
  } catch {
    // Nothing registered on this platform.
  }
}
