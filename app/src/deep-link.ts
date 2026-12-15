// Links that open the app (`clash://install-config?url=...`): NSH's `UrlScheme`
// delivers the URLs of the schemes declared in `nsh.json`, both on launch and to
// the running instance on a second launch (`singleInstance`). The parser is a
// port of upstream `crates/clash-verge-subscription/src/deep_link.rs`.
import { signal } from "nsh";
import { showMainWindow } from "./window";

export interface SubscriptionLink {
  url: string;
  name: string | null;
}

function parseAbsolute(value: string): URL | null {
  try {
    return new URL(value);
  } catch {
    return null;
  }
}

function percentDecode(value: string): string {
  try {
    return decodeURIComponent(value);
  } catch {
    return value;
  }
}

function decodeSubscriptionUrl(raw: string): string {
  if (parseAbsolute(raw)) return raw;
  // Only the outer name has meaning here. Partly encoded URLs can still
  // contain literal path and query delimiters.
  let candidate = raw;
  const marker = raw.indexOf("&name=");
  if (marker >= 0) {
    const value = raw.slice(0, marker);
    if (!/[\/?&]/.test(value)) candidate = value;
  }
  for (let step = 0; step < 2; step += 1) {
    const decoded = percentDecode(candidate);
    if (decoded === candidate) break;
    candidate = decoded;
    if (parseAbsolute(candidate)) break;
  }
  return candidate;
}

export function decodeSubscriptionLink(raw: string): SubscriptionLink | null {
  const link = parseAbsolute(raw);
  if (!link) return null;
  const scheme = link.protocol.replace(/:$/, "").toLowerCase();
  if (scheme !== "clash" && scheme !== "clash-verge") return null;
  const query = link.search.startsWith("?") ? link.search.slice(1) : link.search;
  if (!query) return null;
  let rawUrl: string | undefined;
  if (query.startsWith("url=")) {
    rawUrl = query.slice(4);
  } else {
    const at = query.indexOf("&url=");
    if (at >= 0) rawUrl = query.slice(at + 5);
  }
  if (rawUrl === undefined) return null;
  const name = new URLSearchParams(query).get("name");
  return { url: decodeSubscriptionUrl(rawUrl.trim()), name };
}

/** The link waiting for the user's confirmation in the import dialog. */
export const deepLinkImport = signal<SubscriptionLink | null>(null);

/** Takes one link from the OS: validates it, wakes the window and asks first. */
export function receiveDeepLink(raw: string): boolean {
  const link = decodeSubscriptionLink(raw);
  if (!link) {
    console.warn("deep link ignored: not a clash subscription link");
    return false;
  }
  console.info("deep link received: asking to import a subscription");
  deepLinkImport.set(link);
  showMainWindow();
  return true;
}
