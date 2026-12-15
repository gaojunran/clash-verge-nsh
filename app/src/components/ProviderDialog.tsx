// Upstream's `ProviderButton` (`src/components/proxy/provider-button.tsx`): the
// proxies page header's "Proxy Provider" dialog, listing each core provider with
// its type, vehicle, update time and node count. A row's Update asks the core to
// fetch it again (`PUT /providers/proxies/{name}`), then re-reads the list so
// the new `updatedAt` is what the row shows.
import { List, signal, Text, View } from "nsh";
import { Button, Dialog } from "nsh/base";
import { t } from "nsh/i18n";
import { Native } from "clash-verge-native";
import router from "../../assets/icons/ui/router.svg";
import retry from "../../assets/icons/ui/retry.svg";
import { Chip } from "./Chip";
import { Icon } from "./Icon";
import { TypeBadge } from "./TypeBadge";
import { formatProviderTime, type ProxyProviderSummary } from "../proxy-chain";

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

export function ProviderButton(props: {
  shown: boolean;
  unavailable: boolean;
  onUpdated: () => Promise<void>;
}) {
  const open = signal(false);
  const providers = signal<ProxyProviderSummary[]>([]);
  const updating = signal<string[]>([]);
  const loading = signal(false);
  const failure = signal("");
  const message = signal("");

  const refresh = async () => {
    loading.set(true);
    try {
      providers.set(await Native.proxyProviders());
      failure.set("");
    } catch (error) {
      failure.set(errorMessage(error));
    } finally {
      loading.set(false);
    }
  };

  const show = () => {
    message.set("");
    failure.set("");
    open.set(true);
    void refresh();
  };

  const updateOne = async (name: string) => {
    if (updating().includes(name)) return;
    updating.update((list) => [...list, name]);
    failure.set("");
    message.set("");
    try {
      await Native.updateProxyProvider(name);
      await refresh();
      await props.onUpdated();
      message.set(t("proxies.feedback.notifications.provider.updateSuccess", { name }));
    } catch (error) {
      failure.set(
        t("proxies.feedback.notifications.provider.updateFailed", {
          name,
          message: errorMessage(error),
        }),
      );
    } finally {
      updating.update((list) => list.filter((entry) => entry !== name));
    }
  };

  const updateAll = async () => {
    if (updating().length > 0) return;
    const names = providers().map((provider) => provider.name);
    if (names.length === 0) {
      message.set(t("proxies.feedback.notifications.provider.none"));
      return;
    }
    updating.set(names);
    failure.set("");
    message.set("");
    let failed = "";
    for (const name of names) {
      try {
        await Native.updateProxyProvider(name);
      } catch (error) {
        failed = errorMessage(error);
      }
      updating.update((list) => list.filter((entry) => entry !== name));
    }
    await refresh();
    await props.onUpdated();
    if (failed) {
      failure.set(t("proxies.feedback.notifications.provider.genericError", { message: failed }));
    } else {
      message.set(t("proxies.feedback.notifications.provider.allUpdated"));
    }
  };

  return (
    <View class="flex-row items-center">
      <If when={props.shown}>
        <Button
          testID="proxies-providers-button"
          accessibilityLabel={t("proxies.page.provider.title")}
          disabled={props.unavailable}
          onPress={show}
          class="h-8 flex-row items-center gap-1.5 rounded-lg border border-primary px-2.5 hover:bg-primary/10 active:bg-primary/15 disabled:border-warning disabled:opacity-60 disabled:text-warning"
        >
          <Icon src={router} size={16} class="tint-primary" />
          <Text class="text-[13px] font-medium text-primary">
            {t("proxies.page.provider.title")}
          </Text>
        </Button>
      </If>

      <Dialog
        testID="proxies-providers-dialog"
        open={open()}
        animation="fade"
        accessibilityLabel={t("proxies.page.provider.title")}
        onOpenChange={(event) => {
          if (!event.open) open.set(false);
        }}
        backdropClass="bg-black/40"
        class="m-auto w-[560px] gap-3 rounded-2xl bg-card p-5"
      >
        <View class="flex-row items-center justify-between gap-3">
          <Text class="text-lg font-medium text-card-foreground">
            {t("proxies.page.provider.title")}
          </Text>
          <Button
            testID="proxies-providers-update-all"
            disabled={updating().length > 0}
            onPress={() => void updateAll()}
            class="h-7 flex-row items-center gap-1 rounded-lg bg-primary px-2.5 hover:bg-primary/90 active:bg-primary/80 disabled:opacity-50"
          >
            <Text class="text-xs font-medium text-primary-foreground">
              {t("proxies.page.provider.actions.updateAll")}
            </Text>
          </Button>
        </View>

        <If when={failure() !== ""}>
          <Text testID="proxies-providers-error" class="text-xs text-destructive" style={{ numberOfLines: 3 }}>
            {failure()}
          </Text>
        </If>
        <If when={message() !== ""}>
          <Text testID="proxies-providers-message" class="text-xs text-success" style={{ numberOfLines: 2 }}>
            {message()}
          </Text>
        </If>

        <List
          each={providers()}
          keyExtractor={(provider) => provider.name}
          estimatedItemSize={56}
          style={{ height: Math.min(360, Math.max(80, providers().length * 68)) }}
          empty={
            <View class="items-center justify-center py-6">
              <If when={loading()}>
                <Text class="text-center text-sm text-muted-foreground">…</Text>
              </If>
              <If when={!loading() && failure() === ""}>
                <Text class="text-center text-sm text-muted-foreground">
                  {t("proxies.feedback.notifications.provider.none")}
                </Text>
              </If>
            </View>
          }
        >
          {(provider) => (
            <View
              testID={`provider-row-${provider().name}`}
              class="mb-2 flex-row items-center gap-3 rounded-lg bg-background px-3 py-2.5"
            >
              <View class="min-w-0 flex-1 gap-1">
                <View class="flex-row flex-wrap items-center gap-1.5">
                  <Text
                    class="max-w-[220px] text-sm font-medium text-card-foreground"
                    style={{ numberOfLines: 1 }}
                  >
                    {provider().name}
                  </Text>
                  <TypeBadge label={provider().type} />
                  <TypeBadge label={provider().vehicleType} />
                  <Chip
                    label={t("proxies.page.labels.nodeCount", { count: provider().proxyCount })}
                    tone="primary"
                    soft
                  />
                </View>
                <Text
                  testID={`provider-updated-${provider().name}`}
                  class="text-xs text-muted-foreground"
                  style={{ numberOfLines: 1 }}
                >
                  {`${t("shared.labels.updateAt")}: ${formatProviderTime(provider().updatedAt)}`}
                </Text>
              </View>
              <Button
                testID={`provider-update-${provider().name}`}
                accessibilityLabel={`${t("proxies.page.provider.actions.update")} ${provider().name}`}
                disabled={updating().includes(provider().name)}
                onPress={() => void updateOne(provider().name)}
                class="h-7 flex-row items-center gap-1 rounded-lg border border-primary px-2 hover:bg-primary/10 active:bg-primary/15 disabled:opacity-40"
              >
                <Icon src={retry} size={14} class="tint-primary" />
                <Text class="text-xs text-primary">
                  {updating().includes(provider().name)
                    ? "…"
                    : t("proxies.page.provider.actions.update")}
                </Text>
              </Button>
            </View>
          )}
        </List>

        <View class="flex-row justify-end">
          <Button
            testID="proxies-providers-close"
            onPress={() => open.set(false)}
            class="h-8 flex-row items-center rounded-lg border border-border px-3 hover:bg-foreground/4 active:bg-foreground/8"
          >
            <Text class="text-sm text-card-foreground">{t("shared.actions.close")}</Text>
          </Button>
        </View>
      </Dialog>
    </View>
  );
}
