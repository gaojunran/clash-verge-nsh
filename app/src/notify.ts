// System notifications for background events (tray copy results, subscription
// updates, service installation and abnormal core exits), so they reach the
// user even while the window is hidden in the tray.
import { Notifications } from "nsh";
import { perfMark } from "./perf";

export function notifyEvent(id: string, body: string, title = "Clash Verge") {
  Notifications.show({ id, title, body }).catch(() => {});
}

export interface CoreWatchStatus {
  mode: string;
  lastError: string;
}

/**
 * Watches the synchronous core status for a running -> notRunning transition
 * that carries `last_error` (an abnormal exit; explicit stops clear it).
 */
export function startCoreExitWatcher(
  read: () => CoreWatchStatus,
  report: (lastError: string) => void,
  schedule: (tick: () => void, ms: number) => () => void = (tick, ms) => {
    const id = setInterval(tick, ms);
    return () => clearInterval(id);
  },
): () => void {
  let wasRunning = read().mode !== "notRunning";
  return schedule(() => {
    perfMark("core-exit-tick");
    const status = read();
    const running = status.mode !== "notRunning";
    if (wasRunning && !running && status.lastError !== "") report(status.lastError);
    wasRunning = running;
  }, 1000);
}
