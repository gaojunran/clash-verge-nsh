// The proxies page's provider dialog and chain mode, then the persisted chain
// items upstream keeps in localStorage (`proxy-chain-items`). NSH Storage is the
// equivalent store; items remember enough of a record to rebind after a poll.
import type { ProxyRecord, ProxyView } from "./proxy-view";

export const CHAIN_MODE_KEY = "proxy-chain-mode-enabled";
export const CHAIN_ITEMS_KEY = "proxy-chain-items";
export const CHAIN_GROUP_KEY = "proxy-chain-group";
export const CHAIN_EXIT_KEY = "proxy-chain-exit-node";

/** One provider as the dialog lists it (`Native.proxyProviders()`). */
export interface ProxyProviderSummary {
  name: string;
  type: string;
  vehicleType: string;
  updatedAt?: string | null;
  proxyCount: number;
}

/** One node in the chain: entry first, exit last. */
export interface ProxyChainItem {
  name: string;
  recordId: string;
  type: string;
  delay: number;
  provider: string;
  proxyName: string;
}

export interface ResolvedChainItem extends ProxyChainItem {
  resolved: boolean;
}

export function parseChainItems(raw: string | null): ProxyChainItem[] {
  if (!raw) return [];
  try {
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed.flatMap((value): ProxyChainItem[] => {
      if (!value || typeof value !== "object") return [];
      const item = value as Record<string, unknown>;
      if (typeof item.name !== "string" || !item.name) return [];
      return [{
        name: item.name,
        recordId: typeof item.recordId === "string" ? item.recordId : "",
        type: typeof item.type === "string" ? item.type : "",
        delay: typeof item.delay === "number" ? item.delay : -1,
        provider: typeof item.provider === "string" ? item.provider : "",
        proxyName: typeof item.proxyName === "string" ? item.proxyName : item.name,
      }];
    });
  } catch {
    return [];
  }
}

function sameRecord(record: ProxyRecord, item: ProxyChainItem): boolean {
  if (item.provider === "") {
    return record.source.kind === "core" && record.source.proxyName === item.proxyName;
  }
  return (
    record.source.kind === "provider" &&
    record.source.providerName === item.provider &&
    record.source.proxyName === item.proxyName
  );
}

function findRecord(view: ProxyView | null, item: ProxyChainItem): ProxyRecord | undefined {
  if (!view) return undefined;
  const direct = view.records[item.recordId];
  if (direct && direct.name === item.name && sameRecord(direct, item)) return direct;
  return Object.values(view.records).find(
    (record) => record.name === item.name && sameRecord(record, item),
  );
}

/** Re-reads each chain item's delay and type from the latest view. */
export function rebindChain(view: ProxyView | null, items: ProxyChainItem[]): ResolvedChainItem[] {
  return items.map((item) => {
    const record = findRecord(view, item);
    if (!record) return { ...item, resolved: false };
    const last = record.history.at(-1);
    return {
      ...item,
      recordId: record.recordId,
      type: record.type,
      delay: last ? last.delay : -1,
      resolved: true,
    };
  });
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
