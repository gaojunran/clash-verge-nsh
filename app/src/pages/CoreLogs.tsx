// The core's own output, on the logs page (P3 `docs/p3-plan.md` §5): structured
// `coreLogs()` entries (time, level, msg, kind), filtered by exact level and
// category, with search, pause/follow, copy and local clear. The ring belongs to
// the core, so clearing hides what was already shown rather than deleting the file.
import { Clipboard, cleanup, List, signal, Text, View } from "nsh";
import { Input, Select, type SelectItem } from "nsh/base";
import { t } from "nsh/i18n";
import { Native } from "clash-verge-native";
import clearIcon from "../../assets/icons/ui/clear.svg";
import copyIcon from "../../assets/icons/ui/copy.svg";
import dropdown from "../../assets/icons/ui/dropdown.svg";
import pauseIcon from "../../assets/icons/ui/pause.svg";
import playIcon from "../../assets/icons/ui/play.svg";
import { Chip, type ChipTone } from "../components/Chip";
import { Empty } from "../components/Empty";
import { Icon } from "../components/Icon";
import { IconButton } from "../components/IconButton";
import { PageContent } from "../components/PageContent";
import { PageHeader } from "../components/PageHeader";

interface LogEntry {
  time: string;
  level: string;
  msg: string;
  kind: string;
}

// The reader tasks fill the ring as the core writes, so a still-open page goes stale.
const POLL = 500;
const MAX_LINES = 1000;
const LEVELS = ["all", "debug", "info", "warning", "error", "silent"] as const;
const KINDS = ["all", "connection", "proxy", "rule", "dns", "core", "other"] as const;

type LevelFilter = (typeof LEVELS)[number];
type KindFilter = (typeof KINDS)[number];

const keyOf = (entry: LogEntry) =>
  `${entry.time}\u0000${entry.level}\u0000${entry.kind}\u0000${entry.msg}`;

/** What the ring gained over the last read, even once it started dropping old lines. */
function appended(previous: LogEntry[], next: LogEntry[]): LogEntry[] {
  const max = Math.min(previous.length, next.length);
  for (let k = max; k > 0; k--) {
    let matches = true;
    for (let i = 0; i < k; i++) {
      if (keyOf(previous[previous.length - k + i]) !== keyOf(next[i])) {
        matches = false;
        break;
      }
    }
    if (matches) return next.slice(k);
  }
  return next;
}

function formatTime(time: string): string {
  if (!time) return "—";
  const ms = Date.parse(time);
  if (!Number.isFinite(ms)) return time;
  const date = new Date(ms);
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`;
}

function levelTone(level: string): ChipTone {
  if (level === "info") return "primary";
  if (level === "warning") return "warning";
  if (level === "error" || level === "fatal") return "error";
  return "neutral";
}

function levelLabel(level: string): string {
  return level === "unknown" ? t("shell.logs.levels.unknown") : level.toUpperCase();
}

function FilterSelect(props: {
  testID: string;
  label: string;
  items: SelectItem[];
  value: string;
  display: string;
  onChange: (value: string) => void;
}) {
  return (
    <Select
      testID={props.testID}
      accessibilityLabel={props.label}
      items={props.items}
      value={props.value}
      onChange={(event) => event.value !== null && props.onChange(event.value)}
      popupClass="max-h-[320px] rounded-lg bg-popover py-1 shadow-lg"
      itemClass="px-3 py-1.5 text-sm text-popover-foreground focus:bg-foreground/6 selected:bg-primary/12"
      trigger={
        <View class="h-8 w-[148px] flex-row items-center rounded-lg border border-foreground/23 bg-card pl-2.5 pr-1.5 hover:border-foreground focus-visible:border-2 focus-visible:border-primary">
          <Text class="flex-1 text-sm text-card-foreground" style={{ numberOfLines: 1 }}>
            {props.display}
          </Text>
          <Icon src={dropdown} size={16} class="ml-1.5 tint-muted-foreground" />
        </View>
      }
    />
  );
}

export function CoreLogs() {
  const initial = Native.coreLogs();
  const lines = signal<LogEntry[]>(initial);
  const raw = signal<LogEntry[]>(initial);
  const cleared = signal(false);
  const paused = signal(false);
  const query = signal("");
  const level = signal<LevelFilter>("all");
  const kind = signal<KindFilter>("all");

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
    const chosenLevel = level();
    const chosenKind = kind();
    return lines().filter((entry) => {
      if (chosenLevel !== "all" && entry.level !== chosenLevel) return false;
      if (chosenKind !== "all" && entry.kind !== chosenKind) return false;
      if (!search) return true;
      return [entry.msg, entry.time, entry.level, entry.kind].some((field) =>
        String(field ?? "").toLowerCase().includes(search),
      );
    });
  };

  const filtering = () => query().trim() !== "" || level() !== "all" || kind() !== "all";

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
    const text = visible()
      .map((entry) => `${entry.time} [${entry.level.toUpperCase()}] ${entry.msg}`)
      .join("\n");
    if (!text) return;
    Clipboard.writeText(text).catch((error) => console.warn(`copying logs failed: ${error}`));
  };

  const levelItems = (): SelectItem[] =>
    LEVELS.map((value) => ({ value, title: t(`shell.logs.levels.${value}`) }));
  const kindItems = (): SelectItem[] =>
    KINDS.map((value) => ({ value, title: t(`shell.logs.kinds.${value}`) }));

  return (
    <View testID="logs-page" class="flex-1 min-h-0">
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

      <PageContent>
      <View class="flex-row flex-wrap items-center gap-2">
        <FilterSelect
          testID="logs-level"
          label={t("shell.logs.filter.level")}
          items={levelItems()}
          value={level()}
          display={t(`shell.logs.levels.${level()}`)}
          onChange={(value) => {
            if ((LEVELS as readonly string[]).includes(value)) level.set(value as LevelFilter);
          }}
        />
        <FilterSelect
          testID="logs-kind"
          label={t("shell.logs.filter.kind")}
          items={kindItems()}
          value={kind()}
          display={t(`shell.logs.kinds.${kind()}`)}
          onChange={(value) => {
            if ((KINDS as readonly string[]).includes(value)) kind.set(value as KindFilter);
          }}
        />
        <Input
          testID="logs-search"
          value={query()}
          onChange={({ value }) => query.set(value)}
          placeholder={t("shell.logs.search")}
          autoCorrect={false}
          class="h-8 min-w-[160px] flex-1 rounded-lg border border-foreground/23 bg-card px-2.5 text-sm text-card-foreground placeholder:text-muted-foreground focus:border-primary"
        />
      </View>

      <View class="min-h-0 flex-1">
        <If
          when={visible().length > 0}
          else={
            <View class="flex-1 justify-center">
              <Empty
                text={
                  filtering()
                    ? t("shared.statuses.empty")
                    : t("shell.core.logs.empty")
                }
                hint={filtering() ? "" : t("shell.core.logs.hint")}
              />
            </View>
          }
        >
          <View class="min-h-0 flex-1" selectable>
            <List
              each={visible()}
              keyExtractor={(entry, index) => `${index}:${keyOf(entry)}`}
              estimatedItemSize={48}
              style={{ flex: 1 }}
            >
              {(entry) => (
                <View class="flex-row items-start gap-2 border-b border-border py-2">
                  <Text class="w-[116px] shrink-0 font-mono text-xs leading-6 text-muted-foreground">
                    {formatTime(entry().time)}
                  </Text>
                  <View class="w-[84px] shrink-0 items-start">
                    <Chip label={levelLabel(entry().level)} tone={levelTone(entry().level)} soft />
                  </View>
                  <Text class="min-w-0 flex-1 font-mono text-xs leading-6 text-card-foreground">
                    {entry().msg}
                  </Text>
                </View>
              )}
            </List>
          </View>
        </If>
      </View>
      </PageContent>
    </View>
  );
}
