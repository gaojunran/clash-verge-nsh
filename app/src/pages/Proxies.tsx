// The proxies page at design batch 2b (`docs/design-spec.md` §4.2): the groups the
// running config declares as collapsible sticky headers over a virtualized list,
// each member a 40-point row with its delay colored by threshold, and the mode
// switch in the page header. Hidden groups and nodes stay out of the list; GLOBAL
// appears only in global mode, where it is flat, as upstream draws it.
import { cleanup, effect, List, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { t, type TranslationKey } from "nsh/i18n";
import { Native } from "clash-verge-native";
import checkCircle from "../../assets/icons/ui/check-circle.svg";
import chevron from "../../assets/icons/ui/chevron.svg";
import delayTest from "../../assets/icons/ui/delay-test.svg";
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

function GroupHeaderRow(props: {
  item: () => ListItem;
  busy: boolean;
  onToggle: (name: string) => void;
  onMeasure: (group: ProxyGroup) => void;
}) {
  const header = () => props.item() as HeaderItem;
  return (
    <View class="bg-background pb-2">
      <View
        testID={`group-${header().group.name}`}
        accessibilityLabel={header().group.name}
        onPress={() => props.onToggle(header().group.name)}
        class="flex-row items-center gap-2 rounded-lg bg-card px-2 py-2"
      >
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
        <IconButton
          testID={`delay-${header().group.name}`}
          icon={delayTest}
          label={t("proxies.page.tooltips.delayCheck")}
          disabled={props.busy}
          onPress={() => props.onMeasure(header().group)}
        />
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
        <Text class="text-xs text-muted-foreground">{formatDelay(row().delay)}</Text>
      }>
        <Text class={`text-xs group-hover:hidden ${delayClass()}`}>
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
  // All groups start folded (upstream's `use-head-state.ts:28` `open: false`).
  const expanded = signal<string[]>([]);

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
    const drawn = view();
    if (!drawn) return;
    const records = group.members.flatMap((member) => {
      if (member.kind !== "node") return [];
      const record = drawn.records[member.recordId];
      return record && !record.hidden ? [record] : [];
    });
    busy.set(true);
    try {
      await Promise.all(
        records.map((record) =>
          Native.mihomoDelay(
            record.source.proxyName,
            record.source.kind === "provider" ? record.source.providerName : "",
          ),
        ),
      );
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
    const open = new Set(expanded());
    const items: ListItem[] = [];
    const appendGroup = (group: ProxyGroup) => {
      const rows = visibleRows(drawn, group);
      const isOpen = open.has(group.name);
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
      if (!global || global.hidden) return [];
      // GLOBAL is flat in global mode (upstream `use-render-list.ts:271`): all its
      // members directly, with no collapsible header.
      visibleRows(drawn, global).forEach((row, index) =>
        items.push({
          kind: "node",
          key: `node:${global.name}:${index}:${row.name}`,
          group: global.name,
          row,
        }),
      );
      const current = global.now
        ? drawn.groups.find((group) => group.name === global.now && !group.hidden)
        : undefined;
      if (current) appendGroup(current);
      return items;
    }

    for (const group of drawn.groups) {
      if (!group.hidden) appendGroup(group);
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
        <View class="flex-1 px-2.5 pb-2.5 pt-2.5">
          <List
            each={listItems()}
            keyExtractor={(item) => item.key}
            stickyHeaderIndices={headerIndices()}
            estimatedItemSize={64}
            style={{ flex: 1 }}
            empty={<Empty text={t("proxies.page.empty.noProxies")} />}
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
