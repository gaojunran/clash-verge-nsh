// Upstream's `IpInfoCard` (`ip-info-card.tsx`): the public IP, country, ASN,
// ISP, organisation, location and timezone looked up through the core's mixed
// port. The query, service fallbacks and caching live in Rust (`ipInfo()`); this
// card shows the result, lets the IP be hidden, and draws a retryable error state
// when every source failed instead of making up an address.
import { signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import { Native } from "clash-verge-native";
import { afterFirstFrame } from "../first-frame";
import eye from "../../assets/icons/ui/eye.svg";
import eyeOff from "../../assets/icons/ui/eye-off.svg";
import location from "../../assets/icons/ui/location.svg";
import retry from "../../assets/icons/ui/retry.svg";
import { Card } from "../components/Card";
import { ErrorState } from "../components/ErrorState";
import { IconButton } from "../components/IconButton";
import { Loading } from "../components/Loading";

type IpInfo = Awaited<ReturnType<typeof Native.ipInfo>>;

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function InfoLine(props: { label: string; value: string }) {
  return (
    <View class="flex-row items-start gap-1 py-0.5">
      <Text class="shrink-0 text-xs text-muted-foreground">{`${props.label}:`}</Text>
      <Text class="min-w-0 flex-1 text-xs text-card-foreground" style={{ numberOfLines: 2 }}>
        {props.value || t("home.components.ipInfo.labels.unknown")}
      </Text>
    </View>
  );
}

function coordinate(value: number): string {
  return Number.isFinite(value) ? value.toFixed(2) : "N/A";
}

export function IpInfoCard() {
  const info = signal<IpInfo | null>(null);
  const loading = signal(true);
  const failure = signal("");
  const showIp = signal(false);
  const busy = signal(false);

  const load = async (refresh: boolean) => {
    if (busy()) return;
    busy.set(true);
    loading.set(true);
    failure.set("");
    try {
      info.set(await Native.ipInfo(refresh));
    } catch (error) {
      failure.set(errorMessage(error));
    } finally {
      loading.set(false);
      busy.set(false);
    }
  };
  afterFirstFrame(() => void load(false));

  const visible = () => info();

  return (
    <Card
      testID="ip-info"
      title={t("home.components.ipInfo.title")}
      icon={location}
      tone="info"
      action={
        <IconButton
          testID="ip-info-refresh"
          icon={retry}
          label={t("shared.actions.refresh")}
          disabled={busy()}
          onPress={() => void load(true)}
        />
      }
    >
      <If when={loading()}>
        <Loading label={t("shared.statuses.loading")} />
      </If>
      <If when={!loading() && failure() !== ""}>
        <ErrorState
          testID="ip-info-error"
          title={t("home.components.ipInfo.errors.load")}
          message={failure()}
          onRetry={() => void load(true)}
        />
      </If>
      <If when={!loading() && failure() === "" && visible() !== null}>
        <View class="gap-2">
          <View class="flex-row items-start gap-3">
            <View class="w-[40%] shrink-0 gap-1">
              <View class="flex-row items-center gap-2">
                <View class="size-7 shrink-0 items-center justify-center rounded-lg bg-info/12">
                  <Text class="text-xs font-bold text-info">
                    {visible()?.countryCode || "—"}
                  </Text>
                </View>
                <Text
                  class="min-w-0 flex-1 text-base font-medium text-card-foreground"
                  style={{ numberOfLines: 1 }}
                >
                  {visible()?.country || t("home.components.ipInfo.labels.unknown")}
                </Text>
              </View>
              <View class="flex-row items-center gap-1">
                <Text class="shrink-0 text-xs text-muted-foreground">
                  {`${t("home.components.ipInfo.labels.ip")}:`}
                </Text>
                <Text
                  testID="ip-info-address"
                  class="min-w-0 flex-1 font-mono text-xs text-card-foreground"
                  style={{ numberOfLines: 1 }}
                >
                  {showIp() ? visible()?.ip || "" : "••••••••••"}
                </Text>
                <IconButton
                  testID="ip-info-toggle"
                  size="small"
                  icon={showIp() ? eyeOff : eye}
                  label={showIp() ? t("shell.ipInfo.hideIp") : t("shell.ipInfo.showIp")}
                  onPress={() => showIp.update((value) => !value)}
                />
              </View>
              <InfoLine
                label={t("home.components.ipInfo.labels.asn")}
                value={visible()?.asn ? `AS${visible()?.asn}` : "N/A"}
              />
            </View>
            <View class="min-w-0 flex-1 gap-1">
              <InfoLine
                label={t("home.components.ipInfo.labels.isp")}
                value={visible()?.organization || ""}
              />
              <InfoLine
                label={t("home.components.ipInfo.labels.org")}
                value={visible()?.asnOrganization || ""}
              />
              <InfoLine
                label={t("home.components.ipInfo.labels.location")}
                value={[visible()?.city, visible()?.region].filter(Boolean).join(", ")}
              />
              <InfoLine
                label={t("home.components.ipInfo.labels.timezone")}
                value={visible()?.timezone || ""}
              />
            </View>
          </View>
          <View class="mt-1 flex-row items-center justify-between border-t border-border pt-1.5">
            <Text class="text-[11px] text-muted-foreground">
              {`${visible()?.countryCode || "N/A"}, ${coordinate(visible()?.longitude ?? 0)}, ${coordinate(visible()?.latitude ?? 0)}`}
            </Text>
          </View>
        </View>
      </If>
    </Card>
  );
}
