// The core's pushed streams (traffic, memory, connection count) as accessors the
// shell can read before the streams exist. They start after the first frame so
// module evaluation and the first commit do not wait for Native async calls.
import { effect, signal } from "nsh";
import { Native } from "clash-verge-native";

export interface TrafficSample {
  up: number;
  down: number;
  upTotal: number;
  downTotal: number;
}

export interface MemorySample {
  inuse: number;
  oslimit: number;
}

const trafficSample = signal<TrafficSample>({ up: 0, down: 0, upTotal: 0, downTotal: 0 });
const memorySample = signal<MemorySample>({ inuse: 0, oslimit: 0 });
const connectionCount = signal(0);

export const traffic = (): TrafficSample => trafficSample();
export const memory = (): MemorySample => memorySample();
export const connections = (): number => connectionCount();

let started = false;

export function startStreams() {
  if (started) return;
  started = true;
  void (async () => {
    try {
      const [trafficSource, memorySource, countSource] = await Promise.all([
        Native.traffic(),
        Native.memory(),
        Native.connectionsCount(),
      ]);
      effect(() => {
        const value = trafficSource();
        trafficSample.set({
          up: value.up,
          down: value.down,
          upTotal: value.upTotal,
          downTotal: value.downTotal,
        });
      });
      effect(() => {
        const value = memorySource();
        memorySample.set({ inuse: value.inuse, oslimit: value.oslimit });
      });
      effect(() => connectionCount.set(countSource()));
    } catch (error) {
      console.warn(`starting the core streams failed: ${error}`);
    }
  })();
}
