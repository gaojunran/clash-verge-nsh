// What `Native.proxyView()` returns, field for field: upstream's
// `clash_verge_proxy_view::ProxyViewV1` (`crates/clash-verge-proxy-view/src/lib.rs`),
// which the Tauri app draws from as well. The Rust side assembles it and hands it over
// as JSON — the shape is that crate's, not this extension's — so the types below are a
// mirror written by hand, and they cover the fields these pages read rather than all of
// them (a field no page shows is a field no page needs to know).

import type { TranslationKey } from "nsh/i18n";

export interface DelayHistory {
  time: string;
  delay: number;
}

/** The capabilities every node and group reports, flattened into it by serde. */
export interface ProxyCapabilities {
  udp: boolean;
  xudp: boolean;
  tfo: boolean;
  mptcp: boolean;
  smux: boolean;
}

/** Where a record came from, which decides how its delay is measured. */
export type ProxySource =
  | { kind: "core"; proxyName: string }
  | { kind: "provider"; providerName: string; proxyName: string };

export interface ProxyRecord extends ProxyCapabilities {
  recordId: string;
  name: string;
  type: string;
  history: DelayHistory[];
  id?: string;
  hidden?: boolean;
  icon?: string;
  testUrl?: string;
  source: ProxySource;
}

/** A member of a group: another group, a record, or a name that resolved to neither. */
export type ProxyMember =
  | { kind: "group"; name: string }
  | { kind: "node"; name: string; recordId: string }
  | { kind: "unresolved"; name: string; reason: "missing" | "ambiguous" | "provider-unavailable" };

export interface ProxyGroup extends ProxyCapabilities {
  name: string;
  type: string;
  now?: string;
  fixed?: string;
  hidden?: boolean;
  icon?: string;
  testUrl?: string;
  history: DelayHistory[];
  members: ProxyMember[];
}

export interface ProxyProvider {
  name: string;
  vehicleType: "HTTP" | "File" | "Inline";
  updatedAt?: string;
  proxyRecordIds: string[];
}

export interface ProxyView {
  schemaVersion: number;
  /** `runtime` when the rendered config gave the order, `fallback` when the core did. */
  orderSource: "runtime" | "fallback";
  providerState: "ready" | "unavailable";
  global: ProxyGroup | null;
  direct: string | null;
  groups: ProxyGroup[];
  records: Record<string, ProxyRecord>;
  standalone: string[];
  providers: ProxyProvider[];
}

/** The last delay a node was measured at, or `-1` when it never was. */
export function delayOf(record: ProxyRecord | undefined): number {
  const last = record?.history.at(-1);
  return last ? last.delay : -1;
}

/** The node a group currently uses: `now` names it, `fixed` is what the user pinned. */
export function nowOf(view: ProxyView, group: ProxyGroup): ProxyRecord | null {
  const member = group.members.find((m) => m.name === group.now);
  return member?.kind === "node" ? (view.records[member.recordId] ?? null) : null;
}

// Upstream's thresholds (`src/components/home/current-proxy-card.tsx:197-231`): the
// same words for the same numbers, so the two apps read a delay the same way.
export function latencyKey(delay: number): TranslationKey {
  if (delay === -2) return "home.components.currentProxy.status.testing";
  if (delay < 0) return "home.components.currentProxy.status.untested";
  if (delay > 1e5) return "home.components.currentProxy.status.error";
  if (delay === 0 || delay >= 10000) return "home.components.currentProxy.status.timeout";
  if (delay >= 500) return "home.components.currentProxy.status.latencyHigh";
  if (delay >= 300) return "home.components.currentProxy.status.latencyMedium";
  if (delay >= 200) return "home.components.currentProxy.status.latencyGood";
  return "home.components.currentProxy.status.latencyExcellent";
}

/** The strategy a group's `type` is, in the words upstream translates. */
export function strategyKey(proxyType: string): TranslationKey {
  switch (proxyType) {
    case "URLTest":
      return "proxies.components.enums.strategies.url-test";
    case "Fallback":
      return "proxies.components.enums.strategies.fallback";
    case "LoadBalance":
      return "proxies.components.enums.strategies.load-balance";
    case "Relay":
      return "proxies.components.enums.strategies.relay";
    default:
      return "proxies.components.enums.strategies.select";
  }
}

/** Bytes as a size: `9.0 MB`, and `—` for nothing yet. */
export function bytes(total: number): string {
  const units = ["B", "KB", "MB", "GB"];
  let value = total;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return unit === 0 ? `${Math.round(value)} ${units[unit]}` : `${value.toFixed(1)} ${units[unit]}`;
}

/** Bytes as the traffic card writes them: `1.2 MB/s`, and `—` for nothing yet. */
export function byteRate(bytes: number): string {
  const units = ["B/s", "KB/s", "MB/s", "GB/s"];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return unit === 0 ? `${Math.round(value)} ${units[unit]}` : `${value.toFixed(1)} ${units[unit]}`;
}
