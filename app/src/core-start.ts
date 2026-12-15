// Bumped when the launch-time core start resolves, so a page mounted before the
// core was ready re-reads the proxy view instead of waiting for its next tick.
import { signal } from "nsh";

export const coreStartVersion = signal(0);

export function bumpCoreStart() {
  coreStartVersion.update((version) => version + 1);
}
