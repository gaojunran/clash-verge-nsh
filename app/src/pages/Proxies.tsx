// The proxies page at design batch 2b (`docs/design-spec.md` §4.2): the groups the
// running config declares as collapsible sticky headers over a virtualized list,
// each member a 40-point row with its delay colored by threshold, and the mode
// switch in the page header. A toolbar filters groups and nodes by name, sorts
// members and reveals hidden groups; GLOBAL is flat in global mode and follows
// the same search and sort. Hidden groups and nodes stay out of the list unless
// asked for; group icons follow upstream's `enable_group_icon` rules.
import { cleanup, effect, Image, List, signal, Text, View } from "nsh";
import { Button, Input, Select, Switch, type SelectItem } from "nsh/base";
import { t, type TranslationKey } from "nsh/i18n";
import { Native } from "clash-verge-native";
import checkCircle from "../../assets/icons/ui/check-circle.svg";
import chevron from "../../assets/icons/ui/chevron.svg";
import delayTest from "../../assets/icons/ui/delay-test.svg";
import dropdown from "../../assets/icons/ui/dropdown.svg";
import { Chip } from "../components/Chip";
import { Empty } from "../components/Empty";
import { ErrorState } from "../components/ErrorState";
import { Icon } from "../components/Icon";
import { IconButton } from "../components/IconButton";
import { PageHeader } from "../components/PageHeader";
import { TypeBadge } from "../components/TypeBadge";
import {
  delayOf,
  delayTone,
  formatDelay,
  type ProxyGroup,
  type ProxyView,
} from "../proxy-view";

/** The three modes mihomo runs in, in the header's order. */
const MODES = [
  { mode: "rule", label: "proxies.page.modes.rule" },
  { mode: "global", label: "proxies.page.modes.global" },
  { mode: "direct", label: "proxies.page.modes.direct" },
] as const satisfies readonly { mode: string; label: TranslationKey }[];

type SortMode = "default" | "delay" | "name";

const SORTS = [
  { mode: "default", label: "proxies.page.tooltips.sortDefault" },
  { mode: "delay", label: "proxies.page.tooltips.sortDelay" },
  { mode: "name", label: "proxies.page.tooltips.sortName" },
] as const satisfies readonly { mode: SortMode; label: TranslationKey }[];

/** Upstream's `DEFAULT_DELAY_TIMEOUT`, used to rank timeout values when sorting. */
const DELAY_TIMEOUT = 10000;

const DELAY_CLASS = {
  neutral: "text-muted-foreground",
  success: "text-success",
  primary: "text-primary",
  warning: "text-warning",
  error: "text-destructive",
} as const;

/** One visible member of a group: what a press selects, and where it is measured. */
interface MemberRow {
  name: string;
  delay: number;
  current: boolean;
  selectable: boolean;
  provider: string;
  proxyName: string;
}

interface HeaderItem {
  kind: "header";
  key: string;
  group: ProxyGroup;
  open: boolean;
  rows: MemberRow[];
}

interface NodeItem {
  kind: "node";
  key: string;
  group: string;
  row: MemberRow;
}

type ListItem = HeaderItem | NodeItem;

/** `verge.yaml`'s `enable_group_icon`, defaulting to true as upstream does. */
function groupIconsEnabled(): boolean {
  try {
    const verge = JSON.parse(Native.verge()) as { enable_group_icon?: unknown };
    return verge.enable_group_icon !== false;
  } catch {
    return true;
  }
}

/**
 * The image URL for a group icon: http(s) and data URLs pass through, raw
 * `<svg` text becomes a data URL, and anything else is not drawn (upstream's
 * `proxy-render.tsx:77-96`).
 */
function groupIconSrc(icon: string | undefined): string {
  const raw = icon ?? "";
  const trimmed = raw.trim();
  if (!trimmed) return "";
  if (trimmed.startsWith("http") || trimmed.startsWith("data")) return raw;
  if (trimmed.startsWith("<svg")) {
    return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(raw)}`;
  }
  return "";
}

/** Upstream's `delayRankMap`: measured first, then timeout, error, testing, untested. */
function delayRank(delay: number): number {
  if (!Number.isFinite(delay)) return 4;
  if (delay === -2) return 3;
  if (delay < 0) return 4;
  if (delay > 1e5) return 2;
  if (delay === 0 || delay >= DELAY_TIMEOUT) return 1;
  return 0;
}

function compareDelay(a: number, b: number): number {
  const rank = delayRank(a) - delayRank(b);
  if (rank !== 0) return rank;
  return delayRank(a) === 0 ? a - b : 0;
}

function sortRows(rows: MemberRow[], mode: SortMode): MemberRow[] {
  if (mode === "default") return rows;
  const sorted = rows.slice();
  if (mode === "name") {
    sorted.sort((a, b) => a.name.localeCompare(b.name));
  } else {
    sorted.sort((a, b) => compareDelay(a.delay, b.delay));
  }
  return sorted;
}

/** The members of `group` the list draws: hidden nodes and hidden nested groups drop out. */
function visibleRows(view: ProxyView, group: ProxyGroup): MemberRow[] {
  const groupByName = (name: string) =>
    view.groups.find((candidate) => candidate.name === name) ??
    (view.global?.name === name ? view.global : null);
  return group.members.flatMap((member): MemberRow[] => {
    if (member.kind === "node") {
      const record = view.records[member.recordId];
      if (record?.hidden) return [];
      return [{
        name: member.name,
        delay: delayOf(record),
        current: group.now === member.name,
        selectable: true,
        provider: record?.source.kind === "provider" ? record.source.providerName : "",
        proxyName: record?.source.proxyName ?? member.name,
      }];
    }
    if (member.kind === "group") {
      const nested = groupByName(member.name);
      if (nested?.hidden) return [];
      return [{
        name: member.name,
        delay: nested?.history.at(-1)?.delay ?? -1,
        current: group.now === member.name,
        selectable: true,
        provider: "",
        proxyName: member.name,
      }];
    }
    return [{
      name: member.name,
      delay: -1,
      current: group.now === member.name,
      selectable: false,
      provider: "",
      proxyName: member.name,
    }];
  });
}

/** Filters a group's rows by its name: a group-name match keeps every row. */
function filterGroupRows(
  rows: MemberRow[],
  groupName: string,
  needle: string,
): { include: boolean; rows: MemberRow[] } {
  if (!needle || groupName.toLowerCase().includes(needle)) {
    return { include: true, rows };
  }
  const matched = rows.filter((row) => row.name.toLowerCase().includes(needle));
  return { include: matched.length > 0, rows: matched };
}

function ModeSwitch(props: {
  mode: string;
  busy: boolean;
  onSwitch: (mode: string) => void;
}) {
  return (
    <View class="flex-row overflow-hidden rounded-lg border border-foreground/23">
      <Each of={MODES}>
        {(entry, index) => (
          <Button
            testID={`proxies-mode-${entry().mode}`}
            accessibilityLabel={t(entry().label)}
            selected={props.mode === entry().mode}
            disabled={props.busy}
            onPress={() => props.onSwitch(entry().mode)}
            class="h-8 items-center justify-center px-3 disabled:opacity-50"
            classList={{
              "border-l border-foreground/23": index() > 0,
              "bg-primary": props.mode === entry().mode,
              "hover:bg-foreground/6": props.mode !== entry().mode,
            }}
          >
            <Text
              class="text-[13px] font-medium"
              classList={{
                "text-primary-foreground": props.mode === entry().mode,
                "text-foreground": props.mode !== entry().mode,
              }}
            >
              {t(entry().label)}
            </Text>
          </Button>
        )}
      </Each>
    </View>
  );
}

function SortSelect(props: { value: SortMode; onChange: (mode: SortMode) => void }) {
  const items = (): SelectItem[] =>
    SORTS.map((entry) => ({ value: entry.mode, title: t(entry.label) }));
  const display = () =>
    t(SORTS.find((entry) => entry.mode === props.value)?.label ?? SORTS[0].label);
  return (
    <Select
      testID="proxies-sort"
      accessibilityLabel={t("shell.proxies.sort")}
      items={items()}
      value={props.value}
      onChange={(event) => {
        const next = SORTS.find((entry) => entry.mode === event.value)?.mode;
        if (next) props.onChange(next);
      }}
      popupClass="max-h-[320px] rounded-lg bg-popover py-1 shadow-lg"
      itemClass="px-3 py-1.5 text-sm text-popover-foreground focus:bg-foreground/6 selected:bg-primary/12"
      trigger={
        <View class="h-8 w-[144px] flex-row items-center rounded-lg border border-foreground/23 bg-card pl-2.5 pr-1.5 hover:border-foreground focus-visible:border-2 focus-visible:border-primary">
          <Text class="flex-1 text-sm text-card-foreground" style={{ numberOfLines: 1 }}>
            {display()}
          </Text>
          <Icon src={dropdown} size={16} class="ml-1.5 tint-muted-foreground" />
        </View>
      }
    />
  );
}

function GroupHeaderRow(props: {
  item: () => ListItem;
  busy: boolean;
  groupIcons: boolean;
  onToggle: (name: string) => void;
  onMeasure: (group: ProxyGroup) => void;
}) {
  const header = () => props.item() as HeaderItem;
  const icon = () => (props.groupIcons ? groupIconSrc(header().group.icon) : "");
  return (
    <View class="bg-background pb-2">
      <View
        testID={`group-${header().group.name}`}
        accessibilityLabel={header().group.name}
        onPress={() => props.onToggle(header().group.name)}
        class="flex-row items-center gap-2 rounded-lg bg-card px-2 py-2"
      >
        <If when={icon() !== ""}>
          <Image
            testID={`group-icon-${header().group.name}`}
            src={icon()}
            style={{ width: 32, height: 32, marginRight: 12, borderRadius: 6, objectFit: "cover" }}
          />
        </If>
        <View class="min-w-0 flex-1 gap-0.5">
          <Text class="text-base font-bold text-card-foreground" style={{ numberOfLines: 1 }}>
            {header().group.name}
          </Text>
          <View class="flex-row items-center gap-2">
            <TypeBadge label={header().group.type} />
            <Text
              class="flex-1 text-[13px] text-muted-foreground"
              style={{ numberOfLines: 1 }}
            >
              {header().group.now ?? ""}
            </Text>
          </View>
        </View>
        <Chip label={String(header().rows.length)} tone="primary" soft />
        <Button
          testID={`delay-${header().group.name}`}
          accessibilityLabel={t("shell.proxies.testAll")}
          disabled={props.busy}
          onPress={() => props.onMeasure(header().group)}
          class="h-7 flex-row items-center gap-1 rounded-lg border border-foreground/23 px-2 hover:bg-foreground/6 disabled:opacity-40"
        >
          <Icon src={delayTest} size={16} class="tint-foreground" />
          <Text class="text-xs text-foreground">{t("shell.proxies.testAll")}</Text>
        </Button>
        <View
          class="transition-transform duration-200"
          classList={{ "rotate-180": header().open }}
        >
          <Icon src={chevron} size={20} class="tint-muted-foreground" />
        </View>
      </View>
    </View>
  );
}

function NodeRow(props: {
  item: () => ListItem;
  busy: boolean;
  onSelect: (group: string, node: string) => void;
  onMeasure: (row: MemberRow) => void;
}) {
  const node = () => props.item() as NodeItem;
  const row = () => node().row;
  const delayClass = () => DELAY_CLASS[delayTone(row().delay)];
  return (
    <View
      testID={`member-${node().group}-${row().name}`}
      onPress={() => {
        if (!props.busy && row().selectable) props.onSelect(node().group, row().name);
      }}
      class="group mb-2 h-10 flex-row items-center gap-2 rounded-lg pr-2"
      classList={{
        "-ml-[3px] border-l-[3px] border-primary bg-primary/15 pl-[11px] dark:bg-primary/35": row().current,
        "bg-card pl-2 dark:bg-[#24252F]": !row().current,
        "hover:bg-muted active:bg-accent": !row().current && row().selectable,
        "opacity-50": !row().selectable,
      }}
    >
      <Text
        class="flex-1 text-sm"
        classList={{
          "font-medium text-primary": row().current,
          "text-card-foreground": !row().current,
        }}
        style={{ numberOfLines: 1 }}
      >
        {row().name}
      </Text>
      <If when={row().selectable} else={
        <Text
          testID={`node-delay-${node().group}-${row().name}`}
          class="text-xs text-muted-foreground"
        >
          {formatDelay(row().delay)}
        </Text>
      }>
        <Text
          testID={`node-delay-${node().group}-${row().name}`}
          class={`text-xs group-hover:hidden ${delayClass()}`}
        >
          {formatDelay(row().delay)}
        </Text>
        <View
          class="hidden h-6 items-center rounded px-1.5 hover:bg-primary/15 group-hover:flex"
          onPress={() => {
            if (!props.busy) props.onMeasure(row());
          }}
        >
          <Text class="text-xs text-primary">{t("shared.actions.check")}</Text>
        </View>
      </If>
      <If when={row().current}>
        <Icon src={checkCircle} size={16} class="shrink-0 tint-primary" />
      </If>
    </View>
  );
}

export function ProxiesPage() {
  const view = signal<ProxyView | null>(null);
  const mode = signal("");
  const failure = signal("");
  const busy = signal(false);
  const query = signal("");
  const sort = signal<SortMode>("default");
  const showHidden = signal(false);
  // All groups start folded (upstream's `use-head-state.ts:28` `open: false`).
  const expanded = signal<string[]>([]);
  const groupIcons = groupIconsEnabled();

  let last = "";
  const load = async () => {
    try {
      const [raw, settings] = await Promise.all([
        Native.proxyView(),
        Native.mihomoConfigs(),
      ]);
      mode.set(settings.mode);
      // A poll that found the same list changes nothing: rewriting it would rebuild
      // every row and lose what a press had scrolled to.
      if (raw !== last) {
        last = raw;
        view.set(JSON.parse(raw) as ProxyView);
      }
      failure.set("");
    } catch (error) {
      failure.set(error instanceof Error ? error.message : String(error));
    }
  };
  effect(() => void load());

  // A delay changes without anyone pressing anything — a url-test group picks again, a
  // health check runs — so the list follows the core rather than the last read.
  const tick = setInterval(() => void load(), 2000);
  cleanup(() => clearInterval(tick));

  const switchMode = async (next: string) => {
    busy.set(true);
    try {
      await Native.mihomoPatchConfig(JSON.stringify({ mode: next }));
      await load();
    } catch (error) {
      failure.set(error instanceof Error ? error.message : String(error));
    } finally {
      busy.set(false);
    }
  };

  const choose = async (group: string, member: string) => {
    busy.set(true);
    try {
      await Native.mihomoSelect(group, member);
      last = "";
      await load();
    } catch (error) {
      failure.set(error instanceof Error ? error.message : String(error));
    } finally {
      busy.set(false);
    }
  };

  const measureNode = async (row: MemberRow) => {
    busy.set(true);
    try {
      await Native.mihomoDelay(row.proxyName, row.provider);
      last = "";
      await load();
    } catch (error) {
      failure.set(error instanceof Error ? error.message : String(error));
    } finally {
      busy.set(false);
    }
  };

  const measureGroup = async (group: ProxyGroup) => {
    busy.set(true);
    try {
      await Native.delayNodes(group.name);
      last = "";
      await load();
    } catch (error) {
      failure.set(error instanceof Error ? error.message : String(error));
    } finally {
      busy.set(false);
    }
  };

  const toggle = (name: string) => {
    expanded.update((list) =>
      list.includes(name) ? list.filter((entry) => entry !== name) : [...list, name],
    );
  };

  const listItems = (): ListItem[] => {
    const drawn = view();
    if (!drawn || mode() === "direct") return [];
    const needle = query().trim().toLowerCase();
    const order = sort();
    const open = new Set(expanded());
    const items: ListItem[] = [];
    const appendGroup = (group: ProxyGroup) => {
      const filtered = filterGroupRows(visibleRows(drawn, group), group.name, needle);
      if (!filtered.include) return;
      const rows = sortRows(filtered.rows, order);
      // A search opens matching groups so node hits are visible without a press.
      const isOpen = needle !== "" || open.has(group.name);
      items.push({ kind: "header", key: `header:${group.name}`, group, open: isOpen, rows });
      if (!isOpen) return;
      rows.forEach((row, index) =>
        items.push({
          kind: "node",
          key: `node:${group.name}:${index}:${row.name}`,
          group: group.name,
          row,
        }),
      );
    };

    if (mode() === "global") {
      const global = drawn.global;
      if (!global || (global.hidden && !showHidden())) return [];
      const flat = filterGroupRows(visibleRows(drawn, global), global.name, needle);
      // GLOBAL is flat in global mode (upstream `use-render-list.ts:271`): all its
      // members directly, with no collapsible header.
      sortRows(flat.rows, order).forEach((row, index) =>
        items.push({
          kind: "node",
          key: `node:${global.name}:${index}:${row.name}`,
          group: global.name,
          row,
        }),
      );
      const current = global.now
        ? drawn.groups.find(
            (group) => group.name === global.now && (!group.hidden || showHidden()),
          )
        : undefined;
      if (current) appendGroup(current);
      return items;
    }

    for (const group of drawn.groups) {
      if (!group.hidden || showHidden()) appendGroup(group);
    }
    return items;
  };

  const headerIndices = () =>
    listItems().flatMap((item, index) => (item.kind === "header" ? [index] : []));

  return (
    <View class="flex-1">
      <PageHeader title={t("layout.components.navigation.tabs.proxies")}>
        <ModeSwitch mode={mode()} busy={busy()} onSwitch={(next) => void switchMode(next)} />
      </PageHeader>

      <If when={failure() === "" && mode() !== "direct"}>
        <View class="flex-row flex-wrap items-center gap-2 px-2.5 pb-2 pt-2.5">
          <Input
            testID="proxies-search"
            value={query()}
            onChange={({ value }) => query.set(value)}
            placeholder={t("shell.proxies.search")}
            autoCorrect={false}
            class="h-8 min-w-[160px] flex-1 rounded-lg border border-foreground/23 bg-card px-2.5 text-sm text-card-foreground placeholder:text-muted-foreground focus:border-primary"
          />
          <SortSelect value={sort()} onChange={(next) => sort.set(next)} />
          <View class="flex-row items-center gap-1.5">
            <Text class="text-sm text-card-foreground">{t("shell.proxies.showHidden")}</Text>
            <Switch
              testID="proxies-show-hidden"
              accessibilityLabel={t("shell.proxies.showHidden")}
              checked={showHidden()}
              onChange={(event) => showHidden.set(event.checked)}
              trackClass="w-9 rounded-full bg-foreground/20 p-0.5 transition-colors checked:bg-primary"
              thumbClass="size-4 rounded-full bg-white transition-transform checked:translate-x-4"
            />
          </View>
        </View>
      </If>

      <If when={failure() !== ""}>
        <View class="px-2.5 pt-2.5">
          <ErrorState
            title={t("proxies.page.empty.coreUnavailable.title")}
            message={failure()}
            onRetry={() => void load()}
          />
        </View>
      </If>

      <If when={failure() === "" && mode() === "direct"}>
        <View class="flex-1 justify-center px-2.5 py-2.5">
          <Empty text={t("proxies.page.messages.directMode")} />
        </View>
      </If>

      <If when={failure() === "" && mode() !== "direct"}>
        <View class="flex-1 px-2.5 pb-2.5">
          <List
            each={listItems()}
            keyExtractor={(item) => item.key}
            stickyHeaderIndices={headerIndices()}
            estimatedItemSize={64}
            style={{ flex: 1 }}
            empty={
              <Empty
                text={
                  query().trim()
                    ? t("shell.proxies.noMatch")
                    : t("proxies.page.empty.noProxies")
                }
              />
            }
          >
            {(item) => (
              <If
                when={item().kind === "header"}
                else={
                  <NodeRow
                    item={item}
                    busy={busy()}
                    onSelect={(group, node) => void choose(group, node)}
                    onMeasure={(row) => void measureNode(row)}
                  />
                }
              >
                <GroupHeaderRow
                  item={item}
                  busy={busy()}
                  groupIcons={groupIcons}
                  onToggle={toggle}
                  onMeasure={(group) => void measureGroup(group)}
                />
              </If>
            )}
          </List>
        </View>
      </If>
    </View>
  );
}
