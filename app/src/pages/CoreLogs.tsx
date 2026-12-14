// The core's own output, on the logs page (P2-C's `coreLogs()`), at design batch 3
// (`docs/design-spec.md` §4.5): a full-height list of the ring's last 100 lines,
// with local search, pause/follow, clear and copy. The ring belongs to the core, so
// clearing hides what was already shown rather than deleting the file behind it.
import { Clipboard, cleanup, List, signal, Text, View } from "nsh";
import { Input } from "nsh/base";
import { t } from "nsh/i18n";
import { Native } from "clash-verge-native";
import clearIcon from "../../assets/icons/ui/clear.svg";
import copyIcon from "../../assets/icons/ui/copy.svg";
import pauseIcon from "../../assets/icons/ui/pause.svg";
import playIcon from "../../assets/icons/ui/play.svg";
import { Empty } from "../components/Empty";
import { IconButton } from "../components/IconButton";
import { PageHeader } from "../components/PageHeader";

// The reader tasks fill the ring as the core writes, so a still-open page goes stale.
const POLL = 1000;
const MAX_LINES = 100;

/** What the ring gained over the last read, even once it started dropping old lines. */
function appended(previous: string[], next: string[]): string[] {
  const max = Math.min(previous.length, next.length);
  for (let k = max; k > 0; k--) {
    let matches = true;
    for (let i = 0; i < k; i++) {
      if (previous[previous.length - k + i] !== next[i]) {
        matches = false;
        break;
      }
    }
    if (matches) return next.slice(k);
  }
  return next;
}

export function CoreLogs() {
  const initial = Native.coreLogs();
  const lines = signal<string[]>(initial);
  const raw = signal<string[]>(initial);
  const cleared = signal(false);
  const paused = signal(false);
  const query = signal("");

  const read = () => {
    const next = Native.coreLogs();
    if (!cleared()) {
      raw.set(next);
      lines.set(next);
      return;
    }
    const fresh = appended(raw(), next);
    raw.set(next);
    if (fresh.length > 0) lines.update((current) => [...current, ...fresh].slice(-MAX_LINES));
  };

  const tick = setInterval(() => {
    if (!paused()) read();
  }, POLL);
  cleanup(() => clearInterval(tick));

  const visible = () => {
    const search = query().trim().toLowerCase();
    const current = lines();
    return search ? current.filter((line) => line.toLowerCase().includes(search)) : current;
  };

  const clear = () => {
    raw.set(Native.coreLogs());
    cleared.set(true);
    lines.set([]);
  };

  const togglePause = () => {
    const next = !paused();
    paused.set(next);
    if (!next) read();
  };

  const copy = () => {
    const text = visible().join("\n");
    if (!text) return;
    Clipboard.writeText(text).catch((error) => console.warn(`copying logs failed: ${error}`));
  };

  return (
    <View testID="logs-page" class="flex-1 bg-background">
      <PageHeader title={t("logs.page.title")}>
        <IconButton
          testID="logs-pause"
          icon={paused() ? playIcon : pauseIcon}
          label={paused() ? t("shared.actions.resume") : t("shared.actions.pause")}
          onPress={togglePause}
        />
        <IconButton
          testID="logs-clear"
          icon={clearIcon}
          label={t("shared.actions.clear")}
          onPress={clear}
        />
        <IconButton
          testID="logs-copy"
          icon={copyIcon}
          label={t("shell.logs.copy")}
          disabled={visible().length === 0}
          onPress={copy}
        />
      </PageHeader>

      <View class="px-2.5 pb-2 pt-2.5">
        <Input
          testID="logs-search"
          value={query()}
          onChange={({ value }) => query.set(value)}
          placeholder={t("shell.logs.search")}
          autoCorrect={false}
          class="h-8 rounded-lg border border-foreground/23 bg-card px-2.5 text-sm text-card-foreground placeholder:text-muted-foreground focus:border-primary"
        />
      </View>

      <View class="flex-1 px-2.5 pb-2.5">
        <If
          when={visible().length > 0}
          else={
            <View class="flex-1 justify-center">
              <Empty
                text={
                  query().trim()
                    ? t("shared.statuses.empty")
                    : t("shell.core.logs.empty")
                }
                hint={query().trim() ? "" : t("shell.core.logs.hint")}
              />
            </View>
          }
        >
          <View class="flex-1" selectable>
            <List
              each={visible()}
              keyExtractor={(line, index) => `${index}:${line}`}
              estimatedItemSize={24}
              style={{ flex: 1 }}
            >
              {(line) => (
                <View class="border-b border-border py-1.5">
                  <Text class="font-mono text-xs text-card-foreground">{line()}</Text>
                </View>
              )}
            </List>
          </View>
        </If>
      </View>
    </View>
  );
}
