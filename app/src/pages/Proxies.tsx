// The proxies page at P2-D (`docs/p2-runtime.md` §2): the groups the running config
// declares, the members of each with the delay they were last measured at, and the one
// action this stage has — a press that makes one of them the group's choice
// (`PUT /proxies/{group}`), the same switch the Tauri app's proxy page makes.
//
// The list is `ProxyViewV1`, assembled on the Rust side from `GET /proxies` and
// `GET /providers/proxies` the way upstream assembles it, so both apps show the same
// groups in the same order. Sorting, filtering, chain mode and provider updates are
// P3's; this stage draws the list and switches a node.
import { cleanup, effect, signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import { Native } from "clash-verge-native";
import { strategyKey, type ProxyView } from "../proxy-view";

/** One row of a group: what a press passes to `PUT /proxies/{group}`, and its delay. */
interface Row {
  name: string;
  delay: number;
  current: boolean;
  /** A name that resolved to no single record cannot be chosen. */
  selectable: boolean;
}

/** A group as the page draws it, and GLOBAL last — the core's own whole list. */
interface Card {
  name: string;
  type: string;
  rows: Row[];
}

/** `—`, the delay in milliseconds, or the timeout mihomo reports as `0`. */
function delayText(delay: number): string {
  if (delay < 0) return "—";
  return delay === 0 ? t("home.components.currentProxy.status.timeout") : `${delay} ms`;
}

export function ProxiesPage() {
  const view = signal<ProxyView | null>(null);
  const failure = signal("");
  const busy = signal(false);

  const load = async () => {
    try {
      const raw = await Native.proxyView();
      // A poll that found the same list changes nothing: rewriting it would rebuild
      // every row and lose what a press had scrolled to.
      if (raw === last) return;
      last = raw;
      view.set(JSON.parse(raw) as ProxyView);
      failure.set("");
    } catch (error) {
      failure.set(error instanceof Error ? error.message : String(error));
    }
  };
  let last = "";
  effect(() => void load());

  // A delay changes without anyone pressing anything — a url-test group picks again, a
  // health check runs — so the list follows the core rather than the last read.
  const tick = setInterval(() => void load(), 2000);
  cleanup(() => clearInterval(tick));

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

  const cards = (): Card[] => {
    const drawn = view();
    if (!drawn) return [];
    const groups = drawn.global ? [...drawn.groups, drawn.global] : drawn.groups;
    return groups.map((group) => ({
      name: group.name,
      type: group.type,
      rows: group.members.map((member) => ({
        name: member.name,
        delay:
          member.kind === "node"
            ? (drawn.records[member.recordId]?.history.at(-1)?.delay ?? -1)
            : member.kind === "group"
              ? (drawn.groups.find((other) => other.name === member.name)?.history.at(-1)?.delay ?? -1)
              : -1,
        current: group.now === member.name,
        selectable: member.kind !== "unresolved",
      })),
    }));
  };

  return (
    <View class="gap-3">
      <If when={failure() !== ""}>
        <View class="gap-1 rounded-(--radius) border border-border bg-card p-3">
          <Text class="text-sm text-card-foreground">{t("proxies.page.empty.coreUnavailable.title")}</Text>
          <Text class="text-xs text-muted-foreground" style={{ numberOfLines: 3 }}>
            {failure()}
          </Text>
        </View>
      </If>

      <If when={failure() === "" && cards().length === 0}>
        <Text class="text-sm text-muted-foreground">{t("proxies.page.empty.noProxies")}</Text>
      </If>

      <Each of={cards()}>
        {(card) => (
          <View class="gap-1 rounded-(--radius) border border-border bg-card p-3">
            <View class="flex-row items-center gap-2 px-2">
              <Text class="text-sm font-medium text-card-foreground" style={{ numberOfLines: 1 }}>
                {card().name}
              </Text>
              <Text class="rounded-(--radius) border border-border px-1.5 text-xs text-muted-foreground">
                {t(strategyKey(card().type))}
              </Text>
              <View class="flex-1" />
              <Text class="text-xs text-muted-foreground">{t("proxies.page.labels.nodeCount", { count: card().rows.length })}</Text>
            </View>
            <Each of={card().rows}>
              {(row) => (
                <View
                  testID={`member-${card().name}-${row().name}`}
                  onPress={() => {
                    if (!busy() && row().selectable) void choose(card().name, row().name);
                  }}
                  class="flex-row items-center gap-3 rounded-md px-2 py-1.5"
                  classList={{
                    "bg-primary/10": row().current,
                    "hover:bg-muted active:bg-accent": !row().current && row().selectable,
                    "opacity-50": !row().selectable,
                  }}
                >
                  <Text
                    class="flex-1 text-sm"
                    classList={{ "font-medium text-primary": row().current, "text-card-foreground": !row().current }}
                    style={{ numberOfLines: 1 }}
                  >
                    {row().name}
                  </Text>
                  <Text class="shrink-0 text-xs text-muted-foreground">{delayText(row().delay)}</Text>
                </View>
              )}
            </Each>
          </View>
        )}
      </Each>
    </View>
  );
}
