// The tests page (P3 #6): node latency for the current group or every node, and
// website connectivity through the core's mixed port. The backend measures all
// nodes of a group concurrently (`delayNodes`) and one site per `testDelay`; this
// page draws the results, lets a row re-test on its own, and the header button
// runs every node and every site together.
import { cleanup, List, Scroll, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { t } from "nsh/i18n";
import { Native } from "clash-verge-native";
import delayTest from "../../assets/icons/ui/delay-test.svg";
import globe from "../../assets/icons/ui/globe.svg";
import { Card } from "../components/Card";
import { Chip } from "../components/Chip";
import { Empty } from "../components/Empty";
import { ErrorState } from "../components/ErrorState";
import { FieldSelect } from "../components/FieldSelect";
import { Icon } from "../components/Icon";
import { PageHeader } from "../components/PageHeader";
import { delayOf, delayTone, type ProxyView } from "../proxy-view";

interface TestItem {
  uid: string;
  name: string;
  url: string;
}

interface SiteResult {
  url: string;
  status: number;
  delayMs: number;
  error: string;
}

interface NodeOutcome {
  delay: number;
  error: string;
}

interface NodeRow {
  key: string;
  recordId: string;
  name: string;
  provider: string;
  proxyName: string;
  delay: number;
  error: string;
  testing: boolean;
}

/** The four sites upstream's test card offers on a first launch (`test-card.tsx:53`). */
const DEFAULT_TEST_LIST: TestItem[] = [
  { uid: "apple", name: "Apple", url: "https://www.apple.com" },
  { uid: "github", name: "GitHub", url: "https://www.github.com" },
  { uid: "google", name: "Google", url: "https://www.google.com" },
  { uid: "youtube", name: "YouTube", url: "https://www.youtube.com" },
];

function readTestList(): TestItem[] {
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

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function nodeKey(provider: string, proxyName: string): string {
  return `${provider}\0${proxyName}`;
}

function delayText(delay: number): string {
  if (delay === -2) return t("home.components.currentProxy.status.testing");
  if (delay < 0) return "-";
  if (delay > 1e5) return t("home.components.currentProxy.status.error");
  if (delay === 0 || delay >= 10000) return t("home.components.currentProxy.status.timeout");
  return String(delay);
}

/** The unique node members of the selected groups (all visible groups when empty). */
function collectNodeRows(
  view: ProxyView | null,
  scope: string,
  outcomes: Record<string, NodeOutcome>,
  testing: string[],
): NodeRow[] {
  if (!view) return [];
  const seen = new Set<string>();
  const rows: NodeRow[] = [];
  for (const group of view.groups) {
    if (group.hidden) continue;
    if (scope && group.name !== scope) continue;
    for (const member of group.members) {
      if (member.kind !== "node") continue;
      const record = view.records[member.recordId];
      if (!record || record.hidden) continue;
      const provider = record.source.kind === "provider" ? record.source.providerName : "";
      const proxyName = record.source.proxyName;
      const key = nodeKey(provider, proxyName);
      if (seen.has(key)) continue;
      seen.add(key);
      const outcome = outcomes[key];
      rows.push({
        key,
        recordId: record.recordId,
        name: record.name,
        provider,
        proxyName,
        delay: outcome?.delay ?? delayOf(record),
        error: outcome?.error ?? "",
        testing: testing.includes(key),
      });
    }
  }
  return rows;
}

function NodeRowItem(props: {
  item: () => NodeRow;
  busy: () => boolean;
  onTest: (row: NodeRow) => void;
}) {
  const row = () => props.item();
  const tone = () => (row().error ? "error" : delayTone(row().delay));
  const label = () =>
    row().testing
      ? t("home.components.currentProxy.status.testing")
      : row().error
        ? t("home.components.currentProxy.status.error")
        : delayText(row().delay);
  return (
    <View
      testID={`tests-node-${row().recordId}`}
      class="flex-row items-center gap-2 border-b border-border py-1.5 last:border-b-0"
      style={{ minHeight: 42 }}
    >
      <View class="min-w-0 flex-1 gap-0.5">
        <Text class="text-sm text-card-foreground" style={{ numberOfLines: 1 }}>
          {row().name}
        </Text>
        <If when={row().provider}>
          <Text class="text-[11px] text-muted-foreground" style={{ numberOfLines: 1 }}>
            {row().provider}
          </Text>
        </If>
      </View>
      <If
        when={!row().testing}
        else={<Chip label={label()} tone="neutral" soft />}
      >
        <Chip label={label()} tone={tone()} />
      </If>
      <Button
        testID={`tests-node-delay-${row().recordId}`}
        accessibilityLabel={`${t("shell.tests.testNode")} ${row().name}`}
        disabled={props.busy() || row().testing}
        onPress={() => props.onTest(row())}
        class="h-7 items-center rounded-lg border border-foreground/23 px-2 hover:bg-foreground/6 disabled:opacity-50"
      >
        <Text class="text-xs text-foreground">{t("shell.tests.testNode")}</Text>
      </Button>
    </View>
  );
}

function SiteRowItem(props: {
  item: () => TestItem;
  outcome: () => SiteResult | null;
  testing: () => boolean;
  busy: () => boolean;
  onTest: (item: TestItem) => void;
}) {
  const item = () => props.item();
  const outcome = () => props.outcome();
  const status = () => outcome()?.status ?? 0;
  const timedOut = () => {
    const reason = outcome()?.error.toLowerCase() ?? "";
    return reason.includes("time") || reason.includes("timeout");
  };
  const statusTone = () => {
    const code = status();
    return code >= 200 && code < 400 ? "success" : "warning";
  };
  return (
    <View
      testID={`tests-site-${item().uid}`}
      class="flex-row items-center gap-3 border-b border-border py-2 last:border-b-0"
      style={{ minHeight: 50 }}
    >
      <View class="min-w-0 flex-1 gap-0.5">
        <Text class="text-sm font-medium text-card-foreground" style={{ numberOfLines: 1 }}>
          {item().name}
        </Text>
        <Text class="text-xs text-muted-foreground" style={{ numberOfLines: 1 }}>
          {item().url}
        </Text>
        <If when={outcome()?.error && !props.testing()}>
          <Text class="text-xs text-destructive" style={{ numberOfLines: 1 }}>
            {outcome()?.error ?? ""}
          </Text>
        </If>
      </View>
      <If when={props.testing()}>
        <Chip label={t("home.components.currentProxy.status.testing")} tone="neutral" soft />
      </If>
      <If when={!props.testing() && outcome() === null}>
        <Text class="text-xs text-muted-foreground">
          {t("home.components.currentProxy.status.untested")}
        </Text>
      </If>
      <If when={!props.testing() && outcome() !== null}>
        <Chip
          label={
            status() > 0
              ? String(status())
              : timedOut()
                ? t("home.components.currentProxy.status.timeout")
                : t("home.components.currentProxy.status.error")
          }
          tone={status() > 0 ? statusTone() : "error"}
        />
        <Text class="w-[64px] text-right text-xs text-muted-foreground">
          {`${outcome()?.delayMs ?? 0} ms`}
        </Text>
      </If>
      <Button
        testID={`tests-site-test-${item().uid}`}
        accessibilityLabel={`${t("tests.components.item.actions.test")} ${item().name}`}
        disabled={props.busy() || props.testing()}
        onPress={() => props.onTest(item())}
        class="h-7 items-center rounded-lg border border-foreground/23 px-2 hover:bg-foreground/6 disabled:opacity-50"
      >
        <Text class="text-xs text-foreground">{t("tests.components.item.actions.test")}</Text>
      </Button>
    </View>
  );
}

export function TestsPage() {
  const status = signal(Native.coreStatus());
  const view = signal<ProxyView | null>(null);
  const failure = signal("");
  const scope = signal("");
  const runningAll = signal(false);
  const testingNodes = signal<string[]>([]);
  const testingSites = signal<string[]>([]);
  const nodeOutcomes = signal<Record<string, NodeOutcome>>({});
  const siteResults = signal<Record<string, SiteResult>>({});
  const sites = readTestList();

  const running = () => status().mode !== "notRunning";

  const load = async () => {
    try {
      const raw = await Native.proxyView();
      view.set(JSON.parse(raw) as ProxyView);
      failure.set("");
    } catch (error) {
      failure.set(errorMessage(error));
    }
  };

  const initiallyRunning = status().mode !== "notRunning";
  if (initiallyRunning) void load();
  let wasRunning = initiallyRunning;
  const tick = setInterval(() => {
    const next = Native.coreStatus();
    const nowRunning = next.mode !== "notRunning";
    status.set(next);
    if (nowRunning && !wasRunning) void load();
    wasRunning = nowRunning;
  }, 1000);
  cleanup(() => clearInterval(tick));

  const nodeRows = () =>
    collectNodeRows(view(), scope(), nodeOutcomes(), testingNodes());

  const groups = () => (view()?.groups ?? []).filter((group) => !group.hidden);

  const testNode = async (row: NodeRow) => {
    if (runningAll() || testingNodes().includes(row.key)) return;
    testingNodes.update((list) => [...list, row.key]);
    try {
      const delay = await Native.mihomoDelay(row.proxyName, row.provider);
      nodeOutcomes.update((map) => ({ ...map, [row.key]: { delay, error: "" } }));
    } catch (error) {
      nodeOutcomes.update((map) => ({
        ...map,
        [row.key]: { delay: 100001, error: errorMessage(error) },
      }));
    } finally {
      testingNodes.update((list) => list.filter((key) => key !== row.key));
    }
  };

  const testSite = async (item: TestItem) => {
    if (runningAll() || testingSites().includes(item.uid)) return;
    testingSites.update((list) => [...list, item.uid]);
    try {
      const result = await Native.testDelay(item.url);
      siteResults.update((map) => ({ ...map, [item.uid]: result }));
    } catch (error) {
      siteResults.update((map) => ({
        ...map,
        [item.uid]: { url: item.url, status: 0, delayMs: 0, error: errorMessage(error) },
      }));
    } finally {
      testingSites.update((list) => list.filter((uid) => uid !== item.uid));
    }
  };

  const testAll = async () => {
    if (runningAll()) return;
    runningAll.set(true);
    failure.set("");
    const allKeys = collectNodeRows(view(), "", nodeOutcomes(), []).map((row) => row.key);
    testingNodes.set(allKeys);
    testingSites.set(sites.map((item) => item.uid));
    const nodeTask = Native.delayNodes("")
      .then((rows) => {
        const next: Record<string, NodeOutcome> = {};
        for (const row of rows) {
          next[nodeKey(row.provider, row.proxyName)] = {
            delay: row.error ? 100001 : row.delay,
            error: row.error,
          };
        }
        nodeOutcomes.update((map) => ({ ...map, ...next }));
      })
      .catch((error) => failure.set(errorMessage(error)))
      .finally(() => testingNodes.set([]));
    const siteTasks = sites.map((item) =>
      Native.testDelay(item.url)
        .then((result) => siteResults.update((map) => ({ ...map, [item.uid]: result })))
        .catch((error) =>
          siteResults.update((map) => ({
            ...map,
            [item.uid]: { url: item.url, status: 0, delayMs: 0, error: errorMessage(error) },
          })),
        )
        .finally(() =>
          testingSites.update((list) => list.filter((uid) => uid !== item.uid)),
        ),
    );
    await Promise.all([nodeTask, ...siteTasks]);
    runningAll.set(false);
  };

  const headerButton = () => (
    <Button
      testID="tests-all"
      accessibilityLabel={t("tests.page.actions.testAll")}
      disabled={runningAll()}
      onPress={() => void testAll()}
      class="h-8 flex-row items-center gap-1.5 rounded-lg border border-primary bg-primary px-3 hover:bg-primary/90 disabled:opacity-50"
    >
      <Icon src={delayTest} size={18} class="tint-primary-foreground" />
      <Text class="text-sm font-medium text-primary-foreground">
        {t("tests.page.actions.testAll")}
      </Text>
    </Button>
  );

  return (
    <View testID="tests-page" class="flex-1 bg-background">
      <PageHeader title={t("tests.page.title")}>{headerButton()}</PageHeader>

      <If when={!running()}>
        <View class="flex-1 justify-center px-2.5 py-2.5">
          <Empty
            text={t("shell.connections.coreNotRunning")}
            hint={t("shell.tests.coreNotRunningHint")}
          />
        </View>
      </If>

      <If when={running()}>
        <Scroll class="flex-1 bg-background">
          <View class="gap-3 px-2.5 py-2.5">
            <If when={failure() !== ""}>
              <ErrorState
                title={t("proxies.page.empty.coreUnavailable.title")}
                message={failure()}
                onRetry={() => void load()}
              />
            </If>

            <View testID="tests-nodes-card">
              <Card
                title={t("shell.tests.nodes")}
                icon={delayTest}
                tone="primary"
                action={
                  <View style={{ width: 156 }}>
                    <FieldSelect
                      testID="tests-group"
                      label={t("shell.tests.group")}
                      items={[
                        { value: "", title: t("shell.tests.allNodes") },
                        ...groups().map((group) => ({ value: group.name, title: group.name })),
                      ]}
                      value={scope()}
                      display={scope() ? scope() : t("shell.tests.allNodes")}
                      disabled={runningAll()}
                      onChange={(value) => scope.set(value)}
                    />
                  </View>
                }
              >
                <View style={{ height: 188 }}>
                  <List
                    each={nodeRows()}
                    keyExtractor={(row) => row.key}
                    estimatedItemSize={42}
                    style={{ flex: 1 }}
                    empty={
                      <Empty
                        text={t("home.components.currentProxy.status.noProxyNode")}
                      />
                    }
                  >
                    {(item) => (
                      <NodeRowItem
                        item={item}
                        busy={() => runningAll()}
                        onTest={(row) => void testNode(row)}
                      />
                    )}
                  </List>
                </View>
              </Card>
            </View>

            <View testID="tests-sites-card">
              <Card title={t("home.components.tests.title")} icon={globe} tone="info">
                <View>
                  <Each of={sites}>
                    {(item, index) => (
                      <SiteRowItem
                        item={() => item()}
                        outcome={() => siteResults()[item().uid] ?? null}
                        testing={() => testingSites().includes(item().uid)}
                        busy={() => runningAll()}
                        onTest={(site) => void testSite(site)}
                      />
                    )}
                  </Each>
                  <If when={sites.length === 0}>
                    <Empty text={t("shared.statuses.empty")} />
                  </If>
                </View>
              </Card>
            </View>
          </View>
        </Scroll>
      </If>
    </View>
  );
}
