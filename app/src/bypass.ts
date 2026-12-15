// The system proxy bypass list: split what the dialog textarea accepts
// (commas, newlines or semicolons), validate every entry against upstream's
// sysproxy-viewer rules and normalize to the platform separator.

export const LINUX_DEFAULT_BYPASS =
  "localhost,127.0.0.1,192.168.0.0/16,10.0.0.0/8,172.16.0.0/12,::1";

export function splitBypass(value: string): string[] {
  return value
    .split(/[,\n\r;]+/)
    .map((entry) => entry.trim())
    .filter(Boolean);
}

export function normalizeBypass(value: string, separator = ","): string {
  return splitBypass(value).join(separator);
}

export function bypassSeparator(defaultBypass: string): string {
  return defaultBypass.includes(";") ? ";" : ",";
}

function validIPv4(host: string, cidr: number | null): boolean {
  const parts = host.split(".");
  if (parts.length !== 4) return false;
  if (!parts.every((part) => /^\d{1,3}$/.test(part) && Number(part) <= 255)) return false;
  return cidr === null || (cidr >= 0 && cidr <= 32);
}

function validIPv6(host: string, cidr: number | null): boolean {
  if (!host.includes(":") || !/^[0-9a-fA-F:]+$/.test(host)) return false;
  if (host.split("::").length > 2) return false;
  const groups = host.split(":");
  if (groups.some((group) => group.length > 4 || (group !== "" && !/^[0-9a-fA-F]{1,4}$/.test(group)))) {
    return false;
  }
  const filled = groups.filter(Boolean).length;
  if (host.includes("::") ? filled >= 8 : groups.length !== 8) return false;
  return cidr === null || (cidr >= 0 && cidr <= 128);
}

const DOMAIN_LABEL = /^[A-Za-z0-9*](?:[A-Za-z0-9*-]*[A-Za-z0-9*])?$/;

function validDomain(host: string): boolean {
  if (host === "" || host.startsWith(".") || host.endsWith(".")) return false;
  return host.split(".").every((label) => label !== "" && DOMAIN_LABEL.test(label));
}

/** Upstream's bypass syntax: domain/wildcards, IPv4/IPv6 with optional CIDR, `<local>`, `localhost`. */
export function validBypassEntry(entry: string): boolean {
  if (/\s/.test(entry) || entry.includes("://")) return false;
  if (/^(localhost|localdomain|<local>)$/i.test(entry)) return true;
  const slash = entry.indexOf("/");
  if (slash !== -1 && entry.indexOf("/", slash + 1) !== -1) return false;
  const host = slash === -1 ? entry : entry.slice(0, slash);
  const cidrText = slash === -1 ? null : entry.slice(slash + 1);
  if (cidrText !== null && !/^\d{1,3}$/.test(cidrText)) return false;
  const cidr = cidrText === null ? null : Number(cidrText);
  if (host.includes(":")) return validIPv6(host, cidr);
  if (/^[\d.]+$/.test(host)) return validIPv4(host, cidr);
  if (cidr !== null) return false;
  return validDomain(host);
}

export function invalidBypassEntries(value: string): string[] {
  return splitBypass(value).filter((entry) => !validBypassEntry(entry));
}
