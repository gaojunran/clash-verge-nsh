// The `verge.yaml` display settings the app reads as it draws: the settings page
// writes them, and the sidebar and home cards follow them at once.
import { signal } from "nsh";
import { Native } from "clash-verge-native";

interface DisplaySettings {
  enable_memory_usage?: boolean;
  traffic_graph?: boolean;
}

const stored = (): DisplaySettings => JSON.parse(Native.verge()) as DisplaySettings;

const save = (field: string, value: boolean) =>
  Native.patchVerge(JSON.stringify({ [field]: value })).catch((error) =>
    console.warn(`${field}=${value} is shown but not saved: ${error}`),
  );

export const memoryUsage = signal(stored().enable_memory_usage ?? true);

/** Shows or hides the core's memory in the sidebar and home traffic card. */
export function setMemoryUsage(value: boolean) {
  memoryUsage.set(value);
  void save("enable_memory_usage", value);
}

export const trafficGraph = signal(stored().traffic_graph ?? true);

/** Shows or hides the traffic graph on the home page. */
export function setTrafficGraph(value: boolean) {
  trafficGraph.set(value);
  void save("traffic_graph", value);
}
