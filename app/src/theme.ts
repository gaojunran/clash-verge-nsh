// The app's appearance, as upstream keeps it: `verge.yaml`'s `theme_mode`, read at
// launch and written back when the sidebar switches it. `nsh.json`'s `appearance`
// ("system") is only what a window shows before this runs.
import { setColorScheme, signal } from "nsh";
import { Native } from "clash-verge-native";

export type ThemeMode = "light" | "dark" | "system";

export const THEME_MODES: ThemeMode[] = ["light", "dark", "system"];

const stored = (): ThemeMode => {
  const mode = JSON.parse(Native.verge())?.theme_mode;
  return THEME_MODES.includes(mode) ? mode : "system";
};

export const themeMode = signal<ThemeMode>(stored());

/** Shows `mode` at once and keeps it in `verge.yaml` for the next launch. */
export function setThemeMode(mode: ThemeMode) {
  themeMode.set(mode);
  setColorScheme(mode);
  Native.patchVerge(JSON.stringify({ theme_mode: mode })).catch((error) =>
    console.warn(`theme_mode=${mode} is shown but not saved: ${error}`),
  );
}
