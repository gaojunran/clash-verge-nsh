// Runs work after the first frame is presented: the first frame should carry
// only the shell's initial render, not the core start, version probes, network
// checks or card loads. A hidden start has no first frame to wait for, and a
// visible window whose display link never ticks falls back to a short timer.
import { mainWindowOpen } from "./window";

let passed = false;
let waiting: (() => void)[] = [];

export function afterFirstFrame(fn: () => void) {
  if (passed) {
    fn();
    return;
  }
  if (waiting.length === 0) {
    const run = () => {
      if (passed) return;
      passed = true;
      const callbacks = waiting;
      waiting = [];
      for (const callback of callbacks) callback();
    };
    if (!mainWindowOpen()) {
      setTimeout(run, 0);
    } else {
      requestAnimationFrame(() => setTimeout(run, 0));
      setTimeout(run, 2000);
    }
  }
  waiting.push(fn);
}
