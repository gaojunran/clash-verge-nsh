// Startup and scroll timing lines (`CLASH_VERGE_PERF=1`), written through
// console.info to the app log with the same absolute epoch milliseconds the
// benchmark uses for launch and captured frames.
import { Native } from "clash-verge-native";

export const perfMode: string = (() => {
  try {
    return Native.perfExperiment() ?? "";
  } catch {
    return "";
  }
})();

export const perfEnabled: boolean = perfMode !== "" && perfMode !== "0" && perfMode !== "false";

const origin = Date.now();

export function perfMark(name: string) {
  if (!perfEnabled) return;
  const now = Date.now();
  console.info(`[perf] ${name} epoch=${now} since_js=${(now - origin).toFixed(1)}`);
}

perfMark("js-eval-start");
