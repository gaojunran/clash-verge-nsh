// Upstream's home `TestCard` (`test-card.tsx`): the websites from `verge.yaml`'s
// `test_list` (or upstream's four defaults) as pressable tiles; a press runs
// `testDelay` through the core's mixed port and the header action tests them all.
import { signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { t } from "nsh/i18n";
import { Native } from "clash-verge-native";
import delayTest from "../../assets/icons/ui/delay-test.svg";
import globe from "../../assets/icons/ui/globe.svg";
import { Card } from "../components/Card";
import { Empty } from "../components/Empty";
import { Icon } from "../components/Icon";
import { IconButton } from "../components/IconButton";
import { readTestList, type SiteResult, type TestItem } from "../test-sites";

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function timedOut(result: SiteResult): boolean {
  const reason = result.error.toLowerCase();
  return reason.includes("time") || reason.includes("timeout");
}

export function TestCard() {
  const sites = readTestList();
  const results = signal<Record<string, SiteResult>>({});
  const testing = signal<string[]>([]);
  const runningAll = signal(false);
  const failure = signal("");

  const runSite = async (item: TestItem) => {
    testing.update((list) => (list.includes(item.uid) ? list : [...list, item.uid]));
    try {
      const result = await Native.testDelay(item.url);
      results.update((map) => ({ ...map, [item.uid]: result }));
    } catch (error) {
      results.update((map) => ({
        ...map,
        [item.uid]: { url: item.url, status: 0, delayMs: 0, error: errorMessage(error) },
      }));
    } finally {
      testing.update((list) => list.filter((uid) => uid !== item.uid));
    }
  };

  const testSite = async (item: TestItem) => {
    if (runningAll() || testing().includes(item.uid)) return;
    failure.set("");
    await runSite(item);
  };

  const testAll = async () => {
    if (runningAll()) return;
    runningAll.set(true);
    failure.set("");
    await Promise.all(sites.map((item) => runSite(item)));
    runningAll.set(false);
  };

  const label = (item: TestItem) => {
    if (testing().includes(item.uid)) {
      return t("home.components.currentProxy.status.testing");
    }
    const result = results()[item.uid];
    if (!result) return t("home.components.currentProxy.status.untested");
    if (result.status > 0) return `${result.status} · ${result.delayMs} ms`;
    return timedOut(result)
      ? t("home.components.currentProxy.status.timeout")
      : t("home.components.currentProxy.status.error");
  };

  const tone = (item: TestItem) => {
    if (testing().includes(item.uid)) return "text-muted-foreground";
    const result = results()[item.uid];
    if (!result) return "text-muted-foreground";
    if (result.status >= 200 && result.status < 400) return "text-success";
    if (result.status > 0) return "text-warning";
    return "text-destructive";
  };

  return (
    <Card
      testID="home-tests"
      title={t("home.components.tests.title")}
      icon={delayTest}
      tone="primary"
      action={
        <IconButton
          testID="home-tests-all"
          icon={delayTest}
          label={t("tests.page.actions.testAll")}
          disabled={runningAll() || sites.length === 0}
          onPress={() => void testAll()}
        />
      }
    >
      <If
        when={sites.length > 0}
        else={<Empty text={t("shared.statuses.empty")} />}
      >
        <View class="flex-row flex-wrap gap-2">
          <Each of={sites}>
            {(item) => (
              <Button
                testID={`home-test-${item().uid}`}
                accessibilityLabel={`${t("tests.components.item.actions.test")} ${item().name}`}
                disabled={runningAll() || testing().includes(item().uid)}
                onPress={() => void testSite(item())}
                class="min-w-[88px] flex-1 items-center gap-1 rounded-xl border border-foreground/10 bg-muted px-2 py-2 hover:bg-foreground/6 active:bg-foreground/8 disabled:opacity-60"
              >
                <Icon src={globe} size={22} class="tint-foreground/70" />
                <Text
                  class="text-xs font-medium text-card-foreground"
                  style={{ numberOfLines: 1 }}
                >
                  {item().name}
                </Text>
                <Text class={`text-[11px] ${tone(item())}`} style={{ numberOfLines: 1 }}>
                  {label(item())}
                </Text>
              </Button>
            )}
          </Each>
        </View>
      </If>
      <If when={failure() !== ""}>
        <Text class="mt-2 text-xs text-destructive" style={{ numberOfLines: 2 }}>
          {failure()}
        </Text>
      </If>
    </Card>
  );
}
