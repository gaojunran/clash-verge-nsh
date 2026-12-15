// The rules page at P3 (`docs/p3-plan.md` §2): the rules the running core
// applies, from `GET /rules` through the extension. The list is virtualized
// because a subscription can hold tens of thousands of rules; the search
// filters the parsed list by payload substring and never touches the core.
// The header's provider button opens the rule-providers dialog (`GET
// /providers/rules`), where each row can re-fetch its provider (`PUT
// /providers/rules/{name}`).
import { effect, List, Scroll, signal, Text, View } from "nsh";
import { Button, Dialog, Input } from "nsh/base";
import { t } from "nsh/i18n";
import { Native } from "clash-verge-native";
import { Empty } from "../components/Empty";
import { ErrorState } from "../components/ErrorState";
import { Loading } from "../components/Loading";
import { PageHeader } from "../components/PageHeader";
import { TypeBadge } from "../components/TypeBadge";

interface RawRule {
  type?: string;
  payload?: string;
  proxy?: string;
}

interface RuleRow {
  lineNo: number;
  type: string;
  payload: string;
  proxy: string;
}

interface RawRuleProvider {
  behavior?: unknown;
  format?: unknown;
  name?: string;
  ruleCount?: number;
  type?: unknown;
  updatedAt?: string;
  vehicleType?: unknown;
}

interface RuleProviderRow {
  name: string;
  type: string;
  vehicle: string;
  ruleCount: number;
  updatedAt: string;
}

// Upstream's `rule-item.tsx`: the proxy name picks its color from the character
// code sum over this list.
const PROXY_COLORS = [
  "text-primary",
  "text-secondary",
  "text-info",
  "text-warning",
  "text-success",
] as const;

function proxyColor(proxy: string): string {
  if (proxy === "REJECT" || proxy === "REJECT-DROP") return "text-destructive";
  if (proxy === "DIRECT") return "text-foreground";
  let sum = 0;
  for (let i = 0; i < proxy.length; i++) sum += proxy.charCodeAt(i);
  return PROXY_COLORS[sum % PROXY_COLORS.length];
}

function parseRules(raw: string): RuleRow[] {
  const parsed = JSON.parse(raw) as { rules?: RawRule[] };
  return (parsed.rules ?? []).map((rule, index) => ({
    lineNo: index + 1,
    type: rule.type ?? "",
    payload: rule.payload ?? "",
    proxy: rule.proxy ?? "",
  }));
}

function enumText(value: unknown): string {
  if (typeof value === "string") return value;
  if (value && typeof value === "object" && "Unknown" in value) {
    return String((value as { Unknown?: unknown }).Unknown ?? "");
  }
  return "";
}

function parseRuleProviders(raw: string): RuleProviderRow[] {
  const parsed = JSON.parse(raw) as { providers?: Record<string, RawRuleProvider> };
  return Object.entries(parsed.providers ?? {})
    .map(([key, provider]) => ({
      name: provider.name || key,
      type: enumText(provider.type),
      vehicle: enumText(provider.vehicleType),
      ruleCount: Number(provider.ruleCount ?? 0),
      updatedAt: provider.updatedAt ?? "",
    }))
    .sort((a, b) => a.name.localeCompare(b.name));
}

function formatStamp(value: string): string {
  const ms = Date.parse(value);
  if (!Number.isFinite(ms)) return value || "—";
  const date = new Date(ms);
  const pad = (number: number, length = 2) => String(number).padStart(length, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`;
}

function RuleItem(props: { item: () => RuleRow }) {
  const row = () => props.item();
  return (
    <View
      testID={`rule-${row().lineNo}`}
      class="flex-row border-b border-border px-2 py-1"
    >
      <Text class="mr-4 w-[30px] shrink-0 text-center text-sm leading-7 text-muted-foreground">
        {String(row().lineNo)}
      </Text>
      <View class="min-w-0 flex-1" selectable>
        <Text
          class="text-base text-foreground"
          style={{ numberOfLines: 1 }}
        >
          {row().payload || "-"}
        </Text>
        <View class="flex-row items-center gap-2 pt-0.5">
          <View class="min-w-[120px] shrink-0 items-start">
            <TypeBadge label={row().type} />
          </View>
          <Text
            class={`flex-1 text-sm ${proxyColor(row().proxy)}`}
            style={{ numberOfLines: 1 }}
          >
            {row().proxy}
          </Text>
        </View>
      </View>
    </View>
  );
}

export function RulesPage() {
  const rules = signal<RuleRow[]>([]);
  const loading = signal(true);
  const failure = signal("");
  const query = signal("");
  const providers = signal<RuleProviderRow[]>([]);
  const providersOpen = signal(false);
  const updating = signal("");
  const providerError = signal("");

  const loadProviders = async () => {
    try {
      providers.set(parseRuleProviders(await Native.ruleProviders()));
    } catch {
      // No core or no rule-provider support: the header button stays hidden.
      providers.set([]);
    }
  };

  const load = async () => {
    loading.set(true);
    try {
      rules.set(parseRules(await Native.mihomoRules()));
      failure.set("");
    } catch (error) {
      failure.set(error instanceof Error ? error.message : String(error));
    } finally {
      loading.set(false);
    }
    await loadProviders();
  };
  effect(() => void load());

  const updateProvider = async (name: string) => {
    if (updating() !== "") return;
    updating.set(name);
    providerError.set("");
    try {
      await Native.updateRuleProvider(name);
      providers.set(parseRuleProviders(await Native.ruleProviders()));
      try {
        rules.set(parseRules(await Native.mihomoRules()));
      } catch {
        // The provider refreshed even if the rule list could not be re-read.
      }
    } catch (error) {
      providerError.set(error instanceof Error ? error.message : String(error));
    } finally {
      updating.set("");
    }
  };

  const visible = () => {
    const needle = query().trim().toLowerCase();
    const all = rules();
    return needle ? all.filter((rule) => rule.payload.toLowerCase().includes(needle)) : all;
  };

  const emptyText = () =>
    rules().length > 0 && query().trim()
      ? t("shell.rules.noMatch")
      : t("shell.rules.empty");

  return (
    <View testID="rules-page" class="flex-1 bg-background">
      <PageHeader title={t("rules.page.title")}>
        <If when={providers().length > 0}>
          <Button
            testID="rules-providers-open"
            accessibilityLabel={t("rules.page.provider.trigger")}
            onPress={() => {
              providerError.set("");
              providersOpen.set(true);
            }}
            class="h-8 flex-row items-center rounded-lg border border-primary/50 px-3 hover:bg-primary/10 active:bg-primary/20"
          >
            <Text class="text-sm text-primary">{t("rules.page.provider.trigger")}</Text>
          </Button>
        </If>
      </PageHeader>

      <View class="px-2.5 pb-2 pt-2.5">
        <Input
          testID="rules-search"
          value={query()}
          onChange={({ value }) => query.set(value)}
          placeholder={t("shell.rules.search")}
          autoCorrect={false}
          class="h-8 rounded-lg border border-foreground/23 bg-card px-2.5 text-sm text-card-foreground placeholder:text-muted-foreground focus:border-primary"
        />
      </View>

      <View class="flex-1 px-2.5 pb-2.5">
        <If
          when={loading()}
          else={
            <If
              when={failure() !== ""}
              else={
                <If
                  when={visible().length > 0}
                  else={
                    <View class="flex-1 justify-center">
                      <Empty text={emptyText()} />
                    </View>
                  }
                >
                  <List
                    each={visible()}
                    keyExtractor={(row) => `${row.lineNo}:${row.payload}`}
                    estimatedItemSize={52}
                    style={{ flex: 1 }}
                  >
                    {(item) => <RuleItem item={item} />}
                  </List>
                </If>
              }
            >
              <ErrorState
                title={t("proxies.page.empty.coreUnavailable.title")}
                message={failure()}
                onRetry={() => void load()}
              />
            </If>
          }
        >
          <View class="flex-1 justify-center">
            <Loading label={t("shared.statuses.loading")} />
          </View>
        </If>
      </View>

      <Dialog
        testID="rules-providers-dialog"
        open={providersOpen()}
        animation="fade"
        accessibilityLabel={t("rules.page.provider.dialogTitle")}
        onOpenChange={(event) => {
          if (!event.open) providersOpen.set(false);
        }}
        backdropClass="bg-black/40"
        class="m-auto w-[520px] gap-3 rounded-2xl bg-card p-5"
      >
        <Text class="text-lg font-medium text-card-foreground">
          {t("rules.page.provider.dialogTitle")}
        </Text>
        <If when={providerError() !== ""}>
          <Text testID="rules-provider-error" class="text-xs text-destructive" style={{ numberOfLines: 3 }}>
            {providerError()}
          </Text>
        </If>
        <Scroll class="max-h-[360px]">
          <View class="gap-2">
            <If
              when={providers().length > 0}
              else={
                <Text class="py-4 text-center text-sm text-muted-foreground">
                  {t("shell.rules.provider.none")}
                </Text>
              }
            >
              <Each of={providers()} key={(provider) => provider.name}>
                {(provider) => (
                  <View
                    testID={`rule-provider-${provider().name}`}
                    class="flex-row items-center gap-3 rounded-xl border border-border px-3 py-2"
                  >
                    <View class="min-w-0 flex-1 gap-1">
                      <View class="flex-row items-center gap-2">
                        <Text class="text-sm font-medium text-card-foreground" style={{ numberOfLines: 1 }}>
                          {provider().name}
                        </Text>
                        <TypeBadge
                          label={`${provider().ruleCount} ${t("shell.rules.provider.ruleCount")}`}
                        />
                      </View>
                      <View class="flex-row flex-wrap items-center gap-2">
                        <Text class="text-[11px] text-muted-foreground">
                          {`${t("shell.rules.provider.type")}: ${provider().type || "—"}`}
                        </Text>
                        <Text class="text-[11px] text-muted-foreground">
                          {`${t("shell.rules.provider.vehicle")}: ${provider().vehicle || "—"}`}
                        </Text>
                      </View>
                      <Text
                        testID={`rule-provider-updated-${provider().name}`}
                        class="text-[11px] text-muted-foreground"
                        style={{ numberOfLines: 1 }}
                      >
                        {`${t("shared.labels.updateAt")}: ${formatStamp(provider().updatedAt)}`}
                      </Text>
                    </View>
                    <Button
                      testID={`rule-provider-update-${provider().name}`}
                      accessibilityLabel={t("rules.page.provider.actions.update")}
                      disabled={updating() !== ""}
                      onPress={() => void updateProvider(provider().name)}
                      class="h-7 shrink-0 flex-row items-center rounded-lg border border-primary/50 px-2 hover:bg-primary/10 active:bg-primary/20 disabled:opacity-50"
                    >
                      <Text class="text-xs text-primary">
                        {updating() === provider().name
                          ? t("shell.rules.provider.updating")
                          : t("rules.page.provider.actions.update")}
                      </Text>
                    </Button>
                  </View>
                )}
              </Each>
            </If>
          </View>
        </Scroll>
        <View class="flex-row justify-end">
          <Button
            testID="rules-providers-close"
            onPress={() => providersOpen.set(false)}
            class="h-8 flex-row items-center rounded-lg border border-border px-3 hover:bg-foreground/4 active:bg-foreground/8"
          >
            <Text class="text-sm text-card-foreground">{t("shared.actions.close")}</Text>
          </Button>
        </View>
      </Dialog>
    </View>
  );
}
