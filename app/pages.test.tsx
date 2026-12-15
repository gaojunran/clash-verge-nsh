// The two pages P2-D adds, headless: what their cards read and what a press sends
// (`docs/p2-runtime.md` §2). The Rust extension is replaced by stand-ins, so these
// tests say nothing about the core — `cargo test` covers that against a real core —
// and everything about the shell: which calls a page makes, what it draws from the
// answers, and which one it sends when a mode or a node is switched.
import { expect, open, test } from "nsh/test";
import type { OpenOptions } from "nsh/test";
import type { MenuItem } from "nsh/desktop";
import { decodeSubscriptionLink } from "./src/deep-link";
import {
  buildTrayMenu,
  createTrayModel,
  formatTrayTooltip,
  startTrayTooltip,
  type TrayEnvironment,
} from "./src/tray";
import { invalidBypassEntries, normalizeBypass } from "./src/bypass";
import { startCoreExitWatcher } from "./src/notify";
import { formatProviderTime } from "./src/provider";
import { BUTTON_BASE_CLASS, buttonClass } from "./src/components/Button";
import { INPUT_BASE_CLASS } from "./src/components/Input";
import { SEGMENTED_INDICATOR_CLASS } from "./src/components/SegmentedControl";

/** One group with two nodes, the shape `ProxyViewV1` serializes to. */
const VIEW = {
  schemaVersion: 1,
  orderSource: "runtime",
  providerState: "ready",
  global: null,
  direct: "DIRECT",
  groups: [
    {
      name: "Select",
      type: "Selector",
      now: "node-a",
      history: [],
      udp: false,
      xudp: false,
      tfo: false,
      mptcp: false,
      smux: false,
      members: [
        { kind: "node", name: "node-a", recordId: "r-a" },
        { kind: "node", name: "node-b", recordId: "r-b" },
      ],
    },
  ],
  records: {
    "r-a": {
      recordId: "r-a",
      name: "node-a",
      type: "Http",
      history: [{ time: "2026-12-14T10:00:00Z", delay: 42 }],
      udp: false,
      xudp: false,
      tfo: false,
      mptcp: false,
      smux: false,
      source: { kind: "core", proxyName: "node-a" },
    },
    "r-b": {
      recordId: "r-b",
      name: "node-b",
      type: "Socks5",
      history: [],
      udp: false,
      xudp: false,
      tfo: false,
      mptcp: false,
      smux: false,
      source: { kind: "core", proxyName: "node-b" },
    },
  },
  standalone: [],
  providers: [],
};

/** The core the app would find if nothing were running: `coreStatus` says so. */
const NOT_RUNNING = { mode: "notRunning", pid: 0, since: 0, version: "", lastError: "" };

/** The home page's 12-column grid is the desktop window's; headless opens phone-sized by default. */
const DESKTOP = { width: 1100, height: 720 };

/**
 * The extension's exports as the shell calls them. A value stands in for what the
 * shell reads synchronously, a function for what it awaits; whatever a test does not
 * name keeps the real Rust one — which is why every test stubs what it touches.
 */
function modules(overrides: Record<string, unknown>): OpenOptions["modules"] {
  const defaults: Record<string, unknown> = {
    "Native.verge": JSON.stringify({ start_page: "/" }),
    "Native.coreStatus": NOT_RUNNING,
    "Native.corePath": "/opt/verge-mihomo",
    "Native.coreVersion": async () => "",
    "Native.serviceStatus": async () => ({ state: "notInstalled", version: "", protocol: "", detail: "" }),
    "Native.serviceRecovery": async () => ({
      available: false,
      desiredRunning: false,
      lastRecoveryAt: 0,
      detail: "",
    }),
    "Native.resumeTunCore": async () => {},
    "Native.startCoreOnLaunch": async () => {},
    "Native.enableTunMode": async () => {},
    "Native.systemInfo": {
      os: "Ubuntu 24.04 LTS",
      kernel: "6.8.0-generic",
      arch: "x86_64",
      memoryUsed: 4294967296,
      memoryTotal: 17179869184,
      uptime: 90061,
    },
    "Native.ipInfo": async () => ({
      ip: "203.0.113.7",
      countryCode: "JP",
      country: "Japan",
      region: "Tokyo",
      city: "Tokyo",
      organization: "Example ISP",
      asn: 64500,
      asnOrganization: "Example Org",
      longitude: 139.69,
      latitude: 35.68,
      timezone: "Asia/Tokyo",
      lastFetchTs: 1797240000000,
    }),
    "Native.checkUpdate": async () => null,
    "Native.proxyChain": [],
    "Native.replayProxyChain": async () => {},
  };
  const base = { ...defaults, ...overrides };
  const loaders: Record<string, unknown> = {};
  const pairs: [string, string][] = [
    ["Native.verge", "Native.loadVerge"],
    ["Native.appInfo", "Native.loadAppInfo"],
    ["Native.clashConfig", "Native.loadClashConfig"],
    ["Native.corePath", "Native.loadCorePath"],
    ["Native.systemInfo", "Native.loadSystemInfo"],
    ["Native.profileSummary", "Native.loadProfileSummary"],
    ["Native.systemLanguage", "Native.loadSystemLanguage"],
  ];
  for (const [syncName, loadName] of pairs) {
    if (loadName in overrides) continue;
    const value = base[syncName];
    if (value === undefined) continue;
    loaders[loadName] =
      typeof value === "function"
        ? async (...args: unknown[]) => (value as (...args: unknown[]) => unknown)(...args)
        : async () => value;
  }
  return { "clash-verge-native": { ...base, ...loaders } } as OpenOptions["modules"];
}

test("the cards say the core is not running rather than show numbers it never gave", async () => {
  const notRunning = async () => {
    throw new Error("the core's API needs a running core");
  };
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.mihomoVersion": notRunning,
      "Native.mihomoConfigs": notRunning,
      "Native.proxyView": notRunning,
    }),
  });

  await app.waitFor("text:the core's API needs a running core");
  // The clash-info and current-proxy cards keep their dashes: a version and a node
  // nothing measured are not `v0.0.0` and `none`.
  expect(app.texts()).toContain("—");
  expect(app.shows("text:0 ms")).toBe(false);
  expect(app.texts()).toContain("No subscription yet");
  expect(app.texts()).toContain("Core Version");
  expect(app.texts()).toContain("Traffic Stats");
});

test("the home cards show what the core reports, and a mode switch is a patch of one field", async () => {
  const patches: string[] = [];
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.mihomoVersion": async () => ({ version: "v1.19.35", meta: true }),
      "Native.mihomoConfigs": async () => ({ mode: "rule", mixedPort: 7890, logLevel: "info" }),
      "Native.proxyView": async () => JSON.stringify(VIEW),
      "Native.mihomoPatchConfig": async (patch: string) => {
        patches.push(patch);
      },
    }),
  });

  await app.waitFor("text:v1.19.35");
  expect(app.texts()).toContain("7890");
  // The group, the node it picked, and the delay that node was last measured at: the
  // chip holds the number, and the card's signal icon says what it means, as upstream's do.
  expect(app.texts()).toContain("Select");
  expect(app.texts()).toContain("node-a");
  expect(app.texts()).toContain("42");
  expect(app.shows("label:Excellent latency: 42")).toBe(true);
  // The pushed numbers come from the real Rust accessors — a stand-in cannot hand a
  // function back across the boundary — and with no core behind them they stay at
  // zero, which is what a card reading a stream that has said nothing shows.
  expect(app.texts()).toContain("Upload Speed");
  expect(app.texts()).toContain("Download Speed");
  expect(app.texts()).toContain("Active Connections");
  expect(app.texts()).toContain("Downloaded");
  expect(app.texts()).toContain("Uploaded");
  expect(app.texts()).toContain("Core Usage");
  expect(app.texts()).toContain("B/s");
  expect(app.texts()).toContain("0.00");
  expect(app.texts()).toContain("0");

  await app.press("id:mode-global");
  // One field, as JSON: the core applies a patch and keeps everything else.
  expect(patches).toEqual(['{"mode":"global"}']);
});

test("the home profile card's profiles button opens the profiles page", async () => {
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({}),
  });

  await app.press("id:home-profile-open");
  await app.waitFor("id:profiles-page");
  await app.waitFor("text:No subscriptions yet");
});

test("the current-proxy card's node select chooses a member of the group it shows", async () => {
  const chosen: [string, string][] = [];
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.mihomoVersion": async () => ({ version: "v1.19.35", meta: true }),
      "Native.mihomoConfigs": async () => ({ mode: "rule", mixedPort: 7890, logLevel: "info" }),
      "Native.proxyView": async () => JSON.stringify(VIEW),
      "Native.mihomoSelect": async (group: string, node: string) => {
        chosen.push([group, node]);
      },
    }),
  });

  await app.waitFor("text:v1.19.35");
  await app.press("id:current-node");
  await app.press("text:node-b");
  expect(chosen).toEqual([["Select", "node-b"]]);
});

test("the sidebar's appearance switch shows the scheme at once and keeps it in verge.yaml", async () => {
  const patches: string[] = [];
  const app = await open("./App.tsx", {
    ...DESKTOP,
    colorScheme: "light",
    modules: modules({
      "Native.verge": JSON.stringify({ start_page: "/", theme_mode: "light" }),
      "Native.patchVerge": async (patch: string) => {
        patches.push(patch);
        return "{}";
      },
    }),
  });

  const light = app.viewStyle("id:current-proxy")?.backgroundColor;
  await app.press("id:theme-dark");
  expect(patches).toEqual(['{"theme_mode":"dark"}']);
  // The card is `bg-surface`: white in the light theme, #1B1C20 once dark is shown.
  expect(light).toBe("#ffffffff");
  expect(app.viewStyle("id:current-proxy")?.backgroundColor).toBe("#1b1c20ff");
  expect(app.accessibility("id:theme-dark")?.selected).toBe(true);
});

test("the shell uses each platform's tokens on the first frame", async () => {
  const expected: ["macos" | "windows" | "linux", number, number][] = [
    ["macos", 208, 40],
    ["windows", 212, 40],
    ["linux", 208, 46],
  ];
  for (const [os, width, titleHeight] of expected) {
    const app = await open("./App.tsx", {
      ...DESKTOP,
      platform: os,
      colorScheme: "light",
      modules: modules({
        "Native.verge": JSON.stringify({ start_page: "/", theme_mode: "light" }),
      }),
    });
    await app.waitFor("id:sidebar-titlebar");
    expect(app.layout("id:sidebar")?.width).toBe(width);
    expect(app.layout("id:sidebar")?.height).toBe(DESKTOP.height);
    expect(app.layout("id:sidebar-titlebar")?.height).toBe(titleHeight);
    expect(app.layout("id:titlebar")?.height).toBe(titleHeight);
  }
});

test("every page shares the route panel background, header metrics and unspaced title", async () => {
  const app = await open("./App.tsx", {
    ...DESKTOP,
    colorScheme: "light",
    modules: modules({
      "Native.verge": JSON.stringify({ start_page: "/", language: "zh-CN", theme_mode: "light" }),
      "Native.systemLanguage": "zh-CN",
      "Native.patchVerge": async () => "{}",
    }),
  });

  const pages: [string, string][] = [
    ["home", "首页"],
    ["proxies", "代理组"],
    ["profiles", "订阅"],
    ["connections", "连接"],
    ["rules", "规则"],
    ["logs", "日志"],
    ["unlock", "测试"],
    ["settings", "设置"],
  ];
  const verify = async (background: string) => {
    for (const [route, title] of pages) {
      await app.press(`id:route-${route}`);
      await app.waitFor("id:page-header");
      await app.waitUntil(() => app.texts().includes(title));
      expect(app.viewStyle("id:page-panel")?.backgroundColor).toBe(background);
      expect(app.layout("id:page-header")?.height).toBe(48);
    }
  };

  await verify("#f4f4f6ff");
  await app.press("id:theme-dark");
  await verify("#111214ff");
});

test("the proxies page lists a group's members and a press chooses one", async () => {
  const chosen: [string, string][] = [];
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.mihomoVersion": async () => ({ version: "v1.19.35", meta: true }),
      "Native.mihomoConfigs": async () => ({ mode: "rule", mixedPort: 7890, logLevel: "info" }),
      "Native.proxyView": async () => JSON.stringify(VIEW),
      "Native.mihomoSelect": async (group: string, node: string) => {
        chosen.push([group, node]);
      },
    }),
  });

  await app.press("id:route-proxies");
  // Groups start folded, as upstream draws them: the header is there, its members are not.
  await app.waitFor("id:group-Select");
  expect(app.shows("id:member-Select-node-b")).toBe(false);
  await app.press("id:group-Select");
  await app.waitFor("id:member-Select-node-b");
  expect(app.texts()).toContain("42");
  expect(app.texts()).toContain("-");

  await app.press("id:member-Select-node-b");
  expect(chosen).toEqual([["Select", "node-b"]]);
});

/** The same view with a hidden group and node and a GLOBAL group to filter. */
const FILTERED_VIEW = {
  ...VIEW,
  global: {
    name: "GLOBAL",
    type: "Selector",
    now: "Select",
    history: [],
    udp: false,
    xudp: false,
    tfo: false,
    mptcp: false,
    smux: false,
    members: [
      { kind: "node" as const, name: "node-a", recordId: "r-a" },
      { kind: "node" as const, name: "hidden-node", recordId: "r-hidden" },
      { kind: "group" as const, name: "Select" },
      { kind: "group" as const, name: "HiddenGroup" },
    ],
  },
  groups: [
    {
      ...VIEW.groups[0],
      members: [
        ...VIEW.groups[0].members,
        { kind: "node" as const, name: "hidden-node", recordId: "r-hidden" },
      ],
    },
    {
      name: "HiddenGroup",
      type: "Selector",
      now: "node-a",
      history: [],
      udp: false,
      xudp: false,
      tfo: false,
      mptcp: false,
      smux: false,
      hidden: true,
      members: [{ kind: "node" as const, name: "node-a", recordId: "r-a" }],
    },
  ],
  records: {
    ...VIEW.records,
    "r-hidden": {
      ...VIEW.records["r-a"],
      recordId: "r-hidden",
      name: "hidden-node",
      hidden: true,
    },
  },
};

/** A view for the proxies toolbar: icons, hidden groups, three node delays and GLOBAL. */
const TOOLS_VIEW = {
  ...VIEW,
  global: {
    name: "GLOBAL",
    type: "Selector",
    now: "Select",
    history: [],
    udp: false,
    xudp: false,
    tfo: false,
    mptcp: false,
    smux: false,
    members: [
      { kind: "node" as const, name: "node-a", recordId: "r-a" },
      { kind: "node" as const, name: "node-b", recordId: "r-b" },
      { kind: "group" as const, name: "Select" },
      { kind: "group" as const, name: "HiddenGroup" },
    ],
  },
  groups: [
    {
      ...VIEW.groups[0],
      name: "Select",
      now: "node-a",
      icon: "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='32' height='32'%3E%3Crect width='32' height='32' fill='%2300ff00'/%3E%3C/svg%3E",
      members: [
        { kind: "node" as const, name: "node-a", recordId: "r-a" },
        { kind: "node" as const, name: "node-b", recordId: "r-b" },
        { kind: "node" as const, name: "node-c", recordId: "r-c" },
        { kind: "node" as const, name: "hidden-node", recordId: "r-hidden" },
      ],
    },
    {
      ...VIEW.groups[0],
      name: "Other",
      now: "node-b",
      icon: "<svg xmlns='http://www.w3.org/2000/svg' width='32' height='32'><rect width='32' height='32' fill='#007aff'/></svg>",
      members: [
        { kind: "node" as const, name: "node-b", recordId: "r-b" },
        { kind: "node" as const, name: "node-a", recordId: "r-a" },
      ],
    },
    {
      ...VIEW.groups[0],
      name: "Plain",
      now: "node-a",
      members: [{ kind: "node" as const, name: "node-a", recordId: "r-a" }],
    },
    {
      ...VIEW.groups[0],
      name: "HiddenGroup",
      now: "node-a",
      hidden: true,
      members: [{ kind: "node" as const, name: "node-a", recordId: "r-a" }],
    },
  ],
  records: {
    "r-a": {
      ...VIEW.records["r-a"],
      history: [{ time: "2026-12-14T10:00:00Z", delay: 300 }],
    },
    "r-b": {
      ...VIEW.records["r-b"],
      history: [{ time: "2026-12-14T10:00:00Z", delay: 20 }],
    },
    "r-c": {
      recordId: "r-c",
      name: "node-c",
      type: "Http",
      history: [{ time: "2026-12-14T10:00:00Z", delay: 500 }],
      udp: false,
      xudp: false,
      tfo: false,
      mptcp: false,
      smux: false,
      source: { kind: "core", proxyName: "node-c" },
    },
    "r-hidden": {
      ...VIEW.records["r-a"],
      recordId: "r-hidden",
      name: "hidden-node",
      hidden: true,
    },
  },
  standalone: [],
  providers: [],
};

const RUNNING_CORE = { mode: "sidecar", pid: 4242, since: 1797240000, version: "v1.19.35", lastError: "" };

test("the tests page draws latencies and websites and runs single and batch tests", async () => {
  const delayCalls: [string, string][] = [];
  const groupCalls: string[] = [];
  const siteCalls: string[] = [];
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.coreStatus": RUNNING_CORE,
      "Native.verge": JSON.stringify({
        start_page: "/",
        test_list: [
          { uid: "apple", name: "Apple", url: "https://www.apple.com" },
          { uid: "github", name: "GitHub", url: "https://www.github.com" },
        ],
      }),
      "Native.proxyView": async () => JSON.stringify(VIEW),
      "Native.mihomoDelay": async (name: string, provider: string) => {
        delayCalls.push([name, provider]);
        return 88;
      },
      "Native.delayNodes": async (group: string) => {
        groupCalls.push(group);
        return [
          { name: "node-a", proxyName: "node-a", provider: "", delay: 11, error: "" },
          { name: "node-b", proxyName: "node-b", provider: "", delay: 0, error: "" },
        ];
      },
      "Native.testDelay": async (url: string) => {
        siteCalls.push(url);
        return url.includes("apple")
          ? { url, status: 200, delayMs: 123, error: "" }
          : { url, status: 0, delayMs: 10000, error: "timed out after 10s" };
      },
    }),
  });

  await app.press("id:route-unlock");
  await app.waitFor("id:tests-page");
  await app.waitFor("id:tests-node-r-a");
  expect(app.texts()).toContain("Test");
  expect(app.texts()).toContain("Test All");
  expect(app.texts()).toContain("Node Latency");
  expect(app.texts()).toContain("Website Tests");
  expect(app.texts()).toContain("node-a");
  expect(app.texts()).toContain("42");
  expect(app.texts()).toContain("Apple");
  expect(app.texts()).toContain("https://www.apple.com");
  expect(app.texts()).toContain("GitHub");
  expect(app.texts()).toContain("Not tested");

  await app.press("id:tests-node-delay-r-a");
  await app.waitUntil(() => delayCalls.length === 1);
  expect(delayCalls).toEqual([["node-a", ""]]);
  await app.waitFor("text:88");

  await app.press("id:tests-site-test-apple");
  await app.waitUntil(() => siteCalls.length === 1);
  expect(siteCalls).toEqual(["https://www.apple.com"]);
  await app.waitFor("text:123 ms");
  expect(app.texts()).toContain("200");

  await app.press("id:tests-all");
  await app.waitUntil(() => groupCalls.length === 1 && siteCalls.length === 3);
  expect(groupCalls).toEqual([""]);
  expect(siteCalls).toEqual([
    "https://www.apple.com",
    "https://www.apple.com",
    "https://www.github.com",
  ]);
  await app.waitFor("text:11");
  await app.waitFor("text:10000 ms");
  expect(app.texts()).toContain("Timeout");
});

test("the tests page falls back to the four default sites and shows the empty state without a core", async () => {
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.coreStatus": RUNNING_CORE,
      "Native.proxyView": async () => JSON.stringify(VIEW),
    }),
  });
  await app.press("id:route-unlock");
  await app.waitFor("id:tests-site-apple");
  expect(app.texts()).toContain("Apple");
  expect(app.texts()).toContain("GitHub");
  expect(app.texts()).toContain("Google");
  expect(app.texts()).toContain("YouTube");
  expect(app.texts()).toContain("https://www.youtube.com");

  const stopped = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({}),
  });
  await stopped.press("id:route-unlock");
  await stopped.waitFor("text:The core is not running");
  expect(stopped.texts()).toContain("Start the core to test node latency and website connectivity.");
  expect(stopped.shows("id:tests-all")).toBe(true);
  expect(stopped.shows("id:tests-node-r-a")).toBe(false);
});

/** Two live connections in the shape the Rust snapshot accessor yields. */
const CONNECTIONS = {
  uploadTotal: 4096,
  downloadTotal: 8192,
  active: [
    {
      id: "c-1",
      host: "example.com:443",
      process: "curl",
      network: "tcp",
      kind: "HTTPS",
      source: "127.0.0.1:50000",
      destination: "93.184.216.34:443",
      chains: "DIRECT",
      rule: "Rule(DOMAIN-SUFFIX,example.com)",
      start: "2026-12-14T10:00:00Z",
      upload: 1024,
      download: 2048,
      uploadSpeed: 512,
      downloadSpeed: 1024,
    },
    {
      id: "c-2",
      host: "199.232.68.133:80",
      process: "",
      network: "udp",
      kind: "Tun",
      source: "127.0.0.1:50001",
      destination: "199.232.68.133:80",
      chains: "Select / node-a",
      rule: "Match",
      start: "2026-12-14T10:00:05Z",
      upload: 100,
      download: 200,
      uploadSpeed: 0,
      downloadSpeed: 0,
    },
  ],
};

const RUNNING = { mode: "sidecar", pid: 4242, since: 1797240000, version: "v1.19.35", lastError: "" };

test("the connections page draws live rows and filters them by host, rule or chains", async () => {
  const closed: string[] = [];
  let closeAllCalls = 0;
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.coreStatus": RUNNING,
      "Native.connections": async () => CONNECTIONS,
      "Native.closeConnection": async (id: string) => {
        closed.push(id);
      },
      "Native.closeAllConnections": async () => {
        closeAllCalls += 1;
      },
    }),
  });

  await app.press("id:route-connections");
  await app.waitFor("id:connection-c-1");
  await app.waitFor("id:connection-c-2");
  expect(app.texts()).toContain("example.com:443");
  expect(app.texts()).toContain("Rule(DOMAIN-SUFFIX,example.com)");
  expect(app.texts()).toContain("Select / node-a");
  expect(app.texts()).toContain("↑ 1.0 KB");
  expect(app.texts()).toContain("↓ 2.0 KB");
  expect(app.texts()).toContain("512 B/s");
  expect(app.texts()).toContain("1.0 KB/s");
  expect(app.texts()).toContain("HTTPS(tcp)");
  expect(app.texts()).toContain("curl");
  expect(app.texts().some((text) => /^\d\d-\d\d \d\d:\d\d:\d\d$/.test(text))).toBe(true);

  await app.press("id:connection-close-c-1");
  await app.waitUntil(() => closed.length === 1);
  expect(closed).toEqual(["c-1"]);

  await app.type("id:connections-search", "example.com");
  await app.waitUntil(() => !app.shows("id:connection-c-2"));
  expect(app.shows("id:connection-c-1")).toBe(true);

  await app.clear("id:connections-search");
  await app.type("id:connections-search", "SELECT");
  await app.waitUntil(() => !app.shows("id:connection-c-1"));
  expect(app.shows("id:connection-c-2")).toBe(true);

  await app.clear("id:connections-search");
  await app.type("id:connections-search", "match");
  await app.waitUntil(() => !app.shows("id:connection-c-1"));
  expect(app.shows("id:connection-c-2")).toBe(true);

  await app.press("id:connections-close-all");
  await app.waitUntil(() => closeAllCalls === 1);
  expect(closeAllCalls).toBe(1);
});

test("the connections page sorts by column headers and toggles direction", async () => {
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.coreStatus": RUNNING,
      "Native.connections": async () => CONNECTIONS,
    }),
  });
  await app.press("id:route-connections");
  await app.waitFor("id:connection-c-1");
  await app.waitFor("id:connection-c-2");
  const top = (id: string) => app.layout(id)!.y;
  // Default order is start time descending (c-2 started later).
  expect(top("id:connection-c-2")).toBeLessThan(top("id:connection-c-1"));

  // Upload: c-1 has 1.0 KB, c-2 has 100 B. First click sorts ascending.
  await app.press("id:connections-header-upload");
  await app.waitUntil(() => top("id:connection-c-2") < top("id:connection-c-1"));
  await app.press("id:connections-header-upload");
  await app.waitUntil(() => top("id:connection-c-1") < top("id:connection-c-2"));
  // A different header starts its own ascending sort: download speeds 1 KB/s vs 0.
  await app.press("id:connections-header-dlSpeed");
  await app.waitUntil(() => top("id:connection-c-2") < top("id:connection-c-1"));
  await app.press("id:connections-header-dlSpeed");
  await app.waitUntil(() => top("id:connection-c-1") < top("id:connection-c-2"));
  // Third click clears sorting and returns to the newest-first default.
  await app.press("id:connections-header-dlSpeed");
  await app.waitUntil(() => top("id:connection-c-2") < top("id:connection-c-1"));
});

test("the connections page hides columns, persists the choice and resets it", async () => {
  const app = await open("./App.tsx", {
    ...DESKTOP,
    storage: { "connection-table-visibility": JSON.stringify({ chains: false }) },
    modules: modules({
      "Native.coreStatus": RUNNING,
      "Native.connections": async () => CONNECTIONS,
    }),
  });
  await app.press("id:route-connections");
  await app.waitFor("id:connection-c-1");
  await app.waitUntil(() => !app.shows("id:connections-header-chains"));
  expect(app.texts()).not.toContain("Select / node-a");

  await app.press("id:connections-columns");
  await app.waitFor("id:connections-columns-dialog");
  expect(app.accessibility("id:connections-column-chains")?.checked).toBe("false");
  await app.press("id:connections-column-chains");
  await app.waitUntil(() => app.shows("id:connections-header-chains"));
  expect(JSON.parse(app.storage()["connection-table-visibility"])).toEqual({});

  await app.press("id:connections-column-dlSpeed");
  await app.waitUntil(() => !app.shows("id:connections-header-dlSpeed"));
  expect(JSON.parse(app.storage()["connection-table-visibility"])).toEqual({ dlSpeed: false });

  await app.press("id:connections-columns-reset");
  await app.waitUntil(() => app.shows("id:connections-header-dlSpeed"));
  expect(JSON.parse(app.storage()["connection-table-visibility"])).toEqual({});
  await app.press("id:connections-columns-close");
  await app.waitUntil(() => !app.shows("id:connections-columns-dialog"));
});

test("the connections page toggles pause and resume from the header", async () => {
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.coreStatus": RUNNING,
      "Native.connections": async () => CONNECTIONS,
    }),
  });
  await app.press("id:route-connections");
  await app.waitFor("id:connection-c-1");

  await app.press("id:connections-pause");
  await app.waitFor("text:Paused");
  expect(app.accessibility("id:connections-pause")?.label).toBe("Resume");
  expect(app.shows("id:connection-c-1")).toBe(true);

  await app.press("id:connections-pause");
  await app.waitUntil(() => !app.shows("text:Paused"));
  expect(app.accessibility("id:connections-pause")?.label).toBe("Pause");
  expect(app.shows("id:connection-c-1")).toBe(true);
});

test("clicking a connection row opens its detail dialog and closes it from there", async () => {
  const closed: string[] = [];
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.coreStatus": RUNNING,
      "Native.connections": async () => CONNECTIONS,
      "Native.closeConnection": async (id: string) => {
        closed.push(id);
      },
    }),
  });
  await app.press("id:route-connections");
  await app.waitFor("id:connection-c-1");
  await app.press("id:connection-open-c-1");
  await app.waitFor("id:connection-detail-dialog");
  expect(app.texts()).toContain("Connection Details");
  expect(app.texts()).toContain("127.0.0.1:50000");
  expect(app.texts()).toContain("93.184.216.34:443");
  expect(app.texts()).toContain("Rule(DOMAIN-SUFFIX,example.com)");
  await app.press("id:connection-detail-close-connection");
  await app.waitUntil(() => closed.length === 1);
  expect(closed).toEqual(["c-1"]);
  await app.waitUntil(() => !app.shows("id:connection-detail-dialog"));
});

test("the connections page shows the empty state when the core is not running", async () => {
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.connections": async () => ({ uploadTotal: 0, downloadTotal: 0, active: [] }),
    }),
  });

  await app.press("id:route-connections");
  await app.waitFor("text:The core is not running");
  expect(app.texts()).toContain("Start the core to see live connections.");
});

test("the connections page shows an error state when the stream cannot be read", async () => {
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.coreStatus": RUNNING,
      "Native.connections": async () => {
        throw new Error("connections unavailable");
      },
    }),
  });

  await app.press("id:route-connections");
  await app.waitFor("text:connections unavailable");
  expect(app.texts()).toContain("The operation failed");
  expect(app.shows("text:Retry")).toBe(true);
});

test("the settings page writes the appearance, start page and language it changes", async () => {
  const patches: string[] = [];
  const app = await open("./App.tsx", {
    ...DESKTOP,
    colorScheme: "light",
    modules: modules({
      "Native.verge": JSON.stringify({
        start_page: "/",
        theme_mode: "light",
        enable_memory_usage: true,
        traffic_graph: true,
        enable_external_controller: false,
      }),
      "Native.clashConfig": JSON.stringify({
        "mixed-port": 7890,
        "log-level": "info",
        "allow-lan": false,
        ipv6: true,
        "unified-delay": true,
        "external-controller": "127.0.0.1:9090",
        secret: "s3cret",
      }),
      "Native.appInfo": {
        dataDir: "/tmp/verge-data",
        profilesDir: "/tmp/verge-data/profiles",
        logsDir: "/tmp/verge-data/logs",
        runtimeConfig: "/tmp/verge-data/clash-verge.yaml",
        mixedPort: 7890,
        externalController: "127.0.0.1:9090",
        secret: "s3cret",
        clashCore: "verge-mihomo",
        logLevel: "info",
      },
      "Native.patchVerge": async (patch: string) => {
        patches.push(patch);
        return "{}";
      },
    }),
  });

  await app.press("id:route-settings");
  await app.waitFor("id:settings-system");
  expect(app.texts()).toContain("Clash Setting");
  expect(app.texts()).toContain("Clash Configuration");
  expect(app.texts()).toContain("info");
  expect(app.value("id:clash-mixed-port")).toBe("7890");
  expect(app.value("id:clash-controller-address")).toBe("127.0.0.1:9090");
  expect(app.value("id:clash-controller-secret")).toBe("s3cret");

  await app.press("id:setting-theme");
  await app.press("text:Dark");
  expect(patches).toEqual(['{"theme_mode":"dark"}']);
  expect(app.accessibility("id:theme-dark")?.selected).toBe(true);

  await app.press("id:setting-memory");
  expect(patches).toContain('{"enable_memory_usage":false}');
  expect(app.accessibility("id:setting-memory")?.checked).toBe("false");
  expect(app.shows("label:Core Usage")).toBe(false);

  await app.press("id:setting-traffic-graph");
  expect(patches).toContain('{"traffic_graph":false}');
  expect(app.accessibility("id:setting-traffic-graph")?.checked).toBe("false");

  await app.press("id:setting-start-page");
  await app.press("text:Proxies >> nth=1");
  expect(patches).toContain('{"start_page":"/proxies"}');

  await app.press("id:setting-language");
  await app.press("text:简体中文");
  await app.waitFor("text:外观与启动");
  expect(patches).toContain('{"language":"zh-CN"}');
});

test("the Clash settings card patches its fields and the external controller in order", async () => {
  const calls: string[] = [];
  const clash: Record<string, unknown> = {
    "mixed-port": 7890,
    "log-level": "info",
    "allow-lan": false,
    ipv6: true,
    "unified-delay": true,
    "external-controller": "127.0.0.1:9097",
    secret: "s3cret",
  };
  const verge: Record<string, unknown> = {
    start_page: "/",
    enable_external_controller: false,
  };
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.verge": JSON.stringify(verge),
      "Native.clashConfig": JSON.stringify(clash),
      "Native.patchVerge": async (patch: string) => {
        calls.push(`verge:${patch}`);
        Object.assign(verge, JSON.parse(patch));
        return JSON.stringify(verge);
      },
      "Native.patchClashConfig": async (patch: string) => {
        calls.push(`clash:${patch}`);
        Object.assign(clash, JSON.parse(patch));
        return JSON.stringify(clash);
      },
    }),
  });

  await app.press("id:route-settings");
  await app.waitFor("id:settings-clash-config");

  await app.clear("id:clash-mixed-port");
  await app.type("id:clash-mixed-port", "70000");
  await app.submit("id:clash-mixed-port");
  await app.waitFor("id:clash-config-error");
  expect(app.texts()).toContain("Enter a port between 1 and 65535");
  expect(calls).toEqual([]);

  await app.clear("id:clash-mixed-port");
  await app.type("id:clash-mixed-port", "7891");
  await app.submit("id:clash-mixed-port");
  await app.waitUntil(() => calls.includes('clash:{"mixed-port":7891}'));
  expect(app.shows("id:clash-config-error")).toBe(false);

  await app.press("id:clash-log-level");
  await app.press("text:debug");
  await app.waitUntil(() => calls.includes('clash:{"log-level":"debug"}'));
  await app.waitFor("text:debug");

  await app.press("id:clash-allow-lan");
  await app.waitUntil(() => calls.includes('clash:{"allow-lan":true}'));
  expect(app.accessibility("id:clash-allow-lan")?.checked).toBe("true");

  await app.press("id:clash-ipv6");
  await app.waitUntil(() => calls.includes('clash:{"ipv6":false}'));
  expect(app.accessibility("id:clash-ipv6")?.checked).toBe("false");

  const before = calls.length;
  await app.press("id:clash-external-controller");
  await app.waitUntil(() => calls.length === before + 2);
  expect(calls.slice(before)).toEqual([
    'verge:{"enable_external_controller":true}',
    'clash:{"external-controller":"127.0.0.1:9097","secret":"s3cret"}',
  ]);
  expect(app.accessibility("id:clash-external-controller")?.checked).toBe("true");
  expect(app.enabled("id:clash-controller-address")).toBe(true);
});

test("the Clash settings card shows a failed save in the card", async () => {
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.verge": JSON.stringify({ start_page: "/" }),
      "Native.clashConfig": JSON.stringify({ "mixed-port": 7890, "log-level": "info" }),
      "Native.patchClashConfig": async () => {
        throw new Error("the configuration was saved, but the core did not apply it: boom");
      },
    }),
  });

  await app.press("id:route-settings");
  await app.waitFor("id:settings-clash-config");
  await app.press("id:clash-log-level");
  await app.press("text:debug");
  await app.waitFor("id:clash-config-error");
  expect(app.texts()).toContain("the configuration was saved, but the core did not apply it: boom");
});

test("a failed external controller save switches the controller back off", async () => {
  const calls: string[] = [];
  const verge: Record<string, unknown> = {
    start_page: "/",
    enable_external_controller: false,
  };
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.verge": JSON.stringify(verge),
      "Native.clashConfig": JSON.stringify({
        "mixed-port": 7890,
        "log-level": "info",
        "external-controller": "127.0.0.1:9097",
        secret: "s3cret",
      }),
      "Native.patchVerge": async (patch: string) => {
        calls.push(`verge:${patch}`);
        Object.assign(verge, JSON.parse(patch));
        return JSON.stringify(verge);
      },
      "Native.patchClashConfig": async () => {
        throw new Error("patchClashConfig: \"external-controller\" is not valid");
      },
    }),
  });

  await app.press("id:route-settings");
  await app.waitFor("id:settings-clash-config");
  await app.press("id:clash-external-controller");
  await app.waitFor("id:clash-config-error");
  expect(app.texts()).toContain('patchClashConfig: "external-controller" is not valid');
  expect(app.accessibility("id:clash-external-controller")?.checked).toBe("false");
  expect(calls).toEqual([
    'verge:{"enable_external_controller":true}',
    'verge:{"enable_external_controller":false}',
  ]);
});

test("a language chosen on one launch starts the next one", async () => {
  let saved = JSON.stringify({ start_page: "/", theme_mode: "light", language: "en" });
  const app = await open("./App.tsx", {
    ...DESKTOP,
    colorScheme: "light",
    modules: modules({
      "Native.verge": saved,
      "Native.systemLanguage": "en",
      "Native.patchVerge": async (patch: string) => {
        saved = JSON.stringify({ ...JSON.parse(saved), ...JSON.parse(patch) });
        return saved;
      },
    }),
  });

  await app.press("id:route-settings");
  await app.waitFor("id:setting-language");
  await app.press("id:setting-language");
  await app.press("text:简体中文");
  await app.waitFor("text:外观与启动");
  expect(JSON.parse(saved).language).toBe("zh-CN");

  const next = await open("./App.tsx", {
    ...DESKTOP,
    colorScheme: "light",
    modules: modules({
      "Native.verge": saved,
      "Native.systemLanguage": "en",
    }),
  });
  await next.press("id:route-settings");
  await next.waitFor("text:外观与启动");
});

test("the profiles page lists subscriptions and generates and reloads the runtime config", async () => {
  const calls: string[] = [];
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.profileSummary": {
        current: "demo",
        items: [
          { uid: "Merge", name: "", type: "merge", updated: null },
          { uid: "Script", name: "", type: "script", updated: null },
          { uid: "demo", name: "Demo Subscription", type: "remote", updated: 1797244232 },
        ],
        chain: { merge: "Merge", script: "Script", rules: "Rules", proxies: "Proxies", groups: "Groups" },
      },
      "Native.generateConfig": async () => {
        calls.push("generate");
        return { path: "/home/demo/clash-verge.yaml", keys: ["proxies", "rules"], logs: {} };
      },
      "Native.reloadConfig": async () => {
        calls.push("reload");
      },
    }),
  });

  await app.press("id:route-profiles");
  await app.waitFor("id:profile-demo");
  await app.waitFor("text:Configuration generated");
  expect(app.texts()).toContain("Demo Subscription");
  expect(app.texts().some((text) => text.startsWith("Remote"))).toBe(true);
  expect(app.shows("id:profile-Merge")).toBe(false);
  expect(app.texts()).toContain("/home/demo/clash-verge.yaml");
  expect(app.texts()).toContain("2");
  expect(calls).toEqual(["generate"]);

  await app.press("id:profiles-reload");
  await app.waitFor("text:Configuration generated");
  expect(calls).toEqual(["generate", "reload", "generate"]);
});

test("the profiles page imports a subscription from a URL and shows the selected card", async () => {
  const imported: string[] = [];
  const next = {
    current: "Rimported",
    items: [
      { uid: "Merge", name: "", type: "merge", updated: null },
      { uid: "Script", name: "", type: "script", updated: null },
      {
        uid: "Rimported",
        name: "Imported Subscription",
        type: "remote",
        updated: 1797244232,
        url: "http://127.0.0.1:9000/sub.yaml",
        extra: { upload: 1, download: 1073741824, total: 10737418240, expire: 1800000000 },
      },
    ],
    chain: { merge: "Merge", script: "Script", rules: "Rules", proxies: "Proxies", groups: "Groups" },
  };
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.profileSummary": {
        current: null,
        items: [],
        chain: { merge: "Merge", script: "Script", rules: "Rules", proxies: "Proxies", groups: "Groups" },
      },
      "Native.importProfile": async (url: string) => {
        imported.push(url);
        return next;
      },
    }),
  });

  await app.press("id:route-profiles");
  await app.waitFor("text:No subscriptions yet");
  await app.press("id:profiles-import");
  await app.waitFor("id:profile-import-url");
  await app.type("id:profile-import-url", "http://127.0.0.1:9000/sub.yaml");
  await app.press("id:profile-import-submit");
  await app.waitFor("id:profile-Rimported");

  expect(imported).toEqual(["http://127.0.0.1:9000/sub.yaml"]);
  expect(app.texts()).toContain("Imported Subscription");
  expect(app.texts()).toContain("1.00 GB / 10.00 GB");
  expect(app.shows("id:profile-Rimported >> id:profile-generate")).toBe(true);
  expect(app.shows("id:profile-refresh-Rimported")).toBe(true);
  expect(app.shows("id:profile-import-url")).toBe(false);
});

test("the profiles page shows an import error in the dialog and keeps it open", async () => {
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.profileSummary": {
        current: null,
        items: [],
        chain: { merge: "Merge", script: "Script", rules: "Rules", proxies: "Proxies", groups: "Groups" },
      },
      "Native.importProfile": async () => {
        throw new Error("failed to fetch subscription with status 404 Not Found");
      },
    }),
  });

  await app.press("id:route-profiles");
  await app.press("id:profiles-import");
  await app.waitFor("id:profile-import-url");
  await app.type("id:profile-import-url", "http://127.0.0.1:9000/missing.yaml");
  await app.press("id:profile-import-submit");
  await app.waitFor("id:profile-import-error");

  expect(
    app.texts().some((text) => text.includes("failed to fetch subscription with status 404 Not Found")),
  ).toBe(true);
  expect(app.shows("id:profile-import-url")).toBe(true);
});

test("the profiles page selects, updates and deletes cards through the native module", async () => {
  const selected: string[] = [];
  const updated: string[] = [];
  const deleted: string[] = [];
  const dialogs: { title?: string | null; message?: string | null }[] = [];
  const summary = {
    current: "demo",
    items: [
      { uid: "Merge", name: "", type: "merge", updated: null },
      { uid: "Script", name: "", type: "script", updated: null },
      { uid: "demo", name: "Demo Subscription", type: "remote", updated: 1797244232 },
      { uid: "other", name: "Other Subscription", type: "remote", updated: 1797244000 },
    ],
    chain: { merge: "Merge", script: "Script", rules: "Rules", proxies: "Proxies", groups: "Groups" },
  };
  const refreshed = {
    ...summary,
    items: summary.items.map((item) =>
      item.uid === "demo"
        ? {
            ...item,
            updated: 1797249999,
            extra: { upload: 0, download: 1073741824, total: 10737418240, expire: 1800000000 },
          }
        : item,
    ),
  };
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.profileSummary": summary,
      "Native.generateConfig": async () => ({
        path: "/home/demo/clash-verge.yaml",
        keys: ["proxies", "rules"],
        logs: {},
      }),
      "Native.selectProfile": async (uid: string) => {
        selected.push(uid);
        return { path: "/home/demo/clash-verge.yaml", keys: ["proxies"], logs: {} };
      },
      "Native.updateProfile": async (uid: string) => {
        updated.push(uid);
        return refreshed;
      },
      "Native.deleteProfile": async (uid: string) => {
        deleted.push(uid);
        return { ...summary, items: summary.items.filter((item) => item.uid !== uid) };
      },
    }),
  });

  await app.press("id:route-profiles");
  await app.waitFor("id:profile-demo");
  await app.waitFor("text:Configuration generated");

  // Pressing the refresh button updates its card without selecting the card under it.
  await app.press("id:profile-refresh-demo");
  await app.waitUntil(() => app.texts().includes("1.00 GB / 10.00 GB"));
  expect(updated).toEqual(["demo"]);
  expect(selected).toEqual([]);

  // Pressing an unselected card selects it and moves the selected marker with it.
  await app.press("id:profile-other");
  await app.waitUntil(() => selected.length === 1);
  expect(selected).toEqual(["other"]);
  expect(app.shows("id:profile-other >> id:profile-generate")).toBe(true);

  await app.onDialog((dialog) => {
    dialogs.push(dialog);
    return dialog.buttons.includes("Delete") ? "Delete" : null;
  });
  await app.press("id:profile-delete-demo");
  await app.waitUntil(() => deleted.length === 1);
  expect(deleted).toEqual(["demo"]);
  expect(dialogs.length).toBe(1);
  expect(app.shows("id:profile-demo")).toBe(false);
});

test("the profiles page imports a local YAML from a picked path and from a dropped file", async () => {
  const imported: string[] = [];
  const empty = {
    current: null,
    items: [],
    chain: { merge: "Merge", script: "Script", rules: "Rules", proxies: "Proxies", groups: "Groups" },
  };
  const first = {
    current: "Lpicked",
    items: [
      { uid: "Merge", name: "", type: "merge", updated: null },
      { uid: "Script", name: "", type: "script", updated: null },
      { uid: "Lpicked", name: "Picked Local", type: "local", updated: 1797244232 },
    ],
    chain: empty.chain,
  };
  const second = {
    ...first,
    current: "Ldropped",
    items: [
      ...first.items,
      { uid: "Ldropped", name: "Dropped Local", type: "local", updated: 1797244240 },
    ],
  };
  const app = await open("./App.tsx", {
    ...DESKTOP,
    platform: "linux",
    modules: modules({
      "Native.profileSummary": empty,
      "Native.pickProfileFile": async () => "/tmp/Picked.yaml",
      "Native.importLocalProfile": async (path: string) => {
        imported.push(path);
        return path.includes("Dropped") ? second : first;
      },
    }),
  });

  await app.press("id:route-profiles");
  await app.waitFor("text:No subscriptions yet");
  expect(app.shows("id:profiles-chain")).toBe(false);
  await app.press("id:profiles-import-local");
  await app.waitFor("id:profile-local-dialog");
  await app.press("id:profile-local-browse");
  await app.waitUntil(() => app.accessibility("id:profile-local-submit")?.disabled === false);
  await app.press("id:profile-local-submit");
  await app.waitFor("id:profile-Lpicked");
  expect(imported).toEqual(["/tmp/Picked.yaml"]);
  expect(app.texts()).toContain("Picked Local");
  expect(app.shows("id:profile-local-dialog")).toBe(false);

  await app.dropFiles("id:profiles-page", ["file:///tmp/Dropped%20One.yaml"]);
  await app.waitFor("id:profile-Ldropped");
  expect(imported).toEqual(["/tmp/Picked.yaml", "file:///tmp/Dropped%20One.yaml"]);
  expect(app.texts()).toContain("Dropped Local");
});

test("the profiles page updates every remote subscription and shows the failed ones", async () => {
  const calls: string[] = [];
  const chain = { merge: "Merge", script: "Script", rules: "Rules", proxies: "Proxies", groups: "Groups" };
  const summary = {
    current: "demo",
    items: [
      { uid: "Merge", name: "", type: "merge", updated: null },
      { uid: "Script", name: "", type: "script", updated: null },
      { uid: "demo", name: "Demo Subscription", type: "remote", updated: 1797244232 },
      { uid: "other", name: "Other Subscription", type: "remote", updated: 1797244000 },
    ],
    chain,
  };
  const updated = {
    ...summary,
    items: summary.items.map((item) =>
      item.uid === "demo"
        ? {
            ...item,
            updated: 1797249999,
            extra: { upload: 0, download: 1073741824, total: 10737418240, expire: 1800000000 },
          }
        : item,
    ),
  };
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.profileSummary": summary,
      "Native.generateConfig": async () => ({
        path: "/home/demo/clash-verge.yaml",
        keys: ["proxies"],
        logs: {},
      }),
      "Native.updateAllProfiles": async () => {
        calls.push("updateAll");
        return {
          summary: updated,
          failures: [{ uid: "other", name: "Other Subscription", message: "status 500" }],
        };
      },
    }),
  });

  await app.press("id:route-profiles");
  await app.waitFor("id:profile-demo");
  await app.waitFor("text:Configuration generated");
  await app.press("id:profiles-update-all");
  await app.waitUntil(() => calls.length === 1);
  await app.waitUntil(() => app.texts().includes("1.00 GB / 10.00 GB"));
  expect(
    app.texts().some(
      (text) => text.includes("Other Subscription") && text.includes("status 500"),
    ),
  ).toBe(true);
  expect(app.accessibility("id:profiles-update-all")?.disabled).toBe(false);
});

test("the profiles page moves a subscription up and down and saves the new order", async () => {
  const moves: [string, string][] = [];
  const chain = { merge: "Merge", script: "Script", rules: "Rules", proxies: "Proxies", groups: "Groups" };
  const summary = {
    current: "demo",
    items: [
      { uid: "Merge", name: "", type: "merge", updated: null },
      { uid: "Script", name: "", type: "script", updated: null },
      { uid: "demo", name: "Demo Subscription", type: "remote", updated: 1797244232 },
      { uid: "other", name: "Other Subscription", type: "remote", updated: 1797244000 },
    ],
    chain,
  };
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.profileSummary": summary,
      "Native.generateConfig": async () => ({
        path: "/home/demo/clash-verge.yaml",
        keys: ["proxies"],
        logs: {},
      }),
      "Native.reorderProfile": async (uid: string, overUid: string) => {
        moves.push([uid, overUid]);
        return { ...summary, items: [summary.items[0], summary.items[1], summary.items[3], summary.items[2]] };
      },
    }),
  });

  await app.press("id:route-profiles");
  await app.waitFor("id:profile-demo");
  await app.waitFor("text:Configuration generated");
  expect(app.accessibility("id:profile-up-demo")?.disabled).toBe(true);
  expect(app.accessibility("id:profile-down-demo")?.disabled).toBe(false);
  expect(app.accessibility("id:profile-up-other")?.disabled).toBe(false);
  expect(app.accessibility("id:profile-down-other")?.disabled).toBe(true);

  await app.press("id:profile-down-demo");
  await app.waitUntil(() => moves.length === 1);
  expect(moves).toEqual([["demo", "other"]]);
  await app.waitUntil(() => app.accessibility("id:profile-up-other")?.disabled === true);
  expect(app.accessibility("id:profile-down-demo")?.disabled).toBe(true);
});

test("the profiles page edits a chain item in a textarea and rolls back a failed save", async () => {
  const reads: string[] = [];
  const saves: [string, string][] = [];
  const chain = { merge: "Merge", script: "Script", rules: "Rules", proxies: "Proxies", groups: "Groups" };
  const summary = {
    current: "demo",
    items: [
      { uid: "Merge", name: "", type: "merge", updated: null },
      { uid: "Script", name: "", type: "script", updated: null },
      { uid: "demo", name: "Demo Subscription", type: "remote", updated: 1797244232 },
    ],
    chain,
  };
  let attempt = 0;
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.profileSummary": summary,
      "Native.generateConfig": async () => ({
        path: "/home/demo/clash-verge.yaml",
        keys: ["proxies"],
        logs: {},
      }),
      "Native.readProfileFile": async (uid: string) => {
        reads.push(uid);
        return "prepend: []\n";
      },
      "Native.saveProfileFile": async (uid: string, content: string) => {
        saves.push([uid, content]);
        attempt += 1;
        if (attempt === 1) throw new Error("the rules file is not valid");
        return {
          summary,
          generated: {
            path: "/home/demo/updated.yaml",
            keys: ["proxies", "rules"],
            logs: {},
          },
        };
      },
    }),
  });

  await app.press("id:route-profiles");
  await app.waitFor("id:profile-demo");
  await app.waitFor("text:Configuration generated");
  expect(app.shows("id:profiles-chain")).toBe(true);
  await app.press("id:chain-edit-Rules");
  await app.waitFor("id:chain-editor-dialog");
  await app.waitFor("id:chain-editor-content");
  expect(reads).toEqual(["Rules"]);

  await app.clear("id:chain-editor-content");
  await app.type("id:chain-editor-content", "rules-edited");
  await app.press("id:chain-editor-save");
  await app.waitFor("id:chain-editor-error");
  expect(app.texts()).toContain("the rules file is not valid");
  expect(app.shows("id:chain-editor-dialog")).toBe(true);

  await app.press("id:chain-editor-save");
  await app.waitUntil(() => saves.length === 2);
  await app.waitUntil(() => !app.shows("id:chain-editor-dialog"));
  await app.waitUntil(() => app.texts().includes("/home/demo/updated.yaml"));
  expect(saves).toEqual([
    ["Rules", "rules-edited"],
    ["Rules", "rules-edited"],
  ]);
});

test("profile cards show subscription usage and expiry only when the header has them", async () => {
  const expire = 1893456000;
  const date = new Date(expire * 1000);
  const pad = (value: number) => String(value).padStart(2, "0");
  const expires = `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
  const chain = { merge: "Merge", script: "Script", rules: "Rules", proxies: "Proxies", groups: "Groups" };
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.profileSummary": {
        current: "demo",
        items: [
          { uid: "Merge", name: "", type: "merge", updated: null },
          { uid: "Script", name: "", type: "script", updated: null },
          {
            uid: "demo",
            name: "Demo Subscription",
            type: "remote",
            updated: 1797244232,
            extra: { upload: 1, download: 1073741824, total: 10737418240, expire },
          },
          { uid: "other", name: "Other Subscription", type: "remote", updated: 1797244000 },
        ],
        chain,
      },
      "Native.generateConfig": async () => ({
        path: "/home/demo/clash-verge.yaml",
        keys: ["proxies"],
        logs: {},
      }),
    }),
  });

  await app.press("id:route-profiles");
  await app.waitFor("id:profile-demo");
  expect(app.texts()).toContain("1.00 GB / 10.00 GB");
  expect(app.texts()).toContain(`Expires ${expires}`);
  expect(app.shows("id:profile-usage-other")).toBe(false);
  expect(app.shows("id:profile-expire-other")).toBe(false);
});

test("the logs page filters by level and category, searches, copies, pauses and clears", async () => {
  const LOG_ENTRIES = [
    { time: "2026-12-14T10:00:00Z", level: "debug", msg: "core started", kind: "core" },
    {
      time: "2026-12-14T10:00:01Z",
      level: "info",
      msg: "[TCP] 127.0.0.1:1 --> example.com:443 match Match using DIRECT",
      kind: "connection",
    },
    { time: "2026-12-14T10:00:02Z", level: "warning", msg: "slow upstream", kind: "proxy" },
    { time: "2026-12-14T10:00:03Z", level: "error", msg: "rule failed", kind: "rule" },
  ];
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({ "Native.coreLogs": LOG_ENTRIES }),
  });

  await app.press("id:route-logs");
  await app.waitFor("id:logs-page");
  expect(app.shows("id:connections-page")).toBe(false);
  for (const entry of LOG_ENTRIES) expect(app.texts()).toContain(entry.msg);
  expect(app.texts()).toContain("DEBUG");
  expect(app.texts()).toContain("WARNING");

  await app.press("id:logs-level");
  await app.press("text:Warning");
  await app.waitUntil(() => !app.shows("text:core started"));
  expect(app.shows("text:slow upstream")).toBe(true);
  expect(app.shows("text:rule failed")).toBe(false);

  await app.press("id:logs-level");
  await app.press("text:Error");
  await app.waitUntil(() => !app.shows("text:slow upstream"));
  expect(app.shows("text:rule failed")).toBe(true);
  expect(app.shows("text:core started")).toBe(false);

  await app.press("id:logs-level");
  await app.press("text:All levels");
  await app.waitUntil(() => app.shows("text:core started"));

  await app.press("id:logs-kind");
  await app.press("text:Connection");
  await app.waitUntil(() => !app.shows("text:slow upstream"));
  expect(app.shows("text:[TCP] 127.0.0.1:1 --> example.com:443 match Match using DIRECT")).toBe(true);
  expect(app.shows("text:core started")).toBe(false);

  await app.press("id:logs-kind");
  await app.press("text:All categories");
  await app.waitUntil(() => app.shows("text:slow upstream"));

  await app.type("id:logs-search", "slow");
  await app.waitUntil(() => !app.shows("text:core started"));
  expect(app.shows("text:slow upstream")).toBe(true);

  await app.press("id:logs-copy");
  await app.waitUntil(() =>
    app.clipboard() === "2026-12-14T10:00:02Z [WARNING] slow upstream",
  );

  await app.press("id:logs-pause");
  expect(app.accessibility("id:logs-pause")?.label).toBe("Resume");

  await app.clear("id:logs-search");
  await app.press("id:logs-clear");
  await app.waitFor("text:Nothing yet: the core writes here once it starts.");
  await app.wait(700);
  expect(app.shows("text:Nothing yet: the core writes here once it starts.")).toBe(true);
});

test("the proxies page drops hidden entries, shows GLOBAL only in global mode, and is empty in direct mode", async () => {
  let mode = "rule";
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.mihomoVersion": async () => ({ version: "v1.19.35", meta: true }),
      "Native.mihomoConfigs": async () => ({ mode, mixedPort: 7890, logLevel: "info" }),
      "Native.proxyView": async () => JSON.stringify(FILTERED_VIEW),
      "Native.mihomoPatchConfig": async (patch: string) => {
        mode = JSON.parse(patch).mode;
      },
    }),
  });

  await app.press("id:route-proxies");
  await app.waitFor("id:group-Select");
  expect(app.shows("id:group-HiddenGroup")).toBe(false);
  expect(app.shows("id:group-GLOBAL")).toBe(false);
  await app.press("id:group-Select");
  await app.waitFor("id:member-Select-node-b");
  expect(app.shows("id:member-Select-hidden-node")).toBe(false);

  await app.press("id:proxies-mode-global");
  // GLOBAL is flat in global mode: its members draw without a collapsible header.
  await app.waitFor("id:member-GLOBAL-node-a");
  expect(app.shows("id:group-GLOBAL")).toBe(false);
  expect(app.shows("id:group-Select")).toBe(true);
  expect(app.shows("id:member-GLOBAL-hidden-node")).toBe(false);

  await app.press("id:proxies-mode-direct");
  await app.waitFor("text:Direct Mode");
  expect(app.shows("id:group-Select")).toBe(false);
});

test("the proxies toolbar searches groups and nodes, sorts members and reveals hidden groups", async () => {
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.mihomoVersion": async () => ({ version: "v1.19.35", meta: true }),
      "Native.mihomoConfigs": async () => ({ mode: "rule", mixedPort: 7890, logLevel: "info" }),
      "Native.proxyView": async () => JSON.stringify(TOOLS_VIEW),
    }),
  });

  await app.press("id:route-proxies");
  await app.waitFor("id:group-Select");
  expect(app.shows("id:group-HiddenGroup")).toBe(false);
  expect(app.shows("id:group-icon-Select")).toBe(true);
  expect(app.layout("id:group-icon-Select")?.width).toBe(32);
  expect(app.layout("id:group-icon-Select")?.height).toBe(32);
  expect(app.shows("id:group-icon-Other")).toBe(true);
  expect(app.shows("id:group-icon-Plain")).toBe(false);

  await app.press("id:proxies-show-hidden");
  await app.waitFor("id:group-HiddenGroup");
  await app.press("id:proxies-show-hidden");
  await app.waitUntil(() => !app.shows("id:group-HiddenGroup"));

  await app.press("id:group-Select");
  await app.waitFor("id:member-Select-node-c");
  const top = (id: string) => app.layout(id)!.y;
  expect(top("id:member-Select-node-a")).toBeLessThan(top("id:member-Select-node-b"));
  expect(top("id:member-Select-node-b")).toBeLessThan(top("id:member-Select-node-c"));

  await app.press("id:proxies-sort");
  await app.press("text:Sort by delay");
  await app.waitUntil(() => top("id:member-Select-node-b") < top("id:member-Select-node-a"));
  expect(top("id:member-Select-node-a")).toBeLessThan(top("id:member-Select-node-c"));

  await app.press("id:proxies-sort");
  await app.press("text:Sort by name");
  await app.waitUntil(() => top("id:member-Select-node-a") < top("id:member-Select-node-b"));
  expect(top("id:member-Select-node-b")).toBeLessThan(top("id:member-Select-node-c"));

  await app.type("id:proxies-search", "node-a");
  await app.waitUntil(() => !app.shows("id:member-Select-node-b"));
  expect(app.shows("id:member-Select-node-a")).toBe(true);
  expect(app.shows("id:member-Select-hidden-node")).toBe(false);

  await app.clear("id:proxies-search");
  await app.type("id:proxies-search", "Other");
  await app.waitUntil(() => !app.shows("id:group-Select"));
  expect(app.shows("id:group-Other")).toBe(true);
  expect(app.shows("id:member-Other-node-b")).toBe(true);
  expect(app.shows("id:member-Other-node-a")).toBe(true);

  await app.clear("id:proxies-search");
  await app.type("id:proxies-search", "nothing-here");
  await app.waitFor("text:No matching proxies");

  const hidden = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.verge": JSON.stringify({ start_page: "/", enable_group_icon: false }),
      "Native.mihomoVersion": async () => ({ version: "v1.19.35", meta: true }),
      "Native.mihomoConfigs": async () => ({ mode: "rule", mixedPort: 7890, logLevel: "info" }),
      "Native.proxyView": async () => JSON.stringify(TOOLS_VIEW),
    }),
  });
  await hidden.press("id:route-proxies");
  await hidden.waitFor("id:group-Select");
  expect(hidden.shows("id:group-icon-Select")).toBe(false);
});

test("the proxies group header tests all nodes through delayNodes and recolors the latency pills", async () => {
  let current = TOOLS_VIEW;
  const groupCalls: string[] = [];
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.mihomoVersion": async () => ({ version: "v1.19.35", meta: true }),
      "Native.mihomoConfigs": async () => ({ mode: "rule", mixedPort: 7890, logLevel: "info" }),
      "Native.proxyView": async () => JSON.stringify(current),
      "Native.delayNodes": async (group: string) => {
        groupCalls.push(group);
        const replace = (id: string, delay: number) => ({
          ...current.records[id as keyof typeof current.records],
          history: [{ time: "2026-12-14T10:00:01Z", delay }],
        });
        current = {
          ...current,
          records: {
            ...current.records,
            "r-a": replace("r-a", 80),
            "r-b": replace("r-b", 450),
            "r-c": replace("r-c", 0),
          },
        };
        return [
          { name: "node-a", proxyName: "node-a", provider: "", delay: 80, error: "" },
          { name: "node-b", proxyName: "node-b", provider: "", delay: 450, error: "" },
          { name: "node-c", proxyName: "node-c", provider: "", delay: 0, error: "" },
        ];
      },
    }),
  });

  await app.press("id:route-proxies");
  await app.waitFor("id:group-Select");
  await app.press("id:group-Select");
  await app.waitFor("id:node-delay-Select-node-a");
  expect(app.spanStyle("text:300").color).toBe("#0a66d8ff");

  await app.press("id:delay-Select");
  await app.waitUntil(() => groupCalls.length === 1);
  expect(groupCalls).toEqual(["Select"]);
  await app.waitFor("text:80");
  expect(app.spanStyle("text:80").color).toBe("#1e8e3eff");
  expect(app.spanStyle("text:450").color).toBe("#b26a00ff");
  expect(app.spanStyle("text:Timeout").color).toBe("#c5221fff");
  expect(app.texts()).toContain("Timeout");
});

test("the proxies GLOBAL flat list follows the page search and sort, and group icons obey enable_group_icon", async () => {
  let mode = "global";
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.mihomoVersion": async () => ({ version: "v1.19.35", meta: true }),
      "Native.mihomoConfigs": async () => ({ mode, mixedPort: 7890, logLevel: "info" }),
      "Native.proxyView": async () => JSON.stringify(TOOLS_VIEW),
    }),
  });

  await app.press("id:route-proxies");
  await app.waitFor("id:member-GLOBAL-node-a");
  expect(app.shows("id:group-GLOBAL")).toBe(false);
  const top = (id: string) => app.layout(id)!.y;
  expect(top("id:member-GLOBAL-node-a")).toBeLessThan(top("id:member-GLOBAL-node-b"));

  await app.press("id:proxies-sort");
  await app.press("text:Sort by delay");
  await app.waitUntil(() => top("id:member-GLOBAL-node-b") < top("id:member-GLOBAL-node-a"));

  await app.type("id:proxies-search", "node-a");
  await app.waitUntil(() => !app.shows("id:member-GLOBAL-node-b"));
  expect(app.shows("id:member-GLOBAL-node-a")).toBe(true);
  expect(app.shows("id:member-Select-node-a")).toBe(true);
  expect(app.shows("id:member-Select-node-b")).toBe(false);
});

test("the rules page lists the core's rules and filters them by payload", async () => {
  const RULES = {
    rules: [
      { type: "DomainSuffix", index: 0, payload: "github.com", proxy: "Proxy", size: 0 },
      { type: "Domain", index: 1, payload: "example.org", proxy: "DIRECT", size: 0 },
      { type: "IpCidr", index: 2, payload: "10.0.0.0/8", proxy: "REJECT", size: 0 },
    ],
  };
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.mihomoRules": async () => JSON.stringify(RULES),
    }),
  });

  await app.press("id:route-rules");
  await app.waitFor("id:rules-page");
  await app.waitFor("text:github.com");
  expect(app.texts()).toContain("DomainSuffix");
  expect(app.texts()).toContain("example.org");
  expect(app.texts()).toContain("DIRECT");
  expect(app.texts()).toContain("10.0.0.0/8");
  expect(app.texts()).toContain("REJECT");
  expect(app.texts()).toContain("Proxy");
  expect(app.shows("id:rule-1")).toBe(true);
  expect(app.shows("id:rule-2")).toBe(true);
  expect(app.shows("id:rule-3")).toBe(true);
  expect(["1", "2", "3"].every((lineNo) => app.texts().includes(lineNo))).toBe(true);

  await app.type("id:rules-search", "GITHUB");
  await app.waitUntil(() => !app.texts().includes("example.org"));
  expect(app.shows("id:rule-1")).toBe(true);
  expect(app.shows("id:rule-2")).toBe(false);
  expect(app.shows("id:rule-3")).toBe(false);

  await app.clear("id:rules-search");
  await app.waitFor("text:example.org");
  expect(app.texts()).toContain("10.0.0.0/8");

  await app.type("id:rules-search", "no-such-rule");
  await app.waitFor("text:No matching rules");
  expect(app.shows("id:rule-1")).toBe(false);
});

test("the rules page opens rule providers and updates one", async () => {
  const RULES = {
    rules: [
      { type: "DomainSuffix", index: 0, payload: "github.com", proxy: "Proxy", size: 0 },
      { type: "RuleSet", index: 1, payload: "fixture-domain", proxy: "DIRECT", size: 0 },
    ],
  };
  let updatedAt = "2026-12-15T04:00:00Z";
  let ruleCount = 2;
  const updated: string[] = [];
  const providerPayload = () => [
    {
      name: "fixture-domain",
      type: "Rule",
      vehicleType: "File",
      updatedAt,
      ruleCount,
      behavior: "Domain",
      format: "YamlRule",
    },
    {
      name: "fixture-http",
      type: "Rule",
      vehicleType: "HTTP",
      updatedAt,
      ruleCount: 2,
      behavior: "Classical",
      format: "TextRule",
    },
  ];
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.mihomoRules": async () => JSON.stringify(RULES),
      "Native.ruleProviders": async () => providerPayload(),
      "Native.updateRuleProvider": async (name: string) => {
        updated.push(name);
        updatedAt = "2026-12-15T05:30:00Z";
        ruleCount = 3;
      },
    }),
  });

  await app.press("id:route-rules");
  await app.waitFor("id:rules-page");
  await app.waitFor("id:rules-providers-open");
  await app.press("id:rules-providers-open");
  await app.waitFor("id:rules-providers-dialog");
  expect(app.texts()).toContain("fixture-domain");
  expect(app.texts()).toContain("fixture-http");
  expect(app.texts()).toContain("Type: Rule");
  expect(app.texts()).toContain("Vehicle: File");
  expect(app.texts()).toContain("Vehicle: HTTP");
  expect(app.texts()).toContain("2 Rules");
  const updatedTexts = () => app.texts().filter((text) => text.startsWith("Update At:"));
  const beforeTexts = updatedTexts();
  expect(beforeTexts.length).toBe(2);
  expect(beforeTexts.every((text) => text.includes("2026-12-15"))).toBe(true);

  await app.press("id:rule-provider-update-fixture-domain");
  await app.waitUntil(() => updated.length === 1);
  expect(updated).toEqual(["fixture-domain"]);
  await app.waitUntil(() => app.texts().includes("3 Rules"));
  await app.waitUntil(() =>
    updatedTexts().length === 2 && updatedTexts().every((text) => !beforeTexts.includes(text)),
  );
  await app.press("id:rules-providers-close");
  await app.waitUntil(() => !app.shows("id:rules-providers-dialog"));
});

test("the rules page shows empty and failed states, and retry reloads the rules", async () => {
  let attempts = 0;
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.mihomoRules": async () => {
        attempts += 1;
        if (attempts === 1) throw new Error("the core is not running");
        return JSON.stringify({ rules: [] });
      },
    }),
  });

  await app.press("id:route-rules");
  await app.waitFor("text:the core is not running");
  expect(app.texts()).toContain("Core temporarily unavailable");
  expect(app.shows("text:Retry")).toBe(true);

  await app.press("text:Retry");
  await app.waitFor("text:No rules yet");
  expect(attempts).toBe(2);
  expect(app.shows("text:the core is not running")).toBe(false);
});

test("the system switches call the native proxy and autostart toggles and reflect the saved state", async () => {
  const calls: string[] = [];
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.verge": JSON.stringify({
        start_page: "/",
        enable_system_proxy: false,
        enable_auto_launch: false,
      }),
      "Native.enableSystemProxy": async (enabled: boolean) => {
        calls.push(`proxy:${enabled}`);
      },
      "Native.enableAutoLaunch": async (enabled: boolean) => {
        calls.push(`launch:${enabled}`);
      },
    }),
  });

  await app.press("id:route-settings");
  await app.waitFor("id:settings-system");
  await app.press("id:setting-system-proxy");
  await app.waitUntil(() => calls.includes("proxy:true"));
  expect(app.accessibility("id:setting-system-proxy")?.checked).toBe("true");

  await app.press("id:setting-auto-launch");
  await app.waitUntil(() => calls.includes("launch:true"));
  expect(app.accessibility("id:setting-auto-launch")?.checked).toBe("true");

  await app.press("id:setting-system-proxy");
  await app.waitUntil(() => calls.includes("proxy:false"));
  expect(app.accessibility("id:setting-system-proxy")?.checked).toBe("false");
  expect(calls).toEqual(["proxy:true", "launch:true", "proxy:false"]);
});

test("a failed system switch shows the error and leaves the switch unchanged", async () => {
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.verge": JSON.stringify({
        start_page: "/",
        enable_system_proxy: false,
        enable_auto_launch: false,
      }),
      "Native.enableSystemProxy": async () => {
        throw new Error("the system proxy did not change: no session bus");
      },
    }),
  });

  await app.press("id:route-settings");
  await app.waitFor("id:settings-system");
  await app.press("id:setting-system-proxy");
  await app.waitFor("id:setting-system-error");
  expect(app.texts()).toContain("the system proxy did not change: no session bus");
  expect(app.accessibility("id:setting-system-proxy")?.checked).toBe("false");
});

test("the settings service row shows state and the install and uninstall buttons call the native service", async () => {
  let status = { state: "notInstalled", version: "", protocol: "", detail: "" };
  const calls: string[] = [];
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.serviceStatus": async () => status,
      "Native.installService": async () => {
        calls.push("install");
        status = { state: "installed", version: "0.1.0", protocol: "2.6", detail: "" };
      },
      "Native.uninstallService": async () => {
        calls.push("uninstall");
        status = { state: "notInstalled", version: "", protocol: "", detail: "" };
      },
    }),
  });

  await app.press("id:route-settings");
  await app.waitFor("id:setting-service-status");
  await app.waitFor("text:Not installed");
  expect(app.enabled("id:setting-service-install")).toBe(true);
  expect(app.enabled("id:setting-service-uninstall")).toBe(false);

  await app.press("id:setting-service-install");
  await app.waitFor("text:Installed · v0.1.0");
  expect(calls).toEqual(["install"]);
  expect(app.enabled("id:setting-service-uninstall")).toBe(true);

  await app.press("id:setting-service-uninstall");
  await app.waitFor("text:Not installed");
  expect(calls).toEqual(["install", "uninstall"]);
  expect(app.enabled("id:setting-service-uninstall")).toBe(false);
});

test("a failed service action shows its error in the system card", async () => {
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.installService": async () => {
        throw new Error("sudo could not run the service command (a terminal is required)");
      },
    }),
  });

  await app.press("id:route-settings");
  await app.waitFor("id:setting-service-status");
  await app.press("id:setting-service-install");
  await app.waitFor("id:setting-service-error");
  expect(app.texts()).toContain("sudo could not run the service command (a terminal is required)");
});

test("the TUN switch asks for the service when it is not installed and toggles once installed", async () => {
  let status = { state: "notInstalled", version: "", protocol: "", detail: "" };
  const calls: string[] = [];
  const patches: string[] = [];
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.serviceStatus": async () => status,
      "Native.installService": async () => {
        calls.push("install");
        status = { state: "installed", version: "0.1.0", protocol: "2.6", detail: "" };
      },
      "Native.enableTunMode": async (enabled: boolean) => {
        patches.push(JSON.stringify({ enable_tun_mode: enabled }));
      },
    }),
  });

  await app.press("id:route-settings");
  await app.waitFor("text:Not installed");
  await app.press("id:setting-tun");
  await app.waitFor("id:tun-install-dialog");
  expect(app.texts()).toContain("Service required");
  expect(patches).toEqual([]);
  await app.press("id:tun-install-confirm");
  await app.waitFor("text:Installed · v0.1.0");
  expect(calls).toEqual(["install"]);

  await app.press("id:setting-tun");
  await app.waitUntil(() => patches.length === 1);
  expect(patches).toEqual(['{"enable_tun_mode":true}']);
  expect(app.accessibility("id:setting-tun")?.checked).toBe("true");
});

test("a failed TUN switch shows the error and leaves the switch off", async () => {
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.verge": JSON.stringify({ start_page: "/", enable_tun_mode: false }),
      "Native.serviceStatus": async () => ({
        state: "installed",
        version: "0.1.0",
        protocol: "2.6",
        detail: "",
      }),
      "Native.enableTunMode": async () => {
        throw new Error("the privileged service did not answer");
      },
    }),
  });

  await app.press("id:route-settings");
  await app.waitFor("id:setting-tun");
  await app.press("id:setting-tun");
  await app.waitFor("id:setting-system-error");
  expect(app.texts()).toContain("the privileged service did not answer");
  expect(app.accessibility("id:setting-tun")?.checked).toBe("false");
});

test("the update card shows a newer version, opens its release page when it cannot install and can be dismissed", async () => {
  const release = "https://example.com/releases/tag/v0.2.0";
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.checkUpdate": async () => ({
        current: "0.1.0",
        latest: "0.2.0",
        notes: "Faster startup",
        url: release,
        downloadUrl: "",
        sha256: "",
        kind: "unsupported",
        canInstall: false,
      }),
    }),
  });
  await app.waitFor("text:New version available · v0.2.0");
  expect(app.texts()).toContain("Faster startup");

  await app.press("id:update-release");
  await app.waitFor("id:update-notes");
  expect(app.openedUrls()).toContain(release);

  await app.press("id:update-dismiss");
  await app.waitUntil(() => !app.shows("id:update-card"));
  expect(app.shows("id:update-notes")).toBe(false);
});

test("the update card downloads, installs and offers a restart", async () => {
  const release = "https://example.com/releases/tag/v0.2.0";
  const asset = "https://example.com/Clash-Verge-0.2.0-linux-x86_64.tar.gz";
  const sha = "a".repeat(64);
  const calls: string[] = [];
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.checkUpdate": async () => ({
        current: "0.1.0",
        latest: "0.2.0",
        notes: "Faster startup",
        url: release,
        downloadUrl: asset,
        sha256: sha,
        kind: "directory",
        canInstall: true,
      }),
      "Native.downloadUpdate": async (url: string, expected: string) => {
        calls.push(`download ${url} ${expected}`);
        return { path: "/tmp/clash-verge-nsh-update/Clash-Verge.tar.gz", sha256: expected, size: 100 };
      },
      "Native.installUpdate": async (path: string) => {
        calls.push(`install ${path}`);
        return { kind: "directory", restartRequired: true };
      },
      "Native.restartUpdate": async () => {
        calls.push("restart");
      },
    }),
  });
  await app.waitFor("text:New version available · v0.2.0");

  await app.press("id:update-install");
  await app.waitUntil(() => app.texts().includes("Update installed — restart to finish · v0.2.0"));
  expect(app.shows("id:update-restart")).toBe(true);
  await app.press("id:update-restart");
  await app.waitUntil(() => calls.includes("restart"));
  expect(calls).toEqual([
    `download ${asset} ${sha}`,
    "install /tmp/clash-verge-nsh-update/Clash-Verge.tar.gz",
    "restart",
  ]);
});

test("the update card shows an install failure and opens the release page", async () => {
  const release = "https://example.com/releases/tag/v0.2.0";
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.checkUpdate": async () => ({
        current: "0.1.0",
        latest: "0.2.0",
        notes: "Faster startup",
        url: release,
        downloadUrl: "https://example.com/app.AppImage",
        sha256: "b".repeat(64),
        kind: "appimage",
        canInstall: true,
      }),
      "Native.downloadUpdate": async () => ({
        path: "/tmp/clash-verge-nsh-update/app.AppImage",
        sha256: "b".repeat(64),
        size: 10,
      }),
      "Native.installUpdate": async () => {
        throw new Error("update install: cannot write to /opt (Permission denied); replace it manually");
      },
    }),
  });
  await app.waitFor("text:New version available · v0.2.0");
  await app.press("id:update-install");
  await app.waitUntil(() => app.texts().includes("Update failed"));
  expect(app.texts()).toContain("update install: cannot write to /opt (Permission denied); replace it manually");
  expect(app.shows("id:update-release")).toBe(true);
  await app.press("id:update-release");
  await app.waitUntil(() => app.openedUrls().includes(release));
});

test("the update card says when it is current and retries a failed check", async () => {
  let attempt = 0;
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.checkUpdate": async () => {
        attempt += 1;
        if (attempt === 1) throw new Error("update check: connection refused");
        return null;
      },
    }),
  });
  await app.waitFor("id:update-error");
  expect(app.texts()).toContain("Update check failed");
  expect(app.texts()).toContain("update check: connection refused");

  await app.press("id:update-check");
  await app.waitFor("text:You're up to date");
  expect(app.shows("id:update-error")).toBe(false);
});

test("a service-mode core is shown as service mode in the home card and settings", async () => {
  const serviceCore = {
    mode: "service",
    pid: 4242,
    since: 1797240000,
    version: "v1.19.35",
    lastError: "",
  };
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.coreStatus": serviceCore,
      "Native.verge": JSON.stringify({ start_page: "/", enable_tun_mode: true }),
      "Native.serviceStatus": async () => ({
        state: "installed",
        version: "0.1.0",
        protocol: "2.6",
        detail: "",
      }),
    }),
  });

  await app.waitFor("id:clash-info");
  expect(app.texts()).toContain("Service mode");
  await app.press("id:route-settings");
  await app.waitFor("id:setting-core-mode");
  expect(app.texts()).toContain("Service mode");
  expect(app.accessibility("id:setting-tun")?.checked).toBe("true");
});

/** A tray stand-in whose reads and writes share one mutable config, as the native store does. */
function trayStubs(overrides: Partial<TrayEnvironment> = {}) {
  const calls: string[] = [];
  const copied: string[] = [];
  const notices: string[] = [];
  let mode = "rule";
  let running = true;
  let service = { state: "installed" };
  const verge = { enable_system_proxy: false, enable_tun_mode: false };
  const env: TrayEnvironment = {
    readAppInfo: () => ({ mixedPort: 7890, externalController: "127.0.0.1:9090" }),
    readVerge: () => JSON.stringify(verge),
    mihomoConfigs: async () => {
      if (!running) throw new Error("the core is not running");
      return { mode };
    },
    serviceStatus: async () => service,
    patchMode: async (next) => {
      calls.push(`mode:${next}`);
      mode = next;
    },
    setSystemProxy: async (enabled) => {
      calls.push(`proxy:${enabled}`);
      verge.enable_system_proxy = enabled;
    },
    patchVerge: async (patch) => {
      calls.push(`verge:${patch}`);
      Object.assign(verge, JSON.parse(patch));
    },
    restartCore: async () => {
      calls.push("restart");
    },
    copyText: async (text) => {
      copied.push(text);
      return "written";
    },
    notify: (message) => {
      notices.push(message);
    },
    ...overrides,
  };
  return {
    env,
    calls,
    copied,
    notices,
    setRunning: (value: boolean) => {
      running = value;
    },
    setService: (state: string) => {
      service = { state };
    },
  };
}

test("the tray menu follows upstream's order and shows the checked state of the pages", async () => {
  const stubs = trayStubs({
    readVerge: () => JSON.stringify({ enable_system_proxy: true, enable_tun_mode: true }),
    mihomoConfigs: async () => ({ mode: "global" }),
  });
  const model = createTrayModel(stubs.env, () => {});
  await model.refresh();
  const menu = buildTrayMenu(model.state(), model.actions);
  expect(menu.map((item) => ("type" in item ? "separator" : item.label))).toEqual([
    "Show Window",
    "separator",
    "Rule Mode",
    "Global Mode",
    "Direct Mode",
    "separator",
    "System Proxy",
    "TUN Mode",
    "separator",
    "Copy Mixed Port",
    "Copy External Controller Address",
    "separator",
    "Restart Core",
    "separator",
    "Quit",
  ]);
  const items = menu.filter((item): item is Exclude<MenuItem, { type: "separator" }> => !("type" in item));
  const byLabel = (label: string) => items.find((item) => item.label === label);
  expect(byLabel("Rule Mode")?.checked).toBe(false);
  expect(byLabel("Global Mode")?.checked).toBe(true);
  expect(byLabel("Direct Mode")?.checked).toBe(false);
  expect(byLabel("Rule Mode")?.disabled).toBe(false);
  expect(byLabel("System Proxy")?.checked).toBe(true);
  expect(byLabel("TUN Mode")?.checked).toBe(true);
  expect(byLabel("TUN Mode")?.disabled).toBe(false);
  expect(byLabel("Quit")?.role).toBe("quit");
  expect(items.every((item) => typeof item.onSelect === "function" || item.role === "quit")).toBe(true);
});

test("the tray menu disables mode switches without a core and TUN without the service", async () => {
  const stubs = trayStubs({
    readVerge: () => JSON.stringify({ enable_tun_mode: true }),
    mihomoConfigs: async () => {
      throw new Error("the core is not running");
    },
    serviceStatus: async () => ({ state: "notInstalled" }),
  });
  const model = createTrayModel(stubs.env, () => {});
  await model.refresh();
  const menu = buildTrayMenu(model.state(), model.actions);
  const items = menu.filter((item): item is Exclude<MenuItem, { type: "separator" }> => !("type" in item));
  const byLabel = (label: string) => items.find((item) => item.label === label);
  expect(byLabel("Rule Mode")?.checked).toBe(false);
  expect(byLabel("Rule Mode")?.disabled).toBe(true);
  expect(byLabel("Global Mode")?.disabled).toBe(true);
  expect(byLabel("Direct Mode")?.disabled).toBe(true);
  expect(byLabel("TUN Mode")?.checked).toBe(false);
  expect(byLabel("TUN Mode")?.disabled).toBe(true);
});

test("the tray actions call the native switches, copy the connection values and refresh checks", async () => {
  const stubs = trayStubs();
  const shown: string[] = [];
  const model = createTrayModel(stubs.env, () => shown.push("show"));
  await model.refresh();
  expect(model.state().mode).toBe("rule");
  expect(model.state().coreRunning).toBe(true);

  model.actions.show();
  expect(shown).toEqual(["show"]);

  await model.actions.setMode("global");
  expect(stubs.calls).toContain("mode:global");
  expect(model.state().mode).toBe("global");

  await model.actions.toggleSystemProxy();
  expect(stubs.calls).toContain("proxy:true");
  expect(model.state().systemProxy).toBe(true);
  await model.actions.toggleSystemProxy();
  expect(stubs.calls).toContain("proxy:false");
  expect(model.state().systemProxy).toBe(false);

  await model.actions.toggleTun();
  expect(stubs.calls).toContain('verge:{"enable_tun_mode":true}');
  expect(model.state().tunEnabled).toBe(true);
  await model.actions.toggleTun();
  expect(stubs.calls).toContain('verge:{"enable_tun_mode":false}');
  expect(model.state().tunEnabled).toBe(false);

  await model.actions.copyMixedPort();
  await model.actions.copyExternalController();
  expect(stubs.copied).toEqual(["7890", "127.0.0.1:9090"]);
  expect(stubs.notices).toEqual([
    "Copy Mixed Port: 7890",
    "Copy External Controller Address: 127.0.0.1:9090",
  ]);

  await model.actions.restartCore();
  expect(stubs.calls).toContain("restart");

  // Page edits are picked up by the same poll the tray runs.
  const edited = trayStubs({
    readVerge: () => JSON.stringify({ enable_system_proxy: true, enable_tun_mode: true }),
    mihomoConfigs: async () => ({ mode: "direct" }),
  });
  const polled = createTrayModel(edited.env, () => {});
  await polled.refresh();
  expect(polled.state().mode).toBe("direct");
  expect(polled.state().systemProxy).toBe(true);
  expect(polled.state().tunEnabled).toBe(true);
});

test("a failed tray action notifies and leaves the checked state unchanged", async () => {
  const stubs = trayStubs({
    patchMode: async () => {
      throw new Error("the core refused the patch");
    },
    setSystemProxy: async () => {
      throw new Error("the system proxy did not change");
    },
    patchVerge: async () => {
      throw new Error("TUN mode requires the privileged service");
    },
    copyText: async () => "failed",
    restartCore: async () => {
      throw new Error("the core could not start");
    },
  });
  const model = createTrayModel(stubs.env, () => {});
  await model.refresh();
  await model.actions.setMode("global");
  await model.actions.toggleSystemProxy();
  await model.actions.toggleTun();
  await model.actions.copyMixedPort();
  await model.actions.restartCore();
  expect(stubs.notices).toEqual([
    "the core refused the patch",
    "the system proxy did not change",
    "TUN mode requires the privileged service",
    "Copy Mixed Port: Could not copy to clipboard",
    "the core could not start",
  ]);
  expect(model.state().mode).toBe("rule");
  expect(model.state().systemProxy).toBe(false);
  expect(model.state().tunEnabled).toBe(false);
});

test("the silent start and proxy guard switches persist through patchVerge", async () => {
  const patches: string[] = [];
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.verge": JSON.stringify({
        start_page: "/",
        enable_silent_start: false,
        enable_proxy_guard: false,
        proxy_guard_duration: 30,
      }),
      "Native.patchVerge": async (patch: string) => {
        patches.push(patch);
        return JSON.stringify({ ...JSON.parse(patch), start_page: "/" });
      },
    }),
  });

  await app.press("id:route-settings");
  await app.waitFor("id:setting-silent-start");
  await app.press("id:setting-silent-start");
  await app.waitUntil(() => patches.includes('{"enable_silent_start":true}'));
  expect(app.accessibility("id:setting-silent-start")?.checked).toBe("true");

  await app.press("id:setting-proxy-guard");
  await app.waitUntil(() => patches.includes('{"enable_proxy_guard":true}'));
  expect(app.accessibility("id:setting-proxy-guard")?.checked).toBe("true");

  await app.clear("id:setting-proxy-guard-duration");
  await app.type("id:setting-proxy-guard-duration", "0");
  await app.submit("id:setting-proxy-guard-duration");
  await app.waitFor("id:setting-system-error");
  expect(app.texts()).toContain("Guard duration must be a whole number of seconds from 1 to 86400");

  await app.clear("id:setting-proxy-guard-duration");
  await app.type("id:setting-proxy-guard-duration", "15");
  await app.submit("id:setting-proxy-guard-duration");
  await app.waitUntil(() => patches.includes('{"proxy_guard_duration":15}'));
  expect(app.shows("id:setting-system-error")).toBe(false);
});

test("silent start launches without the main window and reopen shows it", async () => {
  const app = await open("./App.tsx", {
    ...DESKTOP,
    platform: "linux",
    modules: modules({
      "Native.verge": JSON.stringify({ start_page: "/", enable_silent_start: true }),
    }),
  });

  expect(app.window("main").state()).toBeNull();
  await app.reopen();
  await app.waitFor("id:route-settings");
  expect(app.window("main").state()?.visible).toBe(true);
});

test("the DNS overwrite switch sends the default template and clears it when off", async () => {
  const patches: string[] = [];
  const template = JSON.stringify({
    dns: {
      enable: true,
      "enhanced-mode": "fake-ip",
      "fake-ip-range": "198.18.0.1/16",
    },
  });
  let current = JSON.stringify({ "log-level": "info" });
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.clashConfig": current,
      "Native.dnsTemplate": template,
      "Native.patchClashConfig": async (patch: string) => {
        patches.push(patch);
        const parsed = JSON.parse(patch);
        current =
          parsed.dns === null
            ? JSON.stringify({ "log-level": "info" })
            : JSON.stringify({ "log-level": "info", dns: parsed.dns });
        return current;
      },
    }),
  });

  await app.press("id:route-settings");
  await app.waitFor("id:clash-dns-overwrite");
  await app.press("id:clash-dns-overwrite");
  await app.waitUntil(() => patches.length === 1);
  expect(JSON.parse(patches[0])).toEqual(JSON.parse(template));
  expect(app.accessibility("id:clash-dns-overwrite")?.checked).toBe("true");

  await app.press("id:clash-dns-overwrite");
  await app.waitUntil(() => patches.length === 2);
  expect(patches[1]).toBe('{"dns":null}');
  expect(app.accessibility("id:clash-dns-overwrite")?.checked).toBe("false");
});

test("a DNS overwrite failure is shown in the Clash card and leaves the switch unchanged", async () => {
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.clashConfig": JSON.stringify({ "log-level": "info" }),
      "Native.dnsTemplate": JSON.stringify({ dns: { enable: true } }),
      "Native.patchClashConfig": async () => {
        throw new Error("TUN mode requires fake-ip DNS: DNS overwrite cannot be disabled while TUN mode is enabled");
      },
    }),
  });

  await app.press("id:route-settings");
  await app.waitFor("id:clash-dns-overwrite");
  await app.press("id:clash-dns-overwrite");
  await app.waitFor("id:clash-config-error");
  expect(app.texts()).toContain(
    "TUN mode requires fake-ip DNS: DNS overwrite cannot be disabled while TUN mode is enabled",
  );
  expect(app.accessibility("id:clash-dns-overwrite")?.checked).toBe("false");
});

test("the hotkey dialog edits the upstream function table and saves it in verge.yaml", async () => {
  const patches: string[] = [];
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.verge": JSON.stringify({
        start_page: "/",
        enable_global_hotkey: true,
        hotkeys: ["clash_mode_rule,Ctrl+Alt+R"],
      }),
      "Native.patchVerge": async (patch: string) => {
        patches.push(patch);
        return JSON.stringify({ ...JSON.parse(patch), start_page: "/" });
      },
    }),
  });

  await app.press("id:route-settings");
  await app.waitFor("id:setting-hotkey-open");
  await app.press("id:setting-hotkey-open");
  await app.waitFor("id:hotkey-dialog");
  await app.waitFor("text:Open/Close Dashboard");
  expect(app.texts()).toContain("Entry Lightweight Mode");
  expect(app.value("id:hotkey-clash_mode_rule")).toBe("Ctrl+Alt+R");

  await app.clear("id:hotkey-open_or_close_dashboard");
  await app.type("id:hotkey-open_or_close_dashboard", "CmdOrCtrl+Shift+K");
  await app.press("id:hotkey-enable-global");
  await app.press("id:hotkey-save");
  await app.waitUntil(() => patches.length === 1);
  expect(JSON.parse(patches[0])).toEqual({
    hotkeys: [
      "open_or_close_dashboard,CmdOrCtrl+Shift+K",
      "clash_mode_rule,Ctrl+Alt+R",
    ],
    enable_global_hotkey: false,
  });
  expect(app.shows("id:hotkey-dialog")).toBe(false);
});

test("backup export and import use picked paths and confirm before restoring", async () => {
  const calls: string[] = [];
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.pickBackupSavePath": async () => {
        calls.push("pick-save");
        return "/tmp/backups/export.zip";
      },
      "Native.exportBackup": async (path: string) => {
        calls.push(`export:${path}`);
      },
      "Native.pickBackupFile": async () => {
        calls.push("pick-open");
        return "/tmp/backups/import.zip";
      },
      "Native.importBackup": async (path: string) => {
        calls.push(`import:${path}`);
      },
    }),
  });

  await app.press("id:route-settings");
  await app.waitFor("id:backup-export");
  await app.press("id:backup-export");
  await app.waitFor("id:backup-message");
  expect(app.texts()).toContain("Backup exported: /tmp/backups/export.zip");

  await app.press("id:backup-import");
  await app.waitFor("id:backup-restore-dialog");
  expect(app.texts()).toContain("/tmp/backups/import.zip");
  await app.press("id:backup-restore-cancel");
  expect(app.shows("id:backup-restore-dialog")).toBe(false);
  expect(calls).toEqual(["pick-save", "export:/tmp/backups/export.zip", "pick-open"]);

  await app.press("id:backup-import");
  await app.waitFor("id:backup-restore-dialog");
  await app.press("id:backup-restore-confirm");
  await app.waitFor("text:Local backup imported successfully");
  expect(calls).toEqual([
    "pick-save",
    "export:/tmp/backups/export.zip",
    "pick-open",
    "pick-open",
    "import:/tmp/backups/import.zip",
  ]);
});

test("the third-party licenses button shows the bundled NOTICE", async () => {
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.thirdPartyNotices":
        "Clash Verge NSH - Third-Party Notices: Bundled mihomo kernel (GPL-3.0)",
    }),
  });

  await app.press("id:route-settings");
  await app.waitFor("id:third-party-licenses");
  await app.press("id:third-party-licenses");
  await app.waitFor("id:third-party-licenses-dialog");
  expect(app.texts()).toContain(
    "Clash Verge NSH - Third-Party Notices: Bundled mihomo kernel (GPL-3.0)",
  );
  await app.press("id:third-party-licenses-close");
  expect(app.shows("id:third-party-licenses-dialog")).toBe(false);
});

test("a failed backup export shows the error in the about card", async () => {
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.pickBackupSavePath": async () => "/tmp/backups/export.zip",
      "Native.exportBackup": async () => {
        throw new Error("backup is missing config.yaml");
      },
    }),
  });

  await app.press("id:route-settings");
  await app.waitFor("id:backup-export");
  await app.press("id:backup-export");
  await app.waitFor("id:backup-error");
  expect(app.texts()).toContain("backup is missing config.yaml");
});

test("webdav settings save, test, upload and restore a selected remote backup", async () => {
  const calls: string[] = [];
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.verge": JSON.stringify({
        start_page: "/",
        webdav_url: "https://dav.example.com/webdav",
        webdav_username: "verge",
        webdav_password: "secret",
      }),
      "Native.patchVerge": async (patch: string) => {
        calls.push(`patch:${patch}`);
        return patch;
      },
      "Native.webdavTest": async (url: string, username: string, password: string) => {
        calls.push(`test:${url}:${username}:${password}`);
      },
      "Native.webdavBackup": async () => {
        calls.push("backup");
        return "linux-backup-2026-12-15_12-00-00.zip";
      },
      "Native.webdavList": async () => {
        calls.push("list");
        return [
          {
            filename: "linux-backup-2026-12-15_12-00-00.zip",
            lastModified: "Tue, 15 Dec 2026 12:00:00 GMT",
            contentLength: 4096,
          },
          {
            filename: "windows-backup-2026-12-15_11-00-00.zip",
            lastModified: "Tue, 15 Dec 2026 11:00:00 GMT",
            contentLength: 2048,
          },
        ];
      },
      "Native.webdavRestore": async (filename: string) => {
        calls.push(`restore:${filename}`);
      },
    }),
  });

  await app.press("id:route-settings");
  await app.waitFor("id:webdav-url");
  expect(app.value("id:webdav-url")).toBe("https://dav.example.com/webdav");
  expect(app.value("id:webdav-username")).toBe("verge");
  expect(app.value("id:webdav-password")).toBe("secret");

  await app.clear("id:webdav-url");
  await app.type("id:webdav-url", "https://dav.example.com/dav/");
  await app.press("id:webdav-save");
  await app.waitFor("text:WebDAV configuration saved successfully");
  expect(JSON.parse(calls[0].slice("patch:".length))).toEqual({
    webdav_url: "https://dav.example.com/dav/",
    webdav_username: "verge",
    webdav_password: "secret",
  });

  await app.press("id:webdav-test");
  await app.waitFor("text:WebDAV connection succeeded");
  expect(calls).toContain("test:https://dav.example.com/dav/:verge:secret");

  await app.press("id:webdav-backup");
  await app.waitFor(
    "text:Backup uploaded to WebDAV: linux-backup-2026-12-15_12-00-00.zip",
  );

  await app.press("id:webdav-restore");
  await app.waitFor("id:webdav-restore-dialog");
  expect(app.texts()).toContain("linux-backup-2026-12-15_12-00-00.zip");
  expect(app.texts()).toContain("windows-backup-2026-12-15_11-00-00.zip");
  await app.press("id:webdav-file-0");
  await app.press("id:webdav-restore-confirm");
  await app.waitFor("text:Restored from WebDAV");
  expect(app.shows("id:webdav-restore-dialog")).toBe(false);
  expect(calls.filter((call) => !call.startsWith("patch:"))).toEqual([
    "test:https://dav.example.com/dav/:verge:secret",
    "backup",
    "list",
    "restore:linux-backup-2026-12-15_12-00-00.zip",
  ]);
});

test("a failed webdav connection test shows the error and an empty remote list says so", async () => {
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.verge": JSON.stringify({
        start_page: "/",
        webdav_url: "https://dav.example.com/webdav",
        webdav_username: "verge",
        webdav_password: "secret",
      }),
      "Native.patchVerge": async (patch: string) => patch,
      "Native.webdavTest": async () => {
        throw new Error("WebDAV connection test failed: authentication required (HTTP 401)");
      },
      "Native.webdavList": async () => [],
    }),
  });

  await app.press("id:route-settings");
  await app.waitFor("id:webdav-test");
  await app.press("id:webdav-test");
  await app.waitFor("id:webdav-error");
  expect(app.texts()).toContain(
    "WebDAV connection test failed: authentication required (HTTP 401)",
  );

  await app.press("id:webdav-restore");
  await app.waitFor("id:webdav-restore-dialog");
  expect(app.texts()).toContain("No backups on the WebDAV server");
  expect(app.accessibility("id:webdav-restore-confirm")?.disabled).toBe(true);
});

test("startup renders the profile and starts the core on launch", async () => {
  const calls: string[] = [];
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.startCoreOnLaunch": async () => {
        calls.push("startup");
      },
    }),
  });

  await app.waitFor("id:home-network");
  await app.waitUntil(() => calls.includes("startup"));
  expect(calls).toEqual(["startup"]);
});

test("TUN advanced settings load defaults and saved fields, validate, and patch only whitelisted keys", async () => {
  const calls: string[] = [];
  const clash: Record<string, unknown> = {
    "mixed-port": 7890,
    "log-level": "info",
    tun: {
      enable: true,
      stack: "gvisor",
      device: "utun7",
      "auto-route": false,
      "auto-detect-interface": false,
      "dns-hijack": ["any:53", "1.1.1.1:53"],
      "strict-route": true,
      mtu: 1400,
    },
  };
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.serviceStatus": async () => ({
        state: "installed",
        version: "0.1.0",
        protocol: "2.6",
        detail: "",
      }),
      "Native.serviceRecovery": async () => ({
        available: true,
        desiredRunning: true,
        lastRecoveryAt: 1797240000,
        detail: "",
      }),
      "Native.verge": JSON.stringify({ start_page: "/", enable_tun_mode: true }),
      "Native.clashConfig": JSON.stringify(clash),
      "Native.patchClashConfig": async (patch: string) => {
        calls.push(patch);
        return patch;
      },
    }),
  });

  await app.press("id:route-settings");
  await app.waitFor("id:settings-system");
  await app.waitFor("text:Armed");
  expect(app.texts()).toContain(
    "Restores the core after a service restart from the persisted desired state.",
  );

  await app.press("id:setting-tun-advanced-open");
  await app.waitFor("id:tun-advanced-dialog");
  expect(app.value("id:tun-advanced-device")).toBe("utun7");
  expect(app.value("id:tun-advanced-dns-hijack")).toBe("any:53,1.1.1.1:53");
  expect(app.value("id:tun-advanced-mtu")).toBe("1400");
  expect(app.accessibility("id:tun-advanced-auto-route")?.checked).toBe("false");
  expect(app.accessibility("id:tun-advanced-auto-detect-interface")?.checked).toBe("false");
  expect(app.accessibility("id:tun-advanced-strict-route")?.checked).toBe("true");

  await app.clear("id:tun-advanced-device");
  await app.press("id:tun-advanced-save");
  await app.waitFor("id:tun-advanced-error");
  expect(app.texts()).toContain("Device name must be 1-15 characters with no spaces.");

  await app.clear("id:tun-advanced-device");
  await app.type("id:tun-advanced-device", "utun8");
  await app.clear("id:tun-advanced-mtu");
  await app.type("id:tun-advanced-mtu", "100");
  await app.press("id:tun-advanced-save");
  await app.waitFor("text:MTU must be an integer from 576 to 65535.");

  await app.clear("id:tun-advanced-mtu");
  await app.type("id:tun-advanced-mtu", "1500");
  await app.clear("id:tun-advanced-dns-hijack");
  await app.type("id:tun-advanced-dns-hijack", "any:53 bad");
  await app.press("id:tun-advanced-save");
  await app.waitFor("text:DNS hijack entries must not contain spaces.");
  expect(calls).toEqual([]);

  await app.clear("id:tun-advanced-dns-hijack");
  await app.type("id:tun-advanced-dns-hijack", "any:53,8.8.8.8:53");
  await app.press("id:tun-advanced-stack-mixed");
  await app.press("id:tun-advanced-auto-route");
  await app.press("id:tun-advanced-auto-detect-interface");
  await app.press("id:tun-advanced-strict-route");
  await app.press("id:tun-advanced-save");
  await app.waitUntil(() => calls.length === 1);
  expect(JSON.parse(calls[0])).toEqual({
    tun: {
      stack: "mixed",
      device: "utun8",
      "auto-route": true,
      "auto-detect-interface": true,
      "dns-hijack": ["any:53", "8.8.8.8:53"],
      "strict-route": false,
      mtu: 1500,
    },
  });
  await app.waitUntil(() => app.shows("id:tun-advanced-dialog") === false);
});

test("a failed TUN advanced save keeps the dialog open and shows the core error", async () => {
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.clashConfig": JSON.stringify({ tun: { enable: true } }),
      "Native.patchClashConfig": async () => {
        throw new Error("the configuration was saved, but the core did not apply it: boom");
      },
    }),
  });

  await app.press("id:route-settings");
  await app.waitFor("id:settings-system");
  await app.press("id:setting-tun-advanced-open");
  await app.waitFor("id:tun-advanced-dialog");
  expect(app.value("id:tun-advanced-device")).toBe("Mihomo");
  expect(app.value("id:tun-advanced-dns-hijack")).toBe("any:53");
  expect(app.value("id:tun-advanced-mtu")).toBe("1500");
  expect(app.accessibility("id:tun-advanced-auto-route")?.checked).toBe("true");
  expect(app.accessibility("id:tun-advanced-strict-route")?.checked).toBe("false");

  await app.press("id:tun-advanced-save");
  await app.waitFor("id:tun-advanced-error");
  expect(app.texts()).toContain(
    "the configuration was saved, but the core did not apply it: boom",
  );
  expect(app.shows("id:tun-advanced-dialog")).toBe(true);
});

test("the home network card toggles the system proxy and asks for the service before TUN", async () => {
  let status = { state: "notInstalled", version: "", protocol: "", detail: "" };
  const calls: string[] = [];
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.verge": JSON.stringify({
        start_page: "/",
        enable_system_proxy: false,
        enable_tun_mode: false,
      }),
      "Native.serviceStatus": async () => status,
      "Native.installService": async () => {
        calls.push("install");
        status = { state: "installed", version: "0.1.0", protocol: "2.6", detail: "" };
      },
      "Native.enableSystemProxy": async (enabled: boolean) => {
        calls.push(`proxy:${enabled}`);
      },
      "Native.enableTunMode": async (enabled: boolean) => {
        calls.push(`tun:${enabled}`);
      },
      "Native.coreStatus": {
        mode: "sidecar",
        pid: 123,
        since: 1797240000,
        version: "v1.19.35",
        lastError: "",
      },
      "Native.appInfo": {
        dataDir: "/tmp/home",
        profilesDir: "/tmp/home/profiles",
        logsDir: "/tmp/home/logs",
        runtimeConfig: "/tmp/home/clash-verge.yaml",
        mixedPort: 7890,
        externalController: "127.0.0.1:9097",
        secret: "",
        clashCore: "verge-mihomo",
        logLevel: "info",
      },
      "Native.mihomoVersion": async () => ({ version: "v1.19.35", meta: true }),
      "Native.mihomoConfigs": async () => ({ mode: "rule", mixedPort: 7890, logLevel: "info" }),
      "Native.proxyView": async () => JSON.stringify(VIEW),
    }),
  });

  await app.waitFor("id:home-network");
  await app.waitFor("text:TUN Mode Service Required");
  expect(app.texts()).toContain("Sidecar");
  expect(app.texts()).toContain("7890");

  await app.press("id:home-system-proxy");
  await app.waitUntil(() => calls.includes("proxy:true"));
  expect(app.accessibility("id:home-system-proxy")?.checked).toBe("true");

  await app.press("id:home-tun");
  await app.waitFor("id:home-tun-install-dialog");
  expect(calls).toEqual(["proxy:true"]);
  await app.press("id:home-tun-install-confirm");
  await app.waitUntil(() => calls.includes("install"));
  await app.waitUntil(() => !app.texts().includes("TUN Mode Service Required"));

  await app.press("id:home-tun");
  await app.waitUntil(() => calls.includes("tun:true"));
  expect(app.accessibility("id:home-tun")?.checked).toBe("true");
  await app.press("id:home-tun");
  await app.waitUntil(() => calls.includes("tun:false"));
  expect(app.accessibility("id:home-tun")?.checked).toBe("false");
  expect(calls).toEqual(["proxy:true", "install", "tun:true", "tun:false"]);
});

test("the IP info card hides the address, refreshes through ipInfo, and retries a failure", async () => {
  const calls: boolean[] = [];
  let attempts = 0;
  const sample = {
    ip: "203.0.113.7",
    countryCode: "JP",
    country: "Japan",
    region: "Tokyo",
    city: "Shibuya",
    organization: "Example ISP",
    asn: 64500,
    asnOrganization: "Example Org",
    longitude: 139.69,
    latitude: 35.68,
    timezone: "Asia/Tokyo",
    lastFetchTs: 1797240000000,
  };
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.mihomoVersion": async () => ({ version: "v1.19.35", meta: true }),
      "Native.mihomoConfigs": async () => ({ mode: "rule", mixedPort: 7890, logLevel: "info" }),
      "Native.proxyView": async () => JSON.stringify(VIEW),
      "Native.ipInfo": async (refresh: boolean) => {
        calls.push(refresh);
        attempts += 1;
        if (attempts === 1) {
          throw new Error("all IP check services failed: api.ip.sb: timed out");
        }
        return sample;
      },
    }),
  });

  await app.waitFor("id:ip-info-error");
  expect(app.texts()).toContain("Failed to get IP info");
  expect(app.texts()).toContain("all IP check services failed: api.ip.sb: timed out");
  expect(calls).toEqual([false]);

  await app.press("text:Retry");
  await app.waitFor("id:ip-info-address");
  expect(calls).toEqual([false, true]);
  expect(app.texts()).toContain("Japan");
  expect(app.texts()).toContain("JP");
  expect(app.texts()).toContain("AS64500");
  expect(app.texts()).toContain("Example ISP");
  expect(app.texts()).toContain("Shibuya, Tokyo");
  expect(app.texts()).toContain("Asia/Tokyo");
  expect(app.texts()).not.toContain("203.0.113.7");

  await app.press("id:ip-info-toggle");
  await app.waitFor("text:203.0.113.7");

  await app.press("id:ip-info-refresh");
  await app.waitUntil(() => calls.length === 3);
  expect(calls).toEqual([false, true, true]);
});

test("the system info card shows the native machine facts and opens settings", async () => {
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.systemInfo": {
        os: "Ubuntu 24.04 LTS",
        kernel: "6.8.0-generic",
        arch: "x86_64",
        memoryUsed: 4294967296,
        memoryTotal: 17179869184,
        uptime: 90061,
      },
    }),
  });

  await app.waitFor("id:system-info");
  expect(app.texts()).toContain("Ubuntu 24.04 LTS");
  expect(app.texts()).toContain("6.8.0-generic");
  expect(app.texts()).toContain("x86_64");
  expect(app.texts()).toContain("4.0 GB / 16.0 GB (25%)");
  expect(app.texts()).toContain("1d 01:01:01");

  await app.press("id:system-info-settings");
  await app.waitFor("id:settings-system");
});

test("the clash-info card carries the core actions and download entry", async () => {
  const calls: string[] = [];
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.coreStatus": {
        mode: "sidecar",
        pid: 42,
        since: 1797240000,
        version: "v1.19.35",
        lastError: "",
      },
      "Native.mihomoVersion": async () => ({ version: "v1.19.35", meta: true }),
      "Native.mihomoConfigs": async () => ({ mode: "rule", mixedPort: 7890, logLevel: "info" }),
      "Native.proxyView": async () => JSON.stringify(VIEW),
      "Native.coreStart": async () => {
        calls.push("start");
      },
      "Native.coreStop": async () => {
        calls.push("stop");
      },
      "Native.coreRestart": async () => {
        calls.push("restart");
      },
      "Native.coreDownload": async () => {
        calls.push("download");
        return "v1.19.40";
      },
    }),
  });

  await app.waitFor("id:clash-info");
  await app.waitFor("text:v1.19.35");
  expect(app.texts()).toContain("Running");
  expect(app.texts()).toContain("7890");
  expect(app.texts()).toContain("info");
  expect(app.enabled("id:core-start")).toBe(false);
  expect(app.enabled("id:core-stop")).toBe(true);
  expect(app.enabled("id:core-restart")).toBe(true);

  await app.press("id:core-restart");
  await app.waitUntil(() => calls.includes("restart"));
  await app.press("id:core-stop");
  await app.waitUntil(() => calls.includes("stop"));
  await app.press("id:core-download");
  await app.waitUntil(() => calls.includes("download"));
  expect(calls).toEqual(["restart", "stop", "download"]);
});

test("the home test card tests one website and all websites through testDelay", async () => {
  const tested: string[] = [];
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.mihomoVersion": async () => ({ version: "v1.19.35", meta: true }),
      "Native.mihomoConfigs": async () => ({ mode: "rule", mixedPort: 7890, logLevel: "info" }),
      "Native.proxyView": async () => JSON.stringify(VIEW),
      "Native.testDelay": async (url: string) => {
        tested.push(url);
        return {
          url,
          status: 200,
          delayMs: url.endsWith("apple.com") ? 120 : 240,
          error: "",
        };
      },
    }),
  });

  await app.waitFor("id:home-tests");
  expect(app.texts()).toContain("Website Tests");
  expect(app.texts()).toContain("Apple");
  expect(app.texts()).toContain("GitHub");
  expect(app.texts()).toContain("Google");
  expect(app.texts()).toContain("YouTube");

  await app.press("id:home-test-apple");
  await app.waitUntil(() => app.texts().includes("200 · 120 ms"));
  expect(tested).toEqual(["https://www.apple.com"]);

  await app.press("id:home-tests-all");
  await app.waitUntil(() => tested.length === 5);
  expect(tested.slice(1)).toEqual([
    "https://www.apple.com",
    "https://www.github.com",
    "https://www.google.com",
    "https://www.youtube.com",
  ]);
  await app.waitUntil(() => app.texts().includes("200 · 240 ms"));
});

test("deep link parsing matches upstream subscription link decoding", () => {
  expect(
    decodeSubscriptionLink("clash://install-config?name=Work%20VPN&url=https://example.invalid/sub?a=1&b=2"),
  ).toEqual({ url: "https://example.invalid/sub?a=1&b=2", name: "Work VPN" });
  expect(
    decodeSubscriptionLink("clash://install-config?url=https%3A%2F%2Fexample.invalid/a&b/file?token=abc"),
  ).toEqual({ url: "https://example.invalid/a&b/file?token=abc", name: null });
  expect(decodeSubscriptionLink("clash://install-config?name=myurl=notes")).toBeNull();
  expect(
    decodeSubscriptionLink("clash://install-config?name=myurl=notes&url=https://example.invalid/work"),
  ).toEqual({ url: "https://example.invalid/work", name: "myurl=notes" });
  expect(
    decodeSubscriptionLink(
      "clash-verge://install-config?url=https%253A%252F%252Fexample.invalid%252Fsub&name=Work",
    ),
  ).toEqual({ url: "https://example.invalid/sub", name: "Work" });
  expect(decodeSubscriptionLink("https://example.invalid/sub?url=https://example.invalid/a")).toBeNull();
});

test("a deep link prefills the import dialog and imports after confirmation", async () => {
  const imported: [string, string | undefined][] = [];
  const app = await open("./App.tsx", {
    ...DESKTOP,
    urlScheme: "clash://install-config?url=http%3A%2F%2F127.0.0.1%3A9000%2Fsub.yaml&name=Work%20VPN",
    modules: modules({
      "Native.importProfile": async (url: string, name?: string) => {
        imported.push([url, name]);
        return {
          current: "Rimported",
          items: [],
          chain: { merge: "Merge", script: "Script", rules: "Rules", proxies: "Proxies", groups: "Groups" },
        };
      },
    }),
  });

  await app.waitFor("id:deep-link-import-dialog");
  expect(app.value("id:deep-link-import-url")).toBe("http://127.0.0.1:9000/sub.yaml");
  await app.press("id:deep-link-import-submit");
  await app.waitUntil(() => imported.length === 1);
  expect(imported).toEqual([["http://127.0.0.1:9000/sub.yaml", "Work VPN"]]);
  expect(app.shows("id:deep-link-import-dialog")).toBe(false);
});

test("a deep link wakes a silent window and cancellation imports nothing", async () => {
  const imported: string[] = [];
  const app = await open("./App.tsx", {
    ...DESKTOP,
    platform: "linux",
    modules: modules({
      "Native.verge": JSON.stringify({ start_page: "/", enable_silent_start: true }),
      "Native.importProfile": async (url: string) => {
        imported.push(url);
        return {};
      },
    }),
  });

  expect(app.window("main").state()).toBeNull();
  await app.openWithUrl("clash-verge://install-config?url=https%3A%2F%2Fexample.invalid%2Fwake.yaml");
  await app.waitFor("id:deep-link-import-dialog");
  expect(app.window("main").state()?.visible).toBe(true);
  expect(app.value("id:deep-link-import-url")).toBe("https://example.invalid/wake.yaml");
  await app.press("id:deep-link-import-cancel");
  expect(app.shows("id:deep-link-import-dialog")).toBe(false);
  expect(imported).toEqual([]);
});

test("a deep link import error stays in the dialog", async () => {
  const app = await open("./App.tsx", {
    ...DESKTOP,
    urlScheme: "clash://install-config?url=http%3A%2F%2F127.0.0.1%3A9000%2Fmissing.yaml",
    modules: modules({
      "Native.importProfile": async () => {
        throw new Error("failed to fetch subscription with status 404 Not Found");
      },
    }),
  });

  await app.waitFor("id:deep-link-import-dialog");
  await app.press("id:deep-link-import-submit");
  await app.waitFor("id:deep-link-import-error");
  expect(app.texts().some((text) => text.includes("404 Not Found"))).toBe(true);
  expect(app.shows("id:deep-link-import-dialog")).toBe(true);
});

test("the home settings dialog toggles cards and writes home_cards to verge.yaml", async () => {
  const patches: Record<string, unknown>[] = [];
  const verge = {
    start_page: "/",
    home_cards: {
      info: false,
      profile: true,
      proxy: true,
      network: true,
      mode: true,
      traffic: false,
      test: true,
      ip: true,
      clashinfo: true,
      systeminfo: true,
      legacy: true,
    },
  };
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.verge": JSON.stringify(verge),
      "Native.mihomoVersion": async () => ({ version: "v1.19.35", meta: true }),
      "Native.mihomoConfigs": async () => ({ mode: "rule", mixedPort: 7890, logLevel: "info" }),
      "Native.proxyView": async () => JSON.stringify(VIEW),
      "Native.patchVerge": async (patch: string) => {
        const parsed = JSON.parse(patch);
        patches.push(parsed);
        Object.assign(verge, parsed);
        return JSON.stringify(verge);
      },
    }),
  });

  await app.waitFor("id:home-cards-settings");
  expect(app.shows("id:home-traffic")).toBe(false);
  expect(app.shows("id:home-profile")).toBe(true);
  await app.press("id:home-cards-settings");
  await app.waitFor("id:home-cards-dialog");
  expect(app.accessibility("id:home-card-traffic")?.checked).toBe("false");

  await app.press("id:home-card-traffic");
  await app.waitUntil(() => patches.length === 1);
  expect(patches[0]).toEqual({
    home_cards: {
      info: false,
      profile: true,
      proxy: true,
      network: true,
      mode: true,
      traffic: true,
      test: true,
      ip: true,
      clashinfo: true,
      systeminfo: true,
      legacy: true,
    },
  });
  await app.waitFor("id:home-traffic");

  await app.press("id:home-card-profile");
  await app.waitUntil(() => patches.length === 2);
  expect((patches[1].home_cards as Record<string, boolean>).profile).toBe(false);
  expect(app.shows("id:home-profile")).toBe(false);
  await app.press("id:home-cards-close");
  expect(app.shows("id:home-cards-dialog")).toBe(false);
});

test("the home header's lightweight button closes the window and reopen brings it back", async () => {
  const app = await open("./App.tsx", {
    ...DESKTOP,
    platform: "linux",
    modules: modules({}),
  });

  await app.waitFor("id:home-lightweight");
  expect(app.window("main").state()?.visible).toBe(true);
  await app.press("id:home-lightweight");
  await app.waitUntil(() => app.window("main").state() === null);
  expect(app.window("main").state()).toBeNull();
  await app.reopen();
  await app.waitFor("id:home-page");
  expect(app.window("main").state()?.visible).toBe(true);
});

test("the home header's manual button opens the upstream documentation", async () => {
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({}),
  });

  await app.waitFor("id:home-manual");
  await app.press("id:home-manual");
  await app.waitUntil(() => app.openedUrls().includes("https://clash-verge-rev.github.io/index.html"));
});

test("the proxies provider dialog lists providers and updates one through the core", async () => {
  let updatedAt = "2026-12-14T12:00:00Z";
  const updated: string[] = [];
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.mihomoVersion": async () => ({ version: "v1.19.35", meta: true }),
      "Native.mihomoConfigs": async () => ({ mode: "rule", mixedPort: 7890, logLevel: "info" }),
      "Native.proxyView": async () =>
        JSON.stringify({
          ...VIEW,
          providers: [
            {
              name: "Corp",
              type: "proxy",
              vehicleType: "HTTP",
              updatedAt,
              proxyCount: 3,
            },
          ],
        }),
      "Native.proxyProviders": async () => [
        { name: "Corp", type: "Proxy", vehicleType: "HTTP", updatedAt, proxyCount: 3 },
      ],
      "Native.updateProxyProvider": async (name: string) => {
        updated.push(name);
        updatedAt = "2026-12-15T12:34:56Z";
      },
    }),
  });

  await app.press("id:route-proxies");
  await app.waitFor("id:proxies-providers-button");
  await app.press("id:proxies-providers-button");
  await app.waitFor("id:proxies-providers-dialog");
  await app.waitFor("text:Corp");
  expect(app.texts()).toContain("Proxy");
  expect(app.texts()).toContain("HTTP");
  expect(app.texts()).toContain("3 nodes");
  expect(
    app.shows("text:Update At: " + formatProviderTime("2026-12-14T12:00:00Z")),
  ).toBe(true);

  await app.press("id:provider-update-Corp");
  await app.waitUntil(() =>
    app.shows("text:Update At: " + formatProviderTime("2026-12-15T12:34:56Z")),
  );
  expect(updated).toEqual(["Corp"]);
  await app.press("id:proxies-providers-close");
  await app.waitUntil(() => !app.shows("id:proxies-providers-dialog"));
});

test("chain mode adds nodes in order, connects them through dialer-proxy, and clears", async () => {
  const applied: string[][] = [];
  const selections: [string, string][] = [];
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.mihomoVersion": async () => ({ version: "v1.19.35", meta: true }),
      "Native.mihomoConfigs": async () => ({ mode: "rule", mixedPort: 7890, logLevel: "info" }),
      "Native.proxyView": async () => JSON.stringify(VIEW),
      "Native.updateProxyChain": async (chain: string[]) => {
        applied.push(chain);
      },
      "Native.mihomoSelect": async (group: string, node: string) => {
        selections.push([group, node]);
      },
      "Native.closeAllConnections": async () => {},
    }),
  });

  await app.press("id:route-proxies");
  await app.waitFor("id:proxies-chain-toggle");
  await app.press("id:proxies-chain-toggle");
  await app.waitFor("id:proxies-chain-confirm");
  await app.press("id:proxies-chain-confirm-ok");
  await app.waitFor("id:proxies-chain-panel");
  await app.waitFor("id:member-Select-node-a");

  await app.press("id:member-Select-node-a");
  await app.waitFor("id:chain-item-node-a");
  await app.press("id:member-Select-node-b");
  await app.waitFor("id:chain-item-node-b");
  await app.press("id:proxies-chain-connect");
  await app.waitUntil(() => applied.length === 1);
  expect(applied[0]).toEqual(["node-a", "node-b"]);
  expect(selections).toEqual([["Select", "node-b"]]);
  await app.waitFor("text:Disconnect");

  await app.press("id:proxies-chain-connect");
  await app.waitUntil(() => applied.length === 2);
  expect(applied[1]).toEqual([]);
  expect(selections[1]).toEqual(["Select", "DIRECT"]);
  await app.waitFor("text:Connect");

  await app.press("id:proxies-chain-clear");
  await app.waitUntil(() => !app.shows("id:chain-item-node-a"));
  expect(applied[2]).toEqual([]);
});

test("a persisted proxy chain reopens connected after a restart", async () => {
  const app = await open("./App.tsx", {
    ...DESKTOP,
    storage: {
      "proxy-chain-mode-enabled": "true",
      "proxy-chain-items": JSON.stringify([
        { name: "node-a", recordId: "r-a", type: "Http", delay: 42, provider: "", proxyName: "node-a" },
        { name: "node-b", recordId: "r-b", type: "Socks5", delay: -1, provider: "", proxyName: "node-b" },
      ]),
      "proxy-chain-group": "Select",
    },
    modules: modules({
      "Native.mihomoVersion": async () => ({ version: "v1.19.35", meta: true }),
      "Native.mihomoConfigs": async () => ({ mode: "rule", mixedPort: 7890, logLevel: "info" }),
      "Native.proxyView": async () => JSON.stringify(VIEW),
      "Native.proxyChain": ["node-a", "node-b"],
      "Native.updateProxyChain": async () => {},
    }),
  });

  await app.press("id:route-proxies");
  await app.waitFor("id:proxies-chain-panel");
  await app.waitFor("id:chain-item-node-a");
  await app.waitFor("id:chain-item-node-b");
  await app.waitFor("text:Disconnect");
});

test("bypass helpers split comma and newline entries and reject invalid hosts", () => {
  expect(normalizeBypass(" corp.local, example.org\n*.internal ;  ")).toBe(
    "corp.local,example.org,*.internal",
  );
  expect(normalizeBypass("a.local\nb.local", ";")).toBe("a.local;b.local");
  expect(
    invalidBypassEntries(
      [
        "corp.local",
        "*.example.com",
        "127.0.0.1",
        "10.0.0.0/8",
        "::1",
        "2001:db8::/32",
        "<local>",
        "localhost",
        "http://bad.local",
        "bad host",
        "999.1.1.1",
        "10.0.0.0/99",
        "*.example.",
        "corp.local/24",
      ].join("\n"),
    ),
  ).toEqual([
    "http://bad.local",
    "bad host",
    "999.1.1.1",
    "10.0.0.0/99",
    "*.example.",
    "corp.local/24",
  ]);
});

test("the settings page switches proxy mode and edits the bypass list", async () => {
  const modes: string[] = [];
  const bypasses: string[] = [];
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.verge": JSON.stringify({
        start_page: "/",
        enable_system_proxy: true,
        proxy_auto_config: false,
        use_default_bypass: true,
        system_proxy_bypass: "",
      }),
      "Native.setSystemProxyMode": async (mode: string) => {
        modes.push(mode);
      },
      "Native.setSystemProxyBypass": async (useDefault: boolean, bypass: string) => {
        bypasses.push(`${useDefault}:${bypass}`);
      },
    }),
  });

  await app.press("id:route-settings");
  await app.waitFor("id:setting-system-proxy");
  await app.press("id:setting-proxy-mode");
  await app.press("text:PAC");
  await app.waitUntil(() => modes.length === 1);
  expect(modes).toEqual(["pac"]);

  await app.press("id:setting-bypass-open");
  await app.waitFor("id:bypass-dialog");
  expect(app.texts()).toContain(
    "Default list: localhost,127.0.0.1,192.168.0.0/16,10.0.0.0/8,172.16.0.0/12,::1",
  );
  await app.type("id:bypass-input", "corp.local, example.org");
  await app.press("id:bypass-use-default");
  await app.press("id:bypass-save");
  await app.waitUntil(() => bypasses.length === 1);
  expect(bypasses).toEqual(["false:corp.local,example.org"]);
  await app.waitUntil(() => !app.shows("id:bypass-dialog"));

  await app.press("id:setting-bypass-open");
  await app.waitFor("id:bypass-dialog");
  expect(app.value("id:bypass-input")).toBe("corp.local,example.org");
  expect(app.accessibility("id:bypass-use-default")?.checked).toBe("false");
  await app.press("id:bypass-restore-default");
  expect(app.value("id:bypass-input")).toBe("");
  expect(app.accessibility("id:bypass-use-default")?.checked).toBe("true");
  await app.press("id:bypass-save");
  await app.waitUntil(() => bypasses.length === 2);
  expect(bypasses[1]).toBe("true:");
});

test("the bypass dialog rejects invalid entries and keeps the old list on failure", async () => {
  const bypasses: string[] = [];
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.verge": JSON.stringify({
        start_page: "/",
        enable_system_proxy: true,
        use_default_bypass: true,
        system_proxy_bypass: "",
      }),
      "Native.setSystemProxyBypass": async (useDefault: boolean, bypass: string) => {
        bypasses.push(`${useDefault}:${bypass}`);
        throw new Error("the system proxy did not change: read back bypass=localhost");
      },
    }),
  });

  await app.press("id:route-settings");
  await app.waitFor("id:setting-bypass-open");
  await app.press("id:setting-bypass-open");
  await app.waitFor("id:bypass-dialog");
  await app.type("id:bypass-input", "bad host");
  await app.press("id:bypass-save");
  await app.waitFor("id:bypass-error");
  expect(app.texts()).toContain("Invalid bypass entry: bad host");
  expect(bypasses).toEqual([]);

  await app.clear("id:bypass-input");
  await app.type("id:bypass-input", "corp.local");
  await app.press("id:bypass-save");
  await app.waitUntil(() => bypasses.length === 1);
  await app.waitFor("text:the system proxy did not change: read back bypass=localhost");
  expect(bypasses).toEqual(["true:corp.local"]);
  expect(app.shows("id:bypass-dialog")).toBe(true);
});

test("a failed proxy mode change shows the error in the system card", async () => {
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.verge": JSON.stringify({
        start_page: "/",
        enable_system_proxy: true,
        proxy_auto_config: false,
      }),
      "Native.setSystemProxyMode": async () => {
        throw new Error("the PAC proxy did not change: read back pac=false");
      },
    }),
  });

  await app.press("id:route-settings");
  await app.waitFor("id:setting-proxy-mode");
  await app.press("id:setting-proxy-mode");
  await app.press("text:PAC");
  await app.waitFor("id:setting-system-error");
  expect(app.texts()).toContain("the PAC proxy did not change: read back pac=false");
});

test("the tray tooltip formats live rates and publishes only changes each second", () => {
  const rate = { up: 0, down: 0 };
  const published: string[] = [];
  const scheduled: { tick?: () => void; interval?: number } = {};
  const stop = startTrayTooltip(
    () => ({ up: rate.up, down: rate.down }),
    (tooltip) => published.push(tooltip),
    (next, ms) => {
      scheduled.tick = next;
      scheduled.interval = ms;
      return () => {};
    },
  );
  expect(scheduled.interval).toBe(1000);
  expect(published).toEqual([formatTrayTooltip(0, 0)]);
  expect(published[0]).toBe("Clash Verge\n↑ 0 B/s · ↓ 0 B/s");

  scheduled.tick?.();
  expect(published).toHaveLength(1);
  rate.up = 1024;
  rate.down = 2 * 1024 * 1024;
  scheduled.tick?.();
  expect(published[published.length - 1]).toBe("Clash Verge\n↑ 1.0 KB/s · ↓ 2.0 MB/s");
  stop();
});

test("the core exit watcher notifies once on an abnormal exit and ignores explicit stops", () => {
  let status = { mode: "sidecar", lastError: "" };
  const reported: string[] = [];
  const scheduled: { tick?: () => void; interval?: number } = {};
  const stop = startCoreExitWatcher(
    () => ({ ...status }),
    (error) => reported.push(error),
    (next, ms) => {
      scheduled.tick = next;
      scheduled.interval = ms;
      return () => {};
    },
  );
  expect(scheduled.interval).toBe(1000);
  expect(reported).toEqual([]);

  status = { mode: "notRunning", lastError: "the core exited (signal: 9)" };
  scheduled.tick?.();
  scheduled.tick?.();
  expect(reported).toEqual(["the core exited (signal: 9)"]);

  status = { mode: "sidecar", lastError: "" };
  scheduled.tick?.();
  status = { mode: "notRunning", lastError: "" };
  scheduled.tick?.();
  expect(reported).toEqual(["the core exited (signal: 9)"]);
  stop();

  const initial: string[] = [];
  const initialSchedule: { tick?: () => void } = {};
  startCoreExitWatcher(
    () => ({ mode: "notRunning", lastError: "failed to start" }),
    (error) => initial.push(error),
    (next) => {
      initialSchedule.tick = next;
      return () => {};
    },
  );
  initialSchedule.tick?.();
  expect(initial).toEqual([]);
});

test("subscription updates and service installation show system notifications", async () => {
  const notices: { id?: string; title?: string; body?: string }[] = [];
  let serviceState = { state: "notInstalled", version: "", protocol: "", detail: "" };
  const summary = {
    current: "demo",
    items: [
      { uid: "Merge", name: "", type: "merge", updated: null },
      { uid: "Script", name: "", type: "script", updated: null },
      { uid: "demo", name: "Demo Subscription", type: "remote", updated: 1797244232 },
      { uid: "other", name: "Other Subscription", type: "remote", updated: 1797244000 },
    ],
    chain: { merge: "Merge", script: "Script", rules: "Rules", proxies: "Proxies", groups: "Groups" },
  };
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: {
      ...modules({
        "Native.profileSummary": summary,
        "Native.generateConfig": async () => ({
          path: "/home/demo/clash-verge.yaml",
          keys: ["proxies"],
          logs: {},
        }),
        "Native.updateProfile": async (uid: string) => {
          if (uid === "other") throw new Error("status 500");
          return summary;
        },
        "Native.serviceStatus": async () => serviceState,
        "Native.installService": async () => {
          serviceState = { state: "installed", version: "0.1.0", protocol: "2.6", detail: "" };
        },
      }),
      nsh: {
        "Notifications.show": (options: { id?: string; title?: string; body?: string }) => {
          notices.push(options);
          return true;
        },
      },
    },
  });

  await app.press("id:route-profiles");
  await app.waitFor("id:profile-demo");
  await app.press("id:profile-refresh-demo");
  await app.waitUntil(() =>
    notices.some((notice) => notice.body === "Updated subscription: Demo Subscription"),
  );
  await app.press("id:profile-refresh-other");
  await app.waitUntil(() =>
    notices.some(
      (notice) =>
        notice.body === "Subscription Other Subscription failed to update: status 500",
    ),
  );

  await app.press("id:route-settings");
  await app.waitFor("id:setting-service-install");
  await app.press("id:setting-service-install");
  await app.waitUntil(() =>
    notices.some((notice) => notice.body === "The privileged service was installed"),
  );
  expect(notices.map((notice) => notice.body)).toEqual([
    "Updated subscription: Demo Subscription",
    "Subscription Other Subscription failed to update: status 500",
    "The privileged service was installed",
  ]);
});

test("the subscription auto update interval validates its range and persists through patchVerge", async () => {
  const patches: string[] = [];
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.verge": JSON.stringify({
        start_page: "/",
        profile_auto_update_interval: 0,
      }),
      "Native.patchVerge": async (patch: string) => {
        patches.push(patch);
        return JSON.stringify({ ...JSON.parse(patch), start_page: "/" });
      },
    }),
  });

  await app.press("id:route-settings");
  await app.waitFor("id:setting-profile-auto-update-interval");

  await app.clear("id:setting-profile-auto-update-interval");
  await app.type("id:setting-profile-auto-update-interval", "10081");
  await app.submit("id:setting-profile-auto-update-interval");
  await app.waitFor("id:setting-system-error");
  expect(app.texts()).toContain(
    "Auto update interval must be a whole number of minutes from 0 to 10080",
  );
  expect(patches).toEqual([]);

  await app.clear("id:setting-profile-auto-update-interval");
  await app.type("id:setting-profile-auto-update-interval", "1.5");
  await app.submit("id:setting-profile-auto-update-interval");
  await app.waitFor("id:setting-system-error");
  expect(patches).toEqual([]);

  await app.clear("id:setting-profile-auto-update-interval");
  await app.type("id:setting-profile-auto-update-interval", "60");
  await app.submit("id:setting-profile-auto-update-interval");
  await app.waitUntil(() => patches.includes('{"profile_auto_update_interval":60}'));
  expect(app.shows("id:setting-system-error")).toBe(false);

  await app.clear("id:setting-profile-auto-update-interval");
  await app.type("id:setting-profile-auto-update-interval", "0");
  await app.submit("id:setting-profile-auto-update-interval");
  await app.waitUntil(() => patches.includes('{"profile_auto_update_interval":0}'));
});

test("a remote subscription card switches its auto update option through the native module", async () => {
  const calls: [string, boolean][] = [];
  const chain = { merge: "Merge", script: "Script", rules: "Rules", proxies: "Proxies", groups: "Groups" };
  const summary = {
    current: "demo",
    items: [
      { uid: "Merge", name: "", type: "merge", updated: null },
      { uid: "Script", name: "", type: "script", updated: null },
      { uid: "demo", name: "Demo Subscription", type: "remote", updated: 1797244232, autoUpdate: true },
    ],
    chain,
  };
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.profileSummary": summary,
      "Native.generateConfig": async () => ({
        path: "/home/demo/clash-verge.yaml",
        keys: ["proxies"],
        logs: {},
      }),
      "Native.setProfileAutoUpdate": async (uid: string, enabled: boolean) => {
        calls.push([uid, enabled]);
        return {
          ...summary,
          items: summary.items.map((item) =>
            item.uid === uid ? { ...item, autoUpdate: enabled } : item,
          ),
        };
      },
    }),
  });

  await app.press("id:route-profiles");
  await app.waitFor("id:profile-auto-update-demo");
  expect(app.accessibility("id:profile-auto-update-demo")?.checked).toBe("true");

  await app.press("id:profile-auto-update-demo");
  await app.waitUntil(() => calls.length === 1);
  expect(calls).toEqual([["demo", false]]);
  await app.waitUntil(() => app.accessibility("id:profile-auto-update-demo")?.checked !== "true");
});

test("a scheduled update notifies for a new run and shows its result on the profile card", async () => {
  const notifications: { title?: string; body?: string }[] = [];
  const chain = { merge: "Merge", script: "Script", rules: "Rules", proxies: "Proxies", groups: "Groups" };
  const summary = {
    current: "demo",
    items: [
      { uid: "Merge", name: "", type: "merge", updated: null },
      { uid: "Script", name: "", type: "script", updated: null },
      { uid: "demo", name: "Demo Subscription", type: "remote", updated: 1797244232, autoUpdate: true },
    ],
    chain,
  };
  let current = JSON.stringify({ lastRunAt: 100, results: [] });
  let statusCalls = 0;
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: {
      ...modules({
        "Native.profileSummary": summary,
        "Native.generateConfig": async () => ({
          path: "/home/demo/clash-verge.yaml",
          keys: ["proxies"],
          logs: {},
        }),
        "Native.startProfileAutoUpdate": () => {},
        "Native.profileAutoUpdateStatus": () => {
          statusCalls += 1;
          return current;
        },
      }),
      nsh: {
        "Notifications.show": async (options: { title?: string; body?: string }) => {
          notifications.push(options);
          return "notification-id";
        },
      },
    },
  });

  await app.press("id:route-profiles");
  await app.waitFor("id:profile-auto-update-demo");
  await app.waitUntil(() => statusCalls >= 4);

  current = JSON.stringify({
    lastRunAt: 200,
    results: [{ uid: "demo", name: "Demo Subscription", success: false, message: "HTTP 404", at: 200 }],
  });
  await app.waitUntil(() => notifications.length === 1);
  expect(notifications[0].title).toBe("Subscription auto update");
  expect(notifications[0].body).toContain("0 of 1 updated");
  expect(notifications[0].body).toContain("Demo Subscription: HTTP 404");
  await app.waitFor("id:profile-auto-status-demo");
  await app.waitFor("text:Failed: HTTP 404");
});

test("the Clash card updates GeoData and shows its success and failure messages", async () => {
  let calls = 0;
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      "Native.clashConfig": JSON.stringify({ "log-level": "info", "mixed-port": 7890 }),
      "Native.updateGeoData": async () => {
        calls += 1;
        if (calls === 1) {
          return { files: [{ name: "geoip.metadb", bytes: 1024 }], reloaded: true };
        }
        throw new Error("the server returned HTTP 404");
      },
    }),
  });

  await app.press("id:route-settings");
  await app.waitFor("id:clash-update-geo");
  await app.press("id:clash-update-geo");
  await app.waitFor("id:clash-geo-success");
  expect(app.texts()).toContain("GeoData Updated");
  expect(calls).toBe(1);

  await app.press("id:clash-update-geo");
  await app.waitFor("id:clash-geo-error");
  expect(app.texts().some((text) => text.includes("the server returned HTTP 404"))).toBe(true);
  expect(app.shows("id:clash-geo-success")).toBe(false);
});

test("switching to settings and home reads page data through the async loaders, not the sync readers", async () => {
  const verge = JSON.stringify({ start_page: "/" });
  const appInfo = {
    dataDir: "/tmp/async-home",
    profilesDir: "/tmp/async-home/profiles",
    logsDir: "/tmp/async-home/logs",
    runtimeConfig: "/tmp/async-home/clash-verge.yaml",
    mixedPort: 7890,
    externalController: "127.0.0.1:9097",
    secret: "",
    clashCore: "verge-mihomo",
    logLevel: "info",
  };
  const clash = JSON.stringify({ "mixed-port": 7890, "log-level": "info" });
  const systemInfo = {
    os: "Ubuntu 24.04 LTS",
    kernel: "6.8.0-generic",
    arch: "x86_64",
    memoryUsed: 4294967296,
    memoryTotal: 17179869184,
    uptime: 90061,
  };
  const summary = {
    current: null,
    items: [],
    chain: { merge: "Merge", script: "Script", rules: "Rules", proxies: "Proxies", groups: "Groups" },
  };
  const loadCalls: string[] = [];
  const loader = (name: string, value: unknown) => async () => {
    loadCalls.push(name);
    return value;
  };
  const app = await open("./App.tsx", {
    ...DESKTOP,
    modules: modules({
      // If a page calls one of these sync readers again, its distinct value shows
      // up in the cards and the assertions below fail.
      "Native.verge": JSON.stringify({ start_page: "/", home_cards: { profile: false, clashinfo: false } }),
      "Native.appInfo": { ...appInfo, dataDir: "/tmp/sync-home", mixedPort: 1111 },
      "Native.clashConfig": JSON.stringify({ "mixed-port": 1111, "log-level": "sync-level" }),
      "Native.corePath": "/sync/core",
      "Native.systemInfo": { ...systemInfo, os: "SyncOS" },
      "Native.profileSummary": {
        ...summary,
        current: "SyncProfile",
        items: [{ uid: "SyncProfile", name: "Sync Profile", type: "local", updated: 1 }],
      },
      "Native.systemLanguage": "en",
      "Native.loadVerge": loader("loadVerge", verge),
      "Native.loadAppInfo": loader("loadAppInfo", appInfo),
      "Native.loadClashConfig": loader("loadClashConfig", clash),
      "Native.loadCorePath": loader("loadCorePath", "/opt/verge-mihomo"),
      "Native.loadSystemInfo": loader("loadSystemInfo", systemInfo),
      "Native.loadProfileSummary": loader("loadProfileSummary", summary),
      "Native.loadSystemLanguage": loader("loadSystemLanguage", "AsyncLangMarker"),
    }),
  });

  await app.waitFor("id:home-profile");
  expect(app.texts()).toContain("No subscription yet");
  expect(app.texts()).not.toContain("Sync Profile");
  expect(app.texts()).toContain("Ubuntu 24.04 LTS");
  expect(app.texts()).not.toContain("SyncOS");
  expect(app.texts()).toContain("/opt/verge-mihomo");
  expect(app.texts()).not.toContain("/sync/core");
  expect(loadCalls).toContain("loadVerge");
  expect(loadCalls).toContain("loadProfileSummary");

  loadCalls.length = 0;
  await app.press("id:route-settings");
  await app.waitFor("id:settings-system");
  expect(app.value("id:clash-mixed-port")).toBe("7890");
  expect(app.texts()).toContain("info");
  expect(app.texts()).not.toContain("sync-level");
  expect(app.texts()).toContain("/opt/verge-mihomo");
  expect(app.texts()).not.toContain("/sync/core");
  expect(app.texts()).toContain("AsyncLangMarker");
  expect(loadCalls).toContain("loadVerge");
  expect(loadCalls).toContain("loadAppInfo");
  expect(loadCalls).toContain("loadClashConfig");
  expect(loadCalls).toContain("loadCorePath");
  expect(loadCalls).toContain("loadSystemLanguage");

  loadCalls.length = 0;
  await app.press("id:route-home");
  await app.waitFor("id:home-profile");
  expect(app.texts()).toContain("No subscription yet");
  expect(loadCalls).toContain("loadVerge");
  expect(loadCalls).toContain("loadProfileSummary");
  expect(loadCalls).toContain("loadSystemInfo");
});

test("the control layer keeps its five state classes and reduced-motion transitions", () => {
  for (const variant of ["primary", "secondary", "ghost", "danger"] as const) {
    const cls = buttonClass(variant);
    expect(cls).toContain("hover:");
    expect(cls).toContain("active:");
    expect(cls).toContain("focus-visible:ring-2");
    expect(cls).toContain("disabled:opacity-45");
    expect(cls).toContain("motion-reduce:transition-none");
    expect(cls).toContain("h-(--control-height)");
    expect(cls).toContain("rounded-(--radius-control)");
  }
  expect(BUTTON_BASE_CLASS).toContain("transition-colors");
  expect(INPUT_BASE_CLASS).toContain("focus:border-primary");
  expect(INPUT_BASE_CLASS).toContain("focus:ring-2 focus:ring-primary");
  expect(INPUT_BASE_CLASS).toContain("disabled:opacity-45");
  expect(INPUT_BASE_CLASS).toContain("motion-reduce:transition-none");
  expect(SEGMENTED_INDICATOR_CLASS).toContain("transition-transform");
  expect(SEGMENTED_INDICATOR_CLASS).toContain("motion-reduce:transition-none");
  expect(SEGMENTED_INDICATOR_CLASS).not.toContain("translate-y");
});

test("the controls showcase follows platform tokens and drives every control state", async () => {
  const platforms: ["macos" | "windows" | "linux", number, number][] = [
    ["macos", 28, 46],
    ["windows", 32, 53],
    ["linux", 34, 56],
  ];
  for (const [os, height, toggleWidth] of platforms) {
    const app = await open("./App.tsx", {
      ...DESKTOP,
      platform: os,
      colorScheme: "light",
      modules: modules({
        "Native.verge": JSON.stringify({ start_page: "/__controls", theme_mode: "light", language: "en" }),
        "Native.systemLanguage": "en",
      }),
    });
    await app.waitFor("id:controls-page");
    expect(app.layout("id:controls-btn-primary")?.height).toBe(height);
    expect(app.layout("id:controls-input")?.height).toBe(height);
    expect(app.layout("id:controls-toggle-off")?.height).toBe(height);
    expect(app.layout("id:controls-toggle-off")?.width).toBe(toggleWidth);
    expect(app.layout("id:controls-segmented")?.height).toBe(height);
    expect(app.layout("id:controls-icon-play")?.height).toBe(height);

    if (os !== "linux") continue;
    expect(app.accessibility("id:controls-toggle-on")?.checked).toBe("true");
    await app.press("id:controls-toggle-off");
    expect(app.accessibility("id:controls-toggle-off")?.checked).toBe("true");
    await expect(app.press("id:controls-toggle-disabled-off")).rejects.toMatchObject({
      code: "ERR_NSH_TEST_DISABLED",
    });
    expect(app.viewStyle("id:controls-btn-disabled")?.effectiveOpacity).toBeLessThan(1);

    const rest = app.viewStyle("id:controls-btn-secondary")?.backgroundColor;
    await app.hover("id:controls-btn-secondary");
    expect(app.viewStyle("id:controls-btn-secondary")?.backgroundColor).not.toBe(rest);

    expect(app.accessibility("id:controls-seg-rule")?.selected).toBe(true);
    await app.press("id:controls-seg-global");
    expect(app.accessibility("id:controls-seg-global")?.selected).toBe(true);
    expect(app.accessibility("id:controls-seg-rule")?.selected).toBe(false);

    await app.press("id:controls-select");
    await app.press("text:Global >> nth=1");
    expect(app.accessibility("label:Mode")?.value).toBe("Global");

    await app.press("id:controls-dialog-open");
    await app.waitFor("id:controls-dialog");
    const texts = app.texts();
    expect(texts).toContain("Sample dialog");
    expect(texts).toContain("Unified header, body and actions");
    expect(texts).toContain("Cancel");
    expect(texts).toContain("Confirm");
    await app.press("id:controls-dialog-cancel");
    await app.waitUntil(() => !app.shows("id:controls-dialog"));
  }
});
