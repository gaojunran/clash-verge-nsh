// Bumped after an import outside the profiles page (a deep link), so a mounted
// profiles page re-reads the summary instead of showing the old list.
import { signal } from "nsh";

export const profileSummaryVersion = signal(0);

export function bumpProfileSummary() {
  profileSummaryVersion.update((version) => version + 1);
}
