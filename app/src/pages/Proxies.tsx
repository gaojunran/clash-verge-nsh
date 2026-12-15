// The proxies page at design batch 2b (`docs/design-spec.md` §4.2): the groups the
// running config declares as collapsible sticky headers over a virtualized list,
// each member a 40-point row with its delay colored by threshold, and the mode
// switch in the page header. A toolbar filters groups and nodes by name, sorts
// members and reveals hidden groups; GLOBAL is flat in global mode and follows
// the same search and sort. Hidden groups and nodes stay out of the list unless
// asked for; group icons follow upstream's `enable_group_icon` rules.
import { cleanup, computed, effect, Image, List, signal, Storage, Text, View } from "nsh";
import { Button, Dialog, Input, Select, Switch, type SelectItem } from "nsh/base";
import { t, type TranslationKey } from "nsh/i18n";
import { Native } from "clash-verge-native";
import { perfMark, perfMode } from "../perf";
import checkCircle from "../../assets/icons/ui/check-circle.svg";
import chevron from "../../assets/icons/ui/chevron.svg";
import clear from "../../assets/icons/ui/clear.svg";
import close from "../../assets/icons/ui/close.svg";
import delayTest from "../../assets/icons/ui/delay-test.svg";
import dropdown from "../../assets/icons/ui/dropdown.svg";
import link from "../../assets/icons/ui/link.svg";
import { Chip } from "../components/Chip";
import { Empty } from "../components/Empty";
import { ErrorState } from "../components/ErrorState";
import { Icon } from "../components/Icon";
import { IconButton } from "../components/IconButton";
import { PageHeader } from "../components/PageHeader";
import { ProviderButton } from "../components/ProviderDialog";
import { TypeBadge } from "../components/TypeBadge";
import {
  CHAIN_EXIT_KEY,
  CHAIN_GROUP_KEY,
  CHAIN_ITEMS_KEY,
  CHAIN_MODE_KEY,
  parseChainItems,
  rebindChain,
  type ProxyChainItem,
  type ResolvedChainItem,
} from "../proxy-chain";
import { coreStartVersion } from "../core-start";
import {
  delayOf,
  delayTone,
  formatDelay,
  type ProxyGroup,
  type ProxyRecord,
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
  recordId: string;
  type: string;
  sourceKind: "core" | "provider" | "group" | "unresolved";
}

/** Built-in proxies and groups have no `proxies` entry a `dialer-proxy` could attach to. */
const BUILTIN_PROXIES = new Set(["DIRECT", "REJECT", "PASS", "PASS-RULE", "COMPATIBLE", "GLOBAL"]);

function isChainableRow(row: MemberRow): boolean {
  return (
    row.selectable &&
    row.sourceKind === "core" &&
    row.recordId !== "" &&
    !BUILTIN_PROXIES.has(row.name)
  );
}

function rowFromRecord(record: ProxyRecord, current: boolean): MemberRow {
  return {
    name: record.name,
    delay: delayOf(record),
    current,
    selectable: true,
    provider: record.source.kind === "provider" ? record.source.providerName : "",
    proxyName: record.source.proxyName,
    recordId: record.recordId,
    type: record.type,
    sourceKind: record.source.kind,
  };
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
        recordId: member.recordId,
        type: record?.type ?? "",
        sourceKind: record?.source.kind ?? "unresolved",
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
        recordId: "",
        type: "Group",
        sourceKind: "group",
      }];
    }
    return [{
      name: member.name,
      delay: -1,
      current: group.now === member.name,
      selectable: false,
      provider: "",
      proxyName: member.name,
      recordId: "",
      type: "",
      sourceKind: "unresolved",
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
  chainMode?: boolean;
  chainIndex?: number;
  chainLength?: number;
  onToggleChain?: (row: MemberRow) => void;
}) {
  const node = () => props.item() as NodeItem;
  const row = () => node().row;
  const delayClass = () => DELAY_CLASS[delayTone(row().delay)];
  const inChain = () => props.chainMode === true && (props.chainIndex ?? -1) >= 0;
  const chainLabel = () => {
    const index = props.chainIndex ?? -1;
    const length = props.chainLength ?? 0;
    if (index < 0) return "";
    if (length > 1 && index === 0) return t("proxies.page.chain.entryNode");
    if (length > 1 && index === length - 1) return t("proxies.page.chain.exitNode");
    return String(index + 1);
  };
  const highlighted = () => (props.chainMode ? inChain() : row().current);
  return (
    <View
      testID={`member-${node().group}-${row().name}`}
      onPress={() => {
        if (props.chainMode) {
          if (!props.busy && isChainableRow(row())) props.onToggleChain?.(row());
        } else if (!props.busy && row().selectable) {
          props.onSelect(node().group, row().name);
        }
      }}
      class="group mb-2 h-10 flex-row items-center gap-2 rounded-lg pr-2"
      classList={{
        "-ml-[3px] border-l-[3px] border-primary bg-primary/15 pl-[11px] dark:bg-primary/35": highlighted(),
        "bg-card pl-2 dark:bg-[#24252F]": !highlighted(),
        "hover:bg-muted active:bg-accent": !highlighted() && row().selectable,
        "opacity-50": !row().selectable || (props.chainMode === true && !isChainableRow(row())),
      }}
    >
      <Text
        class="flex-1 text-sm"
        classList={{
          "font-medium text-primary": highlighted(),
          "text-card-foreground": !highlighted(),
        }}
        style={{ numberOfLines: 1 }}
      >
        {row().name}
      </Text>
      <If when={row().selectable && props.chainMode !== true} else={
        <Text
          testID={`node-delay-${node().group}-${row().name}`}
          class={`text-xs ${delayClass()}`}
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
      <If when={props.chainMode === true}>
        <If when={inChain()}>
          <Chip label={chainLabel()} tone="primary" soft />
        </If>
      </If>
      <If when={props.chainMode !== true && row().current}>
        <Icon src={checkCircle} size={16} class="shrink-0 tint-primary" />
      </If>
    </View>
  );
}

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function ChainGroupSelect(props: {
  value: string;
  groups: ProxyGroup[];
  onChange: (name: string) => void;
}) {
  const items = () =>
    props.groups.map((group) => ({ value: group.name, title: `${group.name} (${group.type})` }));
  const display = () => {
    const group = props.groups.find((entry) => entry.name === props.value);
    return group ? `${group.name} (${group.type})` : "-";
  };
  return (
    <Select
      testID="proxies-chain-group"
      accessibilityLabel={t("proxies.page.rules.select")}
      items={items()}
      value={props.value}
      onChange={(event) => props.onChange(event.value ?? "")}
      popupClass="max-h-[320px] rounded-lg bg-popover py-1 shadow-lg"
      itemClass="px-3 py-1.5 text-sm text-popover-foreground focus:bg-foreground/6 selected:bg-primary/12"
      trigger={
        <View class="h-8 min-w-[140px] max-w-[220px] flex-row items-center rounded-lg border border-foreground/23 bg-card pl-2.5 pr-1.5 hover:border-foreground">
          <Text class="flex-1 text-sm text-card-foreground" style={{ numberOfLines: 1 }}>
            {display()}
          </Text>
          <Icon src={dropdown} size={16} class="ml-1.5 tint-muted-foreground" />
        </View>
      }
    />
  );
}

function ChainPanel(props: {
  items: ResolvedChainItem[];
  connected: boolean;
  busy: boolean;
  connectDisabled: boolean;
  error: string;
  onRemove: (index: number) => void;
  onClear: () => void;
  onConnect: () => void;
  onExit: () => void;
}) {
  const roleLabel = (index: number) => {
    if (props.items.length > 1 && index === 0) return t("proxies.page.chain.entryNode");
    if (props.items.length > 1 && index === props.items.length - 1) {
      return t("proxies.page.chain.exitNode");
    }
    return String(index + 1);
  };
  const roleTone = (index: number): "success" | "warning" | "primary" => {
    if (props.items.length > 1 && index === 0) return "success";
    if (props.items.length > 1 && index === props.items.length - 1) return "warning";
    return "primary";
  };
  const connectLabel = () =>
    props.busy
      ? t("proxies.page.actions.connecting")
      : props.connected
        ? t("proxies.page.actions.disconnect")
        : t("proxies.page.actions.connect");
  return (
    <View testID="proxies-chain-panel" class="w-[340px] shrink-0 gap-3 rounded-2xl bg-card p-4">
      <View class="flex-row items-center justify-between gap-2">
        <Text class="text-base font-bold text-card-foreground">
          {t("proxies.page.chain.header")}
        </Text>
        <View class="flex-row items-center gap-1.5">
          <If when={props.items.length > 0}>
            <IconButton
              testID="proxies-chain-clear"
              icon={clear}
              label={t("proxies.page.actions.clearChainConfig")}
              size="small"
              disabled={props.busy}
              onPress={props.onClear}
            />
          </If>
          <Button
            testID="proxies-chain-connect"
            disabled={props.busy || props.connectDisabled}
            onPress={props.onConnect}
            class="h-7 flex-row items-center gap-1 rounded-lg px-2.5 disabled:opacity-40"
            classList={{
              "bg-destructive hover:bg-destructive/90": props.connected,
              "bg-success hover:bg-success/90": !props.connected,
            }}
          >
            <If when={!props.connected}>
              <Icon src={link} size={14} class="tint-white" />
            </If>
            <Text class="text-xs font-medium text-white">{connectLabel()}</Text>
          </Button>
        </View>
      </View>

      <View
        class="rounded-lg border p-2"
        classList={{
          "border-warning/30 bg-warning/10": props.items.length === 1,
          "border-primary/25 bg-primary/10": props.items.length !== 1,
        }}
      >
        <Text class="text-xs text-foreground">
          {props.items.length === 1
            ? t("proxies.page.chain.minimumNodesHint")
            : t("proxies.page.chain.instruction")}
        </Text>
      </View>

      <If when={props.error !== ""}>
        <Text testID="proxies-chain-error" class="text-xs text-destructive" style={{ numberOfLines: 4 }}>
          {props.error}
        </Text>
      </If>

      <List
        each={props.items}
        keyExtractor={(item) => item.name}
        estimatedItemSize={44}
        class="min-h-0 flex-1"
        style={{ flex: 1 }}
        empty={
          <View class="flex-1 items-center justify-center gap-2 py-6">
            <Text class="text-center text-xs text-muted-foreground">
              {t("proxies.page.chain.empty")}
            </Text>
            <Button
              testID="proxies-chain-exit"
              disabled={props.busy}
              onPress={props.onExit}
              class="h-7 flex-row items-center rounded-lg border border-border px-2.5 hover:bg-foreground/4"
            >
              <Text class="text-xs text-card-foreground">{t("shared.actions.close")}</Text>
            </Button>
          </View>
        }
      >
        {(item, index) => (
          <View
            testID={`chain-item-${item().name}`}
            class="mb-2 flex-row items-center gap-2 rounded-lg border bg-background px-2 py-2"
            classList={{
              "border-success": props.items.length > 1 && index() === 0,
              "border-warning": props.items.length > 1 && index() === props.items.length - 1,
              "border-border": !(
                props.items.length > 1 &&
                (index() === 0 || index() === props.items.length - 1)
              ),
              "opacity-55": !item().resolved,
            }}
          >
            <Chip label={roleLabel(index())} tone={roleTone(index())} />
            <Text
              class="min-w-0 flex-1 text-sm font-medium text-card-foreground"
              style={{ numberOfLines: 1 }}
            >
              {item().name}
            </Text>
            <If when={item().type !== ""}>
              <TypeBadge label={item().type} />
            </If>
            <Text class="text-xs text-muted-foreground">{formatDelay(item().delay)}</Text>
            <IconButton
              testID={`chain-remove-${item().name}`}
              icon={close}
              label={t("shared.actions.delete")}
              size="small"
              disabled={props.busy}
              onPress={() => props.onRemove(index())}
            />
          </View>
        )}
      </List>
    </View>
  );
}

export function ProxiesPage() {
  const openedAt = performance.now();
  let firstFrameLogged = false;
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
  const chainMode = signal(false);
  const chainConfirm = signal(false);
  const chainItems = signal<ProxyChainItem[]>([]);
  const chainActive = signal(false);
  const chainGroup = signal("");
  const chainError = signal("");

  effect(() => {
    void (async () => {
      try {
        const [enabled, savedItems, savedGroup] = await Promise.all([
          Storage.getItem(CHAIN_MODE_KEY),
          Storage.getItem(CHAIN_ITEMS_KEY),
          Storage.getItem(CHAIN_GROUP_KEY),
        ]);
        const savedChain = Native.proxyChain();
        if (enabled === "true") chainMode.set(true);
        const items = parseChainItems(savedItems);
        if (items.length > 0) chainItems.set(items);
        if (savedGroup) chainGroup.set(savedGroup);
        const savedNames = items.map((item) => item.name);
        if (
          savedChain.length > 1 &&
          savedChain.length === savedNames.length &&
          savedChain.every((name, index) => name === savedNames[index])
        ) {
          chainActive.set(true);
        }
      } catch {
        // Storage is a convenience: a failure just starts with no saved chain.
      }
    })();
  });

  let last = "";
  const load = async () => {
    perfMark("proxies-load-start");
    try {
      const started = performance.now();
      const [raw, settings] = await Promise.all([
        Native.proxyView(),
        Native.mihomoConfigs(),
      ]);
      perfMark("proxies-load-fetched");
      const fetched = performance.now();
      mode.set(settings.mode);
      // A poll that found the same list changes nothing: rewriting it would rebuild
      // every row and lose what a press had scrolled to.
      if (raw !== last) {
        last = raw;
        const parsed = JSON.parse(raw) as ProxyView;
        const parseEnd = performance.now();
        view.set(parsed);
        if (!firstFrameLogged) {
          firstFrameLogged = true;
          const records = Object.keys(parsed.records).length;
          requestAnimationFrame((frameTime) =>
            console.info(
              `[perf] proxies first frame: ${records} records, ${raw.length} bytes, ` +
                `fetch ${(fetched - started).toFixed(1)} ms, parse ${(parseEnd - fetched).toFixed(1)} ms, ` +
                `${(frameTime - openedAt).toFixed(1)} ms after mount`,
            ),
          );
        }
      }
      failure.set("");
    } catch (error) {
      failure.set(error instanceof Error ? error.message : String(error));
    }
  };
  effect(() => {
    coreStartVersion();
    void load();
  });

  // A delay changes without anyone pressing anything — a url-test group picks again, a
  // health check runs — so the list follows the core rather than the last read, on
  // upstream's 15-second refetch cadence (`proxy-groups.tsx`).
  const tick = perfMode.includes("no-15s")
    ? 0
    : setInterval(() => {
        perfMark("proxies-15s-tick");
        void load();
      }, 15000);
  cleanup(() => {
    if (tick !== 0) clearInterval(tick);
  });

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

  const persistChain = (items: ProxyChainItem[]) => {
    if (items.length === 0) {
      void Storage.removeItem(CHAIN_ITEMS_KEY).catch(() => {});
      return;
    }
    const compact = items.map(({ name, recordId, type, delay, provider, proxyName }) => ({
      name,
      recordId,
      type,
      delay,
      provider,
      proxyName,
    }));
    void Storage.setItem(CHAIN_ITEMS_KEY, JSON.stringify(compact)).catch(() => {});
  };

  const clearChainKeys = () => {
    void Storage.removeItem(CHAIN_GROUP_KEY).catch(() => {});
    void Storage.removeItem(CHAIN_EXIT_KEY).catch(() => {});
  };

  const clearChainStorage = () => {
    clearChainKeys();
    persistChain([]);
  };

  const chainGroups = () => (view()?.groups ?? []).filter((group) => group.type === "Selector");

  const activeChainGroup = () => {
    const groups = chainGroups();
    const chosen = chainGroup();
    return groups.find((group) => group.name === chosen)?.name ?? groups[0]?.name ?? "";
  };

  const resolvedChain = computed(() => rebindChain(view(), chainItems()));

  const chainRows = (): MemberRow[] => {
    const drawn = view();
    if (!drawn || mode() === "direct") return [];
    if (mode() === "global") {
      const ids = drawn.standalone.length > 0 ? drawn.standalone : Object.keys(drawn.records);
      return ids
        .flatMap((id): MemberRow[] => {
          const record = drawn.records[id];
          if (!record || record.hidden) return [];
          return [rowFromRecord(record, drawn.global?.now === record.name)];
        })
        .filter(isChainableRow);
    }
    const group = drawn.groups.find((entry) => entry.name === activeChainGroup());
    if (!group) return [];
    return visibleRows(drawn, group).filter(isChainableRow);
  };

  const chainTargetGroup = () => (mode() === "global" ? "GLOBAL" : activeChainGroup());

  const chainListItems = (): NodeItem[] => {
    const group = chainTargetGroup() || "chain";
    return chainRows().map((row, index) => ({
      kind: "node",
      key: `chain:${group}:${index}:${row.name}`,
      group,
      row,
    }));
  };

  const chainIndexOf = (row: MemberRow) =>
    resolvedChain().findIndex(
      (item) =>
        item.resolved &&
        item.recordId === row.recordId &&
        item.name === row.name,
    );

  const cleanChain = (items: ResolvedChainItem[]): ProxyChainItem[] =>
    items.map(({ name, recordId, type, delay, provider, proxyName }) => ({
      name,
      recordId,
      type,
      delay,
      provider,
      proxyName,
    }));

  const toggleChainNode = (row: MemberRow) => {
    if (!isChainableRow(row)) return;
    const current = resolvedChain();
    const existing = current.findIndex(
      (item) => item.resolved && item.recordId === row.recordId && item.name === row.name,
    );
    const next =
      existing >= 0
        ? current.filter((_, index) => index !== existing)
        : [
            ...current,
            {
              name: row.name,
              recordId: row.recordId,
              type: row.type,
              delay: row.delay,
              provider: row.provider,
              proxyName: row.proxyName,
              resolved: true,
            },
          ];
    const cleaned = cleanChain(next);
    chainItems.set(cleaned);
    chainActive.set(false);
    chainError.set("");
    clearChainKeys();
    persistChain(cleaned);
  };

  const removeChainItem = (index: number) => {
    const next = resolvedChain().filter((_, at) => at !== index);
    const cleaned = cleanChain(next);
    chainItems.set(cleaned);
    chainActive.set(false);
    chainError.set("");
    clearChainKeys();
    persistChain(cleaned);
  };

  const applyChainMode = (enabled: boolean) => {
    chainMode.set(enabled);
    chainError.set("");
    if (!enabled) {
      chainItems.set([]);
      chainActive.set(false);
      chainGroup.set("");
      clearChainStorage();
    }
    void Storage.setItem(CHAIN_MODE_KEY, enabled ? "true" : "false").catch(() => {});
  };

  const toggleChainMode = async () => {
    if (busy()) return;
    if (!chainMode()) {
      chainConfirm.set(true);
      return;
    }
    busy.set(true);
    chainError.set("");
    try {
      await Native.updateProxyChain([]);
      applyChainMode(false);
    } catch (error) {
      chainError.set(`${t("shell.proxies.chain.clearFailed")}: ${errorMessage(error)}`);
    } finally {
      busy.set(false);
    }
  };

  const clearChain = async () => {
    if (busy()) return;
    busy.set(true);
    chainError.set("");
    try {
      await Native.updateProxyChain([]);
      chainItems.set([]);
      chainActive.set(false);
      clearChainStorage();
      last = "";
      await load();
    } catch (error) {
      chainError.set(`${t("shell.proxies.chain.clearFailed")}: ${errorMessage(error)}`);
    } finally {
      busy.set(false);
    }
  };

  const connectChain = async () => {
    if (busy()) return;
    const items = resolvedChain();
    const target = chainTargetGroup();
    busy.set(true);
    chainError.set("");
    try {
      if (chainActive()) {
        await Native.updateProxyChain([]);
        try {
          await Native.mihomoSelect(target || "GLOBAL", "DIRECT");
        } catch {
          if (items[0]?.resolved) {
            try {
              await Native.mihomoSelect(target || "GLOBAL", items[0].name);
            } catch {
              // The group may not offer either fallback; the chain is still cleared.
            }
          }
        }
        try {
          await Native.closeAllConnections();
        } catch {
          // Closing connections is best effort; the chain config is already gone.
        }
        chainActive.set(false);
        clearChainKeys();
        last = "";
        await load();
        return;
      }
      if (items.length < 2) {
        chainError.set(t("proxies.page.chain.minimumNodes"));
        return;
      }
      if (items.some((item) => !item.resolved)) {
        chainError.set(t("proxies.page.chain.connectFailed"));
        return;
      }
      if (!target) {
        chainError.set(t("proxies.page.chain.connectFailed"));
        return;
      }
      await Native.updateProxyChain(items.map((item) => item.name));
      const exit = items[items.length - 1].name;
      try {
        await Native.mihomoSelect(target, exit);
      } catch (error) {
        try {
          await Native.updateProxyChain([]);
        } catch {
          // Report the selection failure rather than masking it with a rollback error.
        }
        throw error;
      }
      chainActive.set(true);
      void Storage.setItem(CHAIN_GROUP_KEY, target).catch(() => {});
      void Storage.setItem(CHAIN_EXIT_KEY, exit).catch(() => {});
      last = "";
      await load();
    } catch (error) {
      chainError.set(`${t("proxies.page.chain.connectFailed")}: ${errorMessage(error)}`);
    } finally {
      busy.set(false);
    }
  };

  const listItems = computed<ListItem[]>(() => {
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
  });

  const headerIndices = computed(() =>
    listItems().flatMap((item, index) => (item.kind === "header" ? [index] : [])),
  );

  const providerShown = () => {
    const drawn = view();
    if (!drawn) return false;
    return drawn.providers.length > 0 || drawn.providerState === "unavailable";
  };

  const chainConnectDisabled = () => {
    const items = resolvedChain();
    return (
      !chainActive() &&
      (items.length < 2 || items.some((item) => !item.resolved) || chainTargetGroup() === "")
    );
  };

  return (
    <View class="flex-1">
      <PageHeader title={t("layout.components.navigation.tabs.proxies")}>
        <ProviderButton
          shown={providerShown()}
          unavailable={view()?.providerState === "unavailable"}
          onUpdated={async () => {
            last = "";
            await load();
          }}
        />
        <ModeSwitch mode={mode()} busy={busy()} onSwitch={(next) => void switchMode(next)} />
        <Button
          testID="proxies-chain-toggle"
          accessibilityLabel={t("proxies.page.actions.toggleChain")}
          selected={chainMode()}
          disabled={busy()}
          onPress={() => void toggleChainMode()}
          class="h-8 flex-row items-center gap-1.5 rounded-lg border px-2.5 active:opacity-80 disabled:opacity-50"
          classList={{
            "border-primary bg-primary text-primary-foreground hover:bg-primary/90": chainMode(),
            "border-foreground/23 bg-card text-card-foreground hover:bg-foreground/6": !chainMode(),
          }}
        >
          <Icon
            src={link}
            size={16}
            class={chainMode() ? "tint-primary-foreground" : "tint-foreground"}
          />
          <Text
            class="text-[13px] font-medium"
            classList={{
              "text-primary-foreground": chainMode(),
              "text-card-foreground": !chainMode(),
            }}
          >
            {t("proxies.page.actions.toggleChain")}
          </Text>
        </Button>
      </PageHeader>

      <Dialog
        testID="proxies-chain-confirm"
        open={chainConfirm()}
        animation="fade"
        accessibilityLabel={t("proxies.page.actions.toggleChain")}
        onOpenChange={(event) => {
          if (!event.open) chainConfirm.set(false);
        }}
        backdropClass="bg-black/40"
        class="m-auto w-[470px] gap-3 rounded-2xl bg-card p-5"
      >
        <Text class="text-lg font-bold text-card-foreground">
          {t("proxies.page.chain.header")}
        </Text>
        <Text class="text-sm text-muted-foreground">
          {t("proxies.page.chain.instruction")}
        </Text>
        <View class="flex-row justify-end gap-2">
          <Button
            testID="proxies-chain-confirm-cancel"
            onPress={() => chainConfirm.set(false)}
            class="h-8 flex-row items-center rounded-lg border border-border px-3 hover:bg-foreground/4 active:bg-foreground/8"
          >
            <Text class="text-sm text-card-foreground">{t("shared.actions.cancel")}</Text>
          </Button>
          <Button
            testID="proxies-chain-confirm-ok"
            onPress={() => {
              chainConfirm.set(false);
              applyChainMode(true);
            }}
            class="h-8 flex-row items-center rounded-lg bg-primary px-3 hover:bg-primary/90 active:bg-primary/80"
          >
            <Text class="text-sm font-medium text-primary-foreground">
              {t("shared.actions.confirm")}
            </Text>
          </Button>
        </View>
      </Dialog>

      <If when={failure() === "" && mode() !== "direct" && !chainMode()}>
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

      <If when={failure() === "" && mode() !== "direct" && chainMode()}>
        <View class="flex-1 flex-row gap-2.5 px-2.5 pb-2.5 pt-2.5">
          <View class="min-w-0 flex-1 gap-2">
            <If when={mode() === "rule" && chainGroups().length > 0}>
              <View class="flex-row items-center justify-between gap-2 rounded-xl bg-card px-3 py-2">
                <Text class="text-sm font-medium text-card-foreground">
                  {t("proxies.page.rules.title")}
                </Text>
                <ChainGroupSelect
                  value={activeChainGroup()}
                  groups={chainGroups()}
                  onChange={(name) => {
                    chainGroup.set(name);
                    void Storage.setItem(CHAIN_GROUP_KEY, name).catch(() => {});
                  }}
                />
              </View>
            </If>
            <View class="min-h-0 flex-1">
              <List
                each={chainListItems()}
                keyExtractor={(item) => item.key}
                estimatedItemSize={48}
                style={{ flex: 1 }}
                empty={
                  <Empty
                    text={t("proxies.page.chain.empty")}
                  />
                }
              >
                {(item) => (
                  <NodeRow
                    item={item}
                    busy={busy()}
                    onSelect={(group, node) => void choose(group, node)}
                    onMeasure={(row) => void measureNode(row)}
                    chainMode
                    chainIndex={chainIndexOf((item() as NodeItem).row)}
                    chainLength={resolvedChain().length}
                    onToggleChain={toggleChainNode}
                  />
                )}
              </List>
            </View>
          </View>
          <ChainPanel
            items={resolvedChain()}
            connected={chainActive()}
            busy={busy()}
            connectDisabled={chainConnectDisabled()}
            error={chainError()}
            onRemove={removeChainItem}
            onClear={() => void clearChain()}
            onConnect={() => void connectChain()}
            onExit={() => void toggleChainMode()}
          />
        </View>
      </If>

      <If when={failure() === "" && mode() !== "direct" && !chainMode()}>
        <View class="flex-1 px-2.5 pb-2.5">
          <List
            each={listItems()}
            keyExtractor={(item) => item.key}
            stickyHeaderIndices={headerIndices()}
            estimatedItemSize={perfMode.includes("fixed-height") ? 48 : 64}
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
