// The app's appearance, as upstream keeps it: `verge.yaml`'s `theme_mode`, read at
// launch and written back when the sidebar switches it. `nsh.json`'s `appearance`
// ("system") is only what a window shows before this runs. The platform tokens are
// merged into the theme before the first render (`docs/native-design-plan.md` §5.1).
import { setColorScheme, setTheme, signal } from "nsh";
import { Native } from "clash-verge-native";
import { themeForPlatform } from "./platform";

export type ThemeMode = "light" | "dark" | "system";

export const THEME_MODES: ThemeMode[] = ["light", "dark", "system"];

const stored = (): ThemeMode => {
  const mode = JSON.parse(Native.verge())?.theme_mode;
  return THEME_MODES.includes(mode) ? mode : "system";
};

export const themeMode = signal<ThemeMode>(stored());

/** Sets the app's theme (platform tokens merged) and the initial color scheme. */
export function applyTheme() {
  setTheme(themeForPlatform());
  setColorScheme(themeMode());
}

/** Shows `mode` at once and keeps it in `verge.yaml` for the next launch. */
export function setThemeMode(mode: ThemeMode) {
  themeMode.set(mode);
  setColorScheme(mode);
  Native.patchVerge(JSON.stringify({ theme_mode: mode })).catch((error) =>
    console.warn(`theme_mode=${mode} is shown but not saved: ${error}`),
  );
}
