// The rules page at P3 (`docs/p3-plan.md` §2): the rules the running core
// applies, from `GET /rules` through the extension. The list is virtualized
// because a subscription can hold tens of thousands of rules; the search
// filters the parsed list by payload substring and never touches the core.
// The header's provider button opens the rule-providers dialog (`GET
// /providers/rules`), where each row can re-fetch its provider (`PUT
// /providers/rules/{name}`).
import { effect, List, Scroll, signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import { Native } from "clash-verge-native";
import { Button } from "../components/Button";
import { Dialog } from "../components/Dialog";
import { Empty } from "../components/Empty";
import { ErrorState } from "../components/ErrorState";
import { Input } from "../components/Input";
import { Loading } from "../components/Loading";
import { PageContent } from "../components/PageContent";
import { PageHeader } from "../components/PageHeader";
import { TypeBadge } from "../components/TypeBadge";
import { formatProviderTime, type RuleProviderSummary } from "../provider";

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

// Upstream's `rule-item.tsx` proxy colors, reduced to a small status dot beside
// the (neutral) proxy name (`docs/native-design-plan.md` §3.4).
const PROXY_DOT_COLORS = [
  "bg-primary",
  "bg-secondary",
  "bg-info",
  "bg-warning",
  "bg-success",
] as const;

function proxyDotColor(proxy: string): string {
  if (!proxy) return "bg-muted-foreground/50";
  if (proxy === "REJECT" || proxy === "REJECT-DROP") return "bg-destructive";
  if (proxy === "DIRECT") return "bg-muted-foreground";
  let sum = 0;
  for (let i = 0; i < proxy.length; i++) sum += proxy.charCodeAt(i);
  return PROXY_DOT_COLORS[sum % PROXY_DOT_COLORS.length];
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

function RuleItem(props: { item: () => RuleRow }) {
  const row = () => props.item();
  return (
    <View
      testID={`rule-${row().lineNo}`}
      class="min-h-(--row-height) flex-row border-b border-separator px-2 py-1.5"
    >
      <Text class="mr-4 w-[30px] shrink-0 pt-0.5 text-center text-xs leading-5 text-muted-foreground">
        {String(row().lineNo)}
      </Text>
      <View class="min-w-0 flex-1" selectable>
        <Text
          class="text-sm text-foreground"
          style={{ numberOfLines: 1 }}
        >
          {row().payload || "-"}
        </Text>
        <View class="flex-row items-center gap-2 pt-0.5">
          <View class="min-w-[120px] shrink-0 items-start">
            <TypeBadge label={row().type} />
          </View>
          <View class="min-w-0 flex-1 flex-row items-center gap-1.5">
            <View class={`size-1.5 shrink-0 rounded-full ${proxyDotColor(row().proxy)}`} />
            <Text
              class="flex-1 text-sm text-muted-foreground"
              style={{ numberOfLines: 1 }}
            >
              {row().proxy}
            </Text>
          </View>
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
  const providers = signal<RuleProviderSummary[]>([]);
  const providersOpen = signal(false);
  const updating = signal("");
  const providerError = signal("");

  const loadProviders = async () => {
    try {
      providers.set(await Native.ruleProviders());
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
      providers.set(await Native.ruleProviders());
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
    <View testID="rules-page" class="flex-1 min-h-0">
      <PageHeader title={t("rules.page.title")}>
        <If when={providers().length > 0}>
          <Button
            testID="rules-providers-open"
            variant="secondary"
            accessibilityLabel={t("rules.page.provider.trigger")}
            label={t("rules.page.provider.trigger")}
            onPress={() => {
              providerError.set("");
              providersOpen.set(true);
            }}
          />
        </If>
      </PageHeader>

      <PageContent>
        <Input
          testID="rules-search"
          value={query()}
          onChange={({ value }) => query.set(value)}
          placeholder={t("shell.rules.search")}
          autoCorrect={false}
          class="w-full"
        />

      <View class="min-h-0 flex-1">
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
      </PageContent>

      <Dialog
        testID="rules-providers-dialog"
        open={providersOpen()}
        title={t("rules.page.provider.dialogTitle")}
        widthClass="w-[520px]"
        onOpenChange={(event) => {
          if (!event.open) providersOpen.set(false);
        }}
        footer={
          <View class="flex-row items-center gap-2">
            <Button
              testID="rules-providers-close"
              variant="secondary"
              label={t("shared.actions.close")}
              onPress={() => providersOpen.set(false)}
            />
          </View>
        }
      >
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
                    class="flex-row items-center gap-3 rounded-(--radius-control) bg-surface-2 px-3 py-2"
                  >
                    <View class="min-w-0 flex-1 gap-1">
                      <View class="flex-row items-center gap-2">
                        <Text class="text-sm font-medium text-foreground" style={{ numberOfLines: 1 }}>
                          {provider().name}
                        </Text>
                        <TypeBadge
                          label={`${provider().ruleCount} ${t("shell.rules.provider.ruleCount")}`}
                        />
                      </View>
                      <View class="flex-row flex-wrap items-center gap-2">
                        <Text class="text-(length:--text-caption) text-muted-foreground">
                          {`${t("shell.rules.provider.type")}: ${provider().type || "—"}`}
                        </Text>
                        <Text class="text-(length:--text-caption) text-muted-foreground">
                          {`${t("shell.rules.provider.vehicle")}: ${provider().vehicleType || "—"}`}
                        </Text>
                      </View>
                      <Text
                        testID={`rule-provider-updated-${provider().name}`}
                        class="text-(length:--text-caption) text-muted-foreground"
                        style={{ numberOfLines: 1 }}
                      >
                        {`${t("shared.labels.updateAt")}: ${formatProviderTime(provider().updatedAt)}`}
                      </Text>
                    </View>
                    <Button
                      testID={`rule-provider-update-${provider().name}`}
                      variant="secondary"
                      accessibilityLabel={t("rules.page.provider.actions.update")}
                      label={
                        updating() === provider().name
                          ? t("shell.rules.provider.updating")
                          : t("rules.page.provider.actions.update")
                      }
                      disabled={updating() !== ""}
                      onPress={() => void updateProvider(provider().name)}
                      class="shrink-0 px-2"
                    />
                  </View>
                )}
              </Each>
            </If>
          </View>
        </Scroll>
      </Dialog>
    </View>
  );
}
