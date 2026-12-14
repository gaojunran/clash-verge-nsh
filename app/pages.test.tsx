// The two pages P2-D adds, headless: what their cards read and what a press sends
// (`docs/p2-runtime.md` §2). The Rust extension is replaced by stand-ins, so these
// tests say nothing about the core — `cargo test` covers that against a real core —
// and everything about the shell: which calls a page makes, what it draws from the
// answers, and which one it sends when a mode or a node is switched.
import { expect, open, test } from "nsh/test";
import type { OpenOptions } from "nsh/test";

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

/**
 * The extension's exports as the shell calls them. A value stands in for what the
 * shell reads synchronously, a function for what it awaits; whatever a test does not
 * name keeps the real Rust one — which is why every test stubs what it touches.
 */
function modules(overrides: Record<string, unknown>): OpenOptions["modules"] {
  return {
    "clash-verge-native": {
      "Native.verge": JSON.stringify({ start_page: "/" }),
      "Native.coreStatus": NOT_RUNNING,
      "Native.corePath": "/opt/verge-mihomo",
      "Native.coreVersion": async () => "",
      ...overrides,
    },
  };
}

test("the cards say the core is not running rather than show numbers it never gave", async () => {
  const notRunning = async () => {
    throw new Error("the core's API needs a running core");
  };
  const app = await open("./App.tsx", {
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
});

test("the home cards show what the core reports, and a mode switch is a patch of one field", async () => {
  const patches: string[] = [];
  const app = await open("./App.tsx", {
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
  expect(app.texts()).toContain("0 B/s");
  expect(app.texts()).toContain("0 B");
  expect(app.texts()).toContain("Downloaded");
  expect(app.texts()).toContain("0");

  await app.press("id:mode-global");
  // One field, as JSON: the core applies a patch and keeps everything else.
  expect(patches).toEqual(['{"mode":"global"}']);
});

test("the current-proxy card's node select chooses a member of the group it shows", async () => {
  const chosen: [string, string][] = [];
  const app = await open("./App.tsx", {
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
  // The card is `bg-card`: white in the light theme, #282A36 once dark is shown.
  expect(light).toBe("#ffffffff");
  expect(app.viewStyle("id:current-proxy")?.backgroundColor).toBe("#282a36ff");
  expect(app.accessibility("id:theme-dark")?.selected).toBe(true);
});

test("the proxies page lists a group's members and a press chooses one", async () => {
  const chosen: [string, string][] = [];
  const app = await open("./App.tsx", {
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
  await app.waitFor("id:member-Select-node-b");
  expect(app.texts()).toContain("42 ms");
  expect(app.texts()).toContain("—");

  await app.press("id:member-Select-node-b");
  expect(chosen).toEqual([["Select", "node-b"]]);
});
