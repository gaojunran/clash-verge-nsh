// Scheduled subscription auto update: the shell polls the Rust timer's latest
// run once a second, notifies for a new run and makes a mounted profiles page
// re-read its summary. The timer itself lives in Rust (`docs/profiles-geo.md`).
import { Notifications } from "nsh";
import { t } from "nsh/i18n";
import { Native } from "clash-verge-native";
import { bumpProfileSummary } from "./profile-summary";

export interface AutoUpdateResult {
  uid: string;
  name: string;
  success: boolean;
  message: string;
  at: number;
}

export interface AutoUpdateStatus {
  lastRunAt: number;
  results: AutoUpdateResult[];
}

let seenRun = 0;

/** Resets the poll baseline; tests call this before driving a new status sequence. */
export function resetProfileAutoUpdatePoll() {
  seenRun = 0;
}

/** Reads the latest run and reports a new one through a notification. */
export async function pollProfileAutoUpdate() {
  let status: AutoUpdateStatus;
  try {
    status = JSON.parse(await Native.profileAutoUpdateStatus()) as AutoUpdateStatus;
  } catch {
    return;
  }
  if (!status || typeof status.lastRunAt !== "number" || status.lastRunAt <= 0) return;
  if (seenRun === 0) {
    seenRun = status.lastRunAt;
    return;
  }
  if (status.lastRunAt <= seenRun) return;
  seenRun = status.lastRunAt;
  const results = Array.isArray(status.results) ? status.results : [];
  if (results.length === 0) return;
  const updated = results.filter((result) => result.success).length;
  const details = results
    .map((result) =>
      result.success
        ? `${result.name || result.uid}: ${t("shell.profiles.autoUpdate.updated")}`
        : `${result.name || result.uid}: ${result.message}`,
    )
    .join("; ");
  Notifications.show({
    id: "clash-verge-profile-auto-update",
    title: t("shell.profiles.autoUpdate.notificationTitle"),
    body: t("shell.profiles.autoUpdate.summary", {
      updated,
      total: results.length,
      details,
    }),
  }).catch(() => {});
  bumpProfileSummary();
}

/** Parses the current status for the profiles page's per-card result lines. */
export async function readProfileAutoUpdateStatus(): Promise<AutoUpdateStatus | null> {
  try {
    const status = JSON.parse(await Native.profileAutoUpdateStatus()) as AutoUpdateStatus;
    return status && typeof status.lastRunAt === "number" ? status : null;
  } catch {
    return null;
  }
}
