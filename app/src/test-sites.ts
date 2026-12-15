// The website list shared by the tests page and the home page's test card: the
// four sites upstream offers on a first launch (`test-card.tsx:53`), or what
// `verge.yaml`'s `test_list` overrides.
import { Native } from "clash-verge-native";

export interface TestItem {
  uid: string;
  name: string;
  url: string;
}

export interface SiteResult {
  url: string;
  status: number;
  delayMs: number;
  error: string;
}

export const DEFAULT_TEST_LIST: TestItem[] = [
  { uid: "apple", name: "Apple", url: "https://www.apple.com" },
  { uid: "github", name: "GitHub", url: "https://www.github.com" },
  { uid: "google", name: "Google", url: "https://www.google.com" },
  { uid: "youtube", name: "YouTube", url: "https://www.youtube.com" },
];

export function readTestList(): TestItem[] {
  try {
    const raw = (JSON.parse(Native.verge()) as {
      test_list?: Array<{ uid?: string; name?: string; url?: string }>;
    }).test_list;
    if (!Array.isArray(raw)) return DEFAULT_TEST_LIST;
    return raw.flatMap((item, index) => {
      const url = typeof item.url === "string" ? item.url.trim() : "";
      if (!url) return [];
      return [{
        uid: item.uid ?? `test-${index}`,
        name: typeof item.name === "string" && item.name.trim() ? item.name.trim() : url,
        url,
      }];
    });
  } catch {
    return DEFAULT_TEST_LIST;
  }
}
