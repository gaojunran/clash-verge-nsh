// Upstream's `NetworkSettingsCard` (`home.tsx:366-381` + `proxy-tun-card.tsx`):
// the system proxy and TUN switches, plus which way the core is running and the
// mixed port it listens on. TUN needs the privileged service, so switching it on
// before the service exists opens the same install dialog the settings page uses.
import { cleanup, signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import { Native } from "clash-verge-native";
import { perfMark } from "../perf";
import { afterFirstFrame } from "../first-frame";
import dns from "../../assets/icons/ui/dns.svg";
import { Card } from "../components/Card";
import { notifyEvent } from "../notify";
import { SettingItem } from "../components/SettingItem";
import { ToggleSwitch } from "../components/ToggleSwitch";
import { TunInstallDialog } from "../components/TunInstallDialog";

type ServiceState = {
  state: string;
  version: string;
  protocol: string;
  detail: string;
};

function parseObject(text: string): Record<string, unknown> {
  try {
    const value = JSON.parse(text);
    return value && typeof value === "object" && !Array.isArray(value)
      ? (value as Record<string, unknown>)
      : {};
  } catch {
    return {};
  }
}

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

type AppInfo = ReturnType<typeof Native.appInfo>;

export function NetworkCard(props: { verge: Record<string, unknown>; info: AppInfo }) {
  perfMark("network-render-start");
  const verge = props.verge;
  const systemProxy = signal(verge.enable_system_proxy === true);
  const tunEnabled = signal(verge.enable_tun_mode === true);
  const service = signal<ServiceState | null>(null);
  const coreMode = signal(Native.coreStatus().mode);
  const port = signal(props.info.mixedPort);
  const error = signal("");
  const systemBusy = signal(false);
  const tunBusy = signal(false);
  const tunDialog = signal(false);

  const serviceReady = () => service()?.state === "installed";

  const refreshService = async () => {
    try {
      const next = await Native.serviceStatus();
      service.set(next && typeof next === "object" ? (next as ServiceState) : null);
    } catch (failure) {
      error.set(errorMessage(failure));
    }
  };
  afterFirstFrame(() => void refreshService());

  const syncTunFromVerge = async () => {
    try {
      const latest = parseObject(await Native.loadVerge());
      if ("enable_tun_mode" in latest) tunEnabled.set(latest.enable_tun_mode === true);
      else if (service()?.state !== "installed") tunEnabled.set(false);
    } catch {
      // Keep the switch; the next read of verge.yaml will reconcile it.
    }
  };

  const tick = setInterval(() => {
    coreMode.set(Native.coreStatus().mode);
    void Native.loadAppInfo()
      .then((next) => port.set(next.mixedPort))
      .catch(() => {});
  }, 1000);
  cleanup(() => clearInterval(tick));

  const toggleSystem = async (checked: boolean) => {
    if (systemBusy()) return;
    systemBusy.set(true);
    error.set("");
    try {
      await Native.enableSystemProxy(checked);
      systemProxy.set(checked);
    } catch (failure) {
      error.set(errorMessage(failure));
    }
    systemBusy.set(false);
  };

  const toggleTun = async (checked: boolean) => {
    if (tunBusy() || systemBusy()) return;
    if (checked && !serviceReady()) {
      tunDialog.set(true);
      return;
    }
    tunBusy.set(true);
    error.set("");
    try {
      await Native.enableTunMode(checked);
      tunEnabled.set(checked);
    } catch (failure) {
      error.set(errorMessage(failure));
    }
    tunBusy.set(false);
    coreMode.set(Native.coreStatus().mode);
  };

  const installService = async () => {
    tunDialog.set(false);
    error.set("");
    try {
      await Native.installService();
      notifyEvent("clash-verge-service", t("shell.notify.serviceInstalled"));
    } catch (failure) {
      error.set(errorMessage(failure));
    }
    await refreshService();
    await syncTunFromVerge();
  };

  const modeLabel = () => {
    const mode = coreMode();
    if (mode === "service") return t("shell.settings.tun.modeService");
    if (mode === "sidecar") return t("shell.settings.tun.modeSidecar");
    return t("shell.settings.tun.modeNotRunning");
  };

  return (
    <Card
      testID="home-network"
      title={t("home.page.cards.networkSettings")}
      icon={dns}
      tone="primary"
    >
      <View class="gap-1">
        <SettingItem
          label={t("settings.sections.system.toggles.systemProxy")}
          testID="home-system-proxy-row"
        >
          <ToggleSwitch
            testID="home-system-proxy"
            label={t("settings.sections.system.toggles.systemProxy")}
            checked={systemProxy()}
            disabled={systemBusy()}
            onChange={(checked) => void toggleSystem(checked)}
          />
        </SettingItem>
        <SettingItem
          label={t("settings.sections.system.toggles.tunMode")}
          hint={
            service() && !serviceReady()
              ? t("home.components.proxyTun.status.tunModeServiceRequired")
              : undefined
          }
          testID="home-tun-row"
        >
          <ToggleSwitch
            testID="home-tun"
            label={t("settings.sections.system.toggles.tunMode")}
            checked={tunEnabled() && serviceReady()}
            disabled={tunBusy()}
            onChange={(checked) => void toggleTun(checked)}
          />
        </SettingItem>
        <SettingItem
          label={t("shell.settings.tun.coreMode")}
          value={modeLabel()}
          testID="home-core-mode"
        />
        <SettingItem
          label={t("home.components.clashInfo.fields.mixedPort")}
          value={String(port())}
          testID="home-mixed-port"
        />
      </View>
      <If when={error() !== ""}>
        <Text testID="home-network-error" class="mt-3 text-xs text-destructive" style={{ numberOfLines: 3 }}>
          {error()}
        </Text>
      </If>
      <TunInstallDialog
        idPrefix="home-tun-install"
        open={() => tunDialog()}
        busy={() => tunBusy()}
        onClose={() => tunDialog.set(false)}
        onConfirm={() => void installService()}
      />
    </Card>
  );
}
