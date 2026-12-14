// The core's own output, on the logs page (P2-C's `coreLogs()`). It is a tail, not a
// file browser: the ring holds the last 100 lines the core wrote, oldest first, and the
// page follows it while the core runs.
import { cleanup, Scroll, signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import { Native } from "clash-verge-native";

// The reader tasks fill the ring as the core writes, so a still-open page goes stale.
const POLL = 1000;
// A tail long enough to read, short enough that the page's other content stays in reach.
const TAIL_HEIGHT = 360;

export function CoreLogs() {
  const lines = signal<string[]>(Native.coreLogs());
  const tick = setInterval(() => lines.set(Native.coreLogs()), POLL);
  cleanup(() => clearInterval(tick));

  return (
    <View class="gap-2 rounded-(--radius) border border-border bg-card p-4">
      <View class="flex-row items-center gap-2">
        <Text class="text-sm font-medium text-card-foreground">{t("shell.core.logs.title")}</Text>
        <View class="flex-1" />
        <Text class="text-xs text-muted-foreground">{t("shell.core.logs.hint")}</Text>
      </View>

      <If when={lines().length === 0}>
        <Text class="text-xs text-muted-foreground">{t("shell.core.logs.empty")}</Text>
      </If>

      <Scroll style={{ maxHeight: TAIL_HEIGHT }}>
        <View class="gap-0.5" selectable>
          <Each of={lines()} key="index">
            {(line) => <Text class="font-mono text-xs text-card-foreground">{line()}</Text>}
          </Each>
        </View>
      </Scroll>
    </View>
  );
}
