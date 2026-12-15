// The main window's visibility: silent start keeps it unopened at launch so the
// app lives in the tray until the user asks for it; lightweight mode closes the
// window's UI tree while the process keeps running in the tray.
import { signal } from "nsh";
import { Window, isAvailable } from "nsh/desktop";
import { Native } from "clash-verge-native";

function startsSilent(): boolean {
  if (!isAvailable) return false;
  try {
    return JSON.parse(Native.verge())?.enable_silent_start === true;
  } catch {
    return false;
  }
}

/** Whether the main window is open; non-desktop targets always show the shell. */
export const mainWindowOpen = signal(isAvailable ? !startsSilent() : true);

export function showMainWindow() {
  if (!isAvailable) return;
  const win = Window.get("main");
  if (win) {
    win.focus();
    return;
  }
  mainWindowOpen.set(true);
  setTimeout(() => Window.get("main")?.focus(), 0);
}

export function toggleMainWindow() {
  if (!isAvailable) return;
  const win = Window.get("main");
  if (!win) {
    showMainWindow();
    return;
  }
  if (win.state()?.visible) win.hide();
  else win.focus();
}

export function enterLightweightMode() {
  if (!isAvailable) return;
  mainWindowOpen.set(false);
}
