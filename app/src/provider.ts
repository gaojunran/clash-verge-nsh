// What the two provider dialogs share: the shapes `Native.proxyProviders()` and
// `Native.ruleProviders()` return, and the update-time formatting both show.
export interface ProxyProviderSummary {
  name: string;
  type: string;
  vehicleType: string;
  updatedAt?: string | null;
  proxyCount: number;
}

export interface RuleProviderSummary {
  name: string;
  type: string;
  vehicleType: string;
  updatedAt?: string | null;
  ruleCount: number;
  behavior: string;
  format: string;
}

/** Upstream's `dayjs(updatedAt)` shown as local `YYYY-MM-DD HH:mm:ss`. */
export function formatProviderTime(value: string | null | undefined): string {
  if (!value) return "-";
  const date = new Date(value);
  if (Number.isNaN(date.getTime()) || date.getUTCFullYear() <= 1) return "-";
  const pad = (part: number) => String(part).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(
    date.getHours(),
  )}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`;
}
