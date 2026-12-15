// The settings page at design batch 3 (`docs/design-spec.md` §4.3): two columns of
// cards — system and Clash on the left, Verge basic and advanced on the right — with
// only controls the app can actually carry out.
import { cleanup, Scroll, signal, Text, View } from "nsh";
import { Button, Dialog, Input, Select, type SelectItem } from "nsh/base";
import { t, type TranslationKey } from "nsh/i18n";
import { Native } from "clash-verge-native";
import settingsIcon from "../../assets/icons/nav/settings.svg";
import developerBoard from "../../assets/icons/ui/developer-board.svg";
import dropdown from "../../assets/icons/ui/dropdown.svg";
import infoIcon from "../../assets/icons/ui/info.svg";
import router from "../../assets/icons/ui/router.svg";
import themeSystem from "../../assets/icons/ui/theme-system.svg";
import { BypassDialog } from "../components/BypassDialog";
import { Card } from "../components/Card";
import { Chip } from "../components/Chip";
import { Icon } from "../components/Icon";
import { SettingItem } from "../components/SettingItem";
import { SettingGroups, SettingList } from "../components/SettingList";
import { ToggleSwitch } from "../components/ToggleSwitch";
import { TunAdvancedDialog } from "../components/TunAdvancedDialog";
import { TunInstallDialog } from "../components/TunInstallDialog";
import {
  bypassSeparator,
  invalidBypassEntries,
  normalizeBypass,
} from "../bypass";
import { HOTKEY_FUNCTIONS, formatHotkeys, hotkeysVersion, parseHotkeys } from "../hotkeys";
import { notifyEvent } from "../notify";
import { language, languages, setLanguage } from "../i18n";
import { memoryUsage, setMemoryUsage, setTrafficGraph, trafficGraph } from "../preferences";
import { routes, type Route } from "../routes";
import { setThemeMode, themeMode, type ThemeMode } from "../theme";
import {
  buildTunAdvancedPatch,
  DEFAULT_TUN_ADVANCED,
  parseTunAdvanced,
  type TunAdvancedValues,
} from "../tunAdvanced";

const THEMES: { mode: ThemeMode; label: TranslationKey }[] = [
  { mode: "light", label: "settings.sections.appearance.light" },
  { mode: "dark", label: "settings.sections.appearance.dark" },
  { mode: "system", label: "settings.sections.appearance.system" },
];

const THEME_SCHEME: Record<ThemeMode, TranslationKey> = {
  light: "settings.sections.appearance.light",
  dark: "settings.sections.appearance.dark",
  system: "settings.sections.appearance.system",
};

/** A route's `start_page` value: upstream stores routes as paths. */
const startValue = (route: Route) => (route.id === "home" ? "/" : `/${route.id}`);

const LOG_LEVELS = ["debug", "info", "warning", "error", "silent"] as const;

/** The JSON layer a native call returns, or an empty object if it is not one. */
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

const CLASH_INPUT =
  "h-8 w-[150px] rounded-lg border border-foreground/23 bg-background px-2.5 text-sm text-card-foreground placeholder:text-muted-foreground focus:border-primary disabled:opacity-50";

function SettingSelect(props: {
  testID: string;
  label: string;
  items: SelectItem[];
  value: string;
  display: string;
  disabled?: boolean;
  onChange: (value: string) => void;
}) {
  return (
    <Select
      testID={props.testID}
      accessibilityLabel={props.label}
      items={props.items}
      value={props.value}
      disabled={props.disabled}
      onChange={(event) => event.value !== null && props.onChange(event.value)}
      popupClass="max-h-[320px] rounded-lg bg-popover py-1 shadow-lg"
      itemClass="px-3 py-1.5 text-sm text-popover-foreground focus:bg-foreground/6 selected:bg-primary/12"
      trigger={
        <View class="h-8 w-[150px] flex-row items-center rounded-lg border border-foreground/23 pl-2.5 pr-1.5 hover:border-foreground focus-visible:border-2 focus-visible:border-primary">
          <Text class="flex-1 text-sm text-card-foreground" style={{ numberOfLines: 1 }}>
            {props.display}
          </Text>
          <Icon src={dropdown} size={16} class="ml-1.5 tint-muted-foreground" />
        </View>
      }
    />
  );
}

function CoreButton(props: {
  label: string;
  primary?: boolean;
  disabled?: boolean;
  testID?: string;
  onPress: () => void;
}) {
  const tone = props.primary
    ? "border-primary bg-primary hover:bg-primary/90"
    : "border-border hover:bg-foreground/4 active:bg-foreground/8";
  return (
    <Button
      testID={props.testID}
      accessibilityLabel={props.label}
      disabled={props.disabled}
      onPress={props.onPress}
      class={`h-7 flex-row items-center rounded-lg border px-2.5 disabled:opacity-50 ${tone}`}
    >
      <Text class={`text-xs font-medium ${props.primary ? "text-primary-foreground" : "text-card-foreground"}`}>
        {props.label}
      </Text>
    </Button>
  );
}

type AppInfo = ReturnType<typeof Native.appInfo>;
type ClashConfig = Record<string, unknown>;

type ServiceState = {
  state: string;
  version: string;
  protocol: string;
  detail: string;
};

type ServiceRecovery = {
  available: boolean;
  desiredRunning: boolean;
  lastRecoveryAt: number;
  detail: string;
};

const TUN_PROBLEM_KEYS = {
  device: "shell.settings.tunAdvanced.invalidDevice",
  dnsHijack: "shell.settings.tunAdvanced.invalidDnsHijack",
  mtu: "shell.settings.tunAdvanced.invalidMtu",
} as const;

function SystemCard(props: { verge: Record<string, unknown> }) {
  const storedStart = typeof props.verge.start_page === "string" ? props.verge.start_page : "/";
  const startPage = signal(routes.some((route) => startValue(route) === storedStart) ? storedStart : "/");
  const systemProxy = signal(props.verge.enable_system_proxy === true);
  const proxyMode = signal(props.verge.proxy_auto_config === true ? "pac" : "global");
  const bypassUseDefault = signal(props.verge.use_default_bypass !== false);
  const customBypass = signal(
    typeof props.verge.system_proxy_bypass === "string" ? props.verge.system_proxy_bypass : "",
  );
  const defaultBypass = Native.systemProxyDefaultBypass();
  const bypassSeparatorValue = bypassSeparator(defaultBypass);
  const bypassOpen = signal(false);
  const bypassBusy = signal(false);
  const bypassError = signal("");
  const bypassDraftUseDefault = signal(true);
  const bypassDraft = signal("");
  const autoLaunch = signal(props.verge.enable_auto_launch === true);
  const silentStart = signal(props.verge.enable_silent_start === true);
  const proxyGuard = signal(props.verge.enable_proxy_guard === true);
  const guardDuration = signal(String(props.verge.proxy_guard_duration ?? 30));
  const savedGuardDuration = signal(Number(props.verge.proxy_guard_duration ?? 30));
  const autoUpdateInterval = signal(String(props.verge.profile_auto_update_interval ?? 0));
  const savedAutoUpdateInterval = signal(Number(props.verge.profile_auto_update_interval ?? 0));
  const tunEnabled = signal(props.verge.enable_tun_mode === true);
  const systemError = signal("");
  const systemBusy = signal(false);
  const tunBusy = signal(false);
  const tunDialog = signal(false);
  const service = signal<ServiceState | null>(null);
  const serviceError = signal("");
  const serviceBusy = signal(false);
  const recovery = signal<ServiceRecovery | null>(null);
  const tunAdvancedOpen = signal(false);
  const tunAdvancedBusy = signal(false);
  const tunAdvancedError = signal("");
  const tunAdvanced = signal<TunAdvancedValues>(DEFAULT_TUN_ADVANCED);
  const coreMode = signal(Native.coreStatus().mode);

  const refreshCoreMode = () => coreMode.set(Native.coreStatus().mode);
  const modeTick = setInterval(refreshCoreMode, 1000);
  cleanup(() => clearInterval(modeTick));

  const refreshRecovery = async () => {
    try {
      const next = await Native.serviceRecovery();
      recovery.set(next && typeof next === "object" ? (next as ServiceRecovery) : null);
    } catch {
      recovery.set(null);
    }
  };

  const refreshService = async () => {
    try {
      const next = await Native.serviceStatus();
      service.set(next && typeof next === "object" ? (next as ServiceState) : null);
    } catch (failure) {
      serviceError.set(errorMessage(failure));
    }
    await refreshRecovery();
  };
  void refreshService();

  const syncTunFromVerge = async () => {
    try {
      const latest = parseObject(await Native.loadVerge());
      if ("enable_tun_mode" in latest) tunEnabled.set(latest.enable_tun_mode === true);
      else if (service()?.state !== "installed") tunEnabled.set(false);
    } catch {
      // Keep the signal; the service state still gates the checked switch.
    }
  };

  const runService = async (action: () => Promise<unknown>, installed = false) => {
    if (serviceBusy()) return;
    serviceBusy.set(true);
    serviceError.set("");
    try {
      await action();
      if (installed) {
        notifyEvent("clash-verge-service", t("shell.notify.serviceInstalled"));
      }
    } catch (failure) {
      serviceError.set(errorMessage(failure));
    }
    await refreshService();
    await syncTunFromVerge();
    serviceBusy.set(false);
  };

  const serviceHint = () => {
    const detail = service()?.detail ?? "";
    return detail === "" ? undefined : detail;
  };
  const serviceInstalled = () => {
    const state = service()?.state;
    return state === "installed" || state === "versionMismatch";
  };
  const serviceReady = () => service()?.state === "installed";

  const serviceValue = () => {
    const current = service();
    if (!current) return t("shell.settings.service.checking");
    if (current.state === "installed") {
      return current.version
        ? `${t("shell.settings.service.installed")} · v${current.version}`
        : t("shell.settings.service.installed");
    }
    if (current.state === "versionMismatch") {
      return current.version
        ? `${t("shell.settings.service.mismatch")} · v${current.version}`
        : t("shell.settings.service.mismatch");
    }
    return t("shell.settings.service.notInstalled");
  };
  const recoveryValue = () => {
    const current = recovery();
    if (!service()) return t("shell.settings.service.checking");
    if (!current || !current.available) return t("shell.settings.recovery.unavailable");
    return current.desiredRunning
      ? t("shell.settings.recovery.active")
      : t("shell.settings.recovery.idle");
  };
  const recoveryHint = () => {
    const detail = recovery()?.detail ?? "";
    return detail === "" ? t("shell.settings.recovery.hint") : detail;
  };

  const modeLabel = () => {
    const mode = coreMode();
    if (mode === "service") return t("shell.settings.tun.modeService");
    if (mode === "sidecar") return t("shell.settings.tun.modeSidecar");
    return t("shell.settings.tun.modeNotRunning");
  };

  const openTunAdvanced = async () => {
    tunAdvancedError.set("");
    try {
      const clash = parseObject(await Native.loadClashConfig());
      tunAdvanced.set(parseTunAdvanced(clash));
      tunAdvancedOpen.set(true);
    } catch (failure) {
      systemError.set(errorMessage(failure));
    }
  };

  const saveTunAdvanced = async () => {
    if (tunAdvancedBusy()) return;
    const { patch, problem } = buildTunAdvancedPatch(tunAdvanced());
    if (problem) {
      tunAdvancedError.set(t(TUN_PROBLEM_KEYS[problem]));
      return;
    }
    tunAdvancedBusy.set(true);
    tunAdvancedError.set("");
    try {
      await Native.patchClashConfig(JSON.stringify(patch));
      tunAdvancedOpen.set(false);
    } catch (failure) {
      tunAdvancedError.set(errorMessage(failure));
    }
    tunAdvancedBusy.set(false);
  };

  const toggleTun = async (checked: boolean) => {
    if (tunBusy() || serviceBusy() || systemBusy()) return;
    if (checked && !serviceReady()) {
      tunDialog.set(true);
      return;
    }
    tunBusy.set(true);
    systemError.set("");
    try {
      await Native.enableTunMode(checked);
      tunEnabled.set(checked);
      void refreshRecovery();
    } catch (failure) {
      systemError.set(errorMessage(failure));
    }
    tunBusy.set(false);
    refreshCoreMode();
  };

  const toggleSystem = async (
    enabled: boolean,
    apply: () => Promise<unknown>,
    update: (value: boolean) => void,
  ) => {
    if (systemBusy()) return;
    systemBusy.set(true);
    systemError.set("");
    try {
      await apply();
      update(enabled);
    } catch (failure) {
      systemError.set(errorMessage(failure));
    }
    systemBusy.set(false);
  };

  const saveVergePatch = async (
    patch: Record<string, unknown>,
    applySaved: (saved: Record<string, unknown>) => void,
  ) => {
    if (systemBusy()) return;
    systemBusy.set(true);
    systemError.set("");
    try {
      const saved = parseObject(await Native.patchVerge(JSON.stringify(patch)));
      applySaved(saved);
    } catch (failure) {
      systemError.set(errorMessage(failure));
    }
    systemBusy.set(false);
  };

  const toggleSilentStart = (checked: boolean) =>
    void saveVergePatch({ enable_silent_start: checked }, (saved) =>
      silentStart.set(
        "enable_silent_start" in saved ? saved.enable_silent_start === true : checked,
      ),
    );

  const changeProxyMode = async (value: string) => {
    if (systemBusy()) return;
    const mode = value === "pac" ? "pac" : "global";
    if (mode === proxyMode()) return;
    systemBusy.set(true);
    systemError.set("");
    try {
      await Native.setSystemProxyMode(mode);
      proxyMode.set(mode);
    } catch (failure) {
      systemError.set(errorMessage(failure));
    }
    systemBusy.set(false);
  };

  const openBypass = () => {
    bypassDraftUseDefault.set(bypassUseDefault());
    bypassDraft.set(customBypass());
    bypassError.set("");
    bypassOpen.set(true);
  };

  const restoreDefaultBypass = () => {
    bypassDraftUseDefault.set(true);
    bypassDraft.set("");
    if (bypassError()) bypassError.set("");
  };

  const saveBypass = async () => {
    if (bypassBusy()) return;
    const invalid = invalidBypassEntries(bypassDraft());
    if (invalid.length > 0) {
      bypassError.set(t("shell.settings.bypass.invalidEntry", { entry: invalid[0] }));
      return;
    }
    const normalized = normalizeBypass(bypassDraft(), bypassSeparatorValue);
    const useDefault = bypassDraftUseDefault();
    bypassBusy.set(true);
    bypassError.set("");
    try {
      await Native.setSystemProxyBypass(useDefault, normalized);
      bypassUseDefault.set(useDefault);
      customBypass.set(normalized);
      bypassOpen.set(false);
    } catch (failure) {
      bypassError.set(errorMessage(failure));
    }
    bypassBusy.set(false);
  };

  const toggleProxyGuard = (checked: boolean) =>
    void saveVergePatch({ enable_proxy_guard: checked }, (saved) =>
      proxyGuard.set("enable_proxy_guard" in saved ? saved.enable_proxy_guard === true : checked),
    );

  const commitGuardDuration = async () => {
    if (systemBusy()) return;
    const value = Number(guardDuration().trim());
    if (!Number.isInteger(value) || value < 1 || value > 86400) {
      systemError.set(t("shell.settings.guard.invalidDuration"));
      return;
    }
    if (value === savedGuardDuration()) {
      guardDuration.set(String(value));
      return;
    }
    await saveVergePatch({ proxy_guard_duration: value }, (saved) => {
      const stored =
        typeof saved.proxy_guard_duration === "number" ? saved.proxy_guard_duration : value;
      savedGuardDuration.set(stored);
      guardDuration.set(String(stored));
    });
  };

  const commitAutoUpdateInterval = async () => {
    if (systemBusy()) return;
    const text = autoUpdateInterval().trim();
    const value = Number(text);
    if (!/^\d+$/.test(text) || !Number.isInteger(value) || value < 0 || value > 10080) {
      systemError.set(t("shell.settings.autoUpdate.invalidInterval"));
      return;
    }
    if (value === savedAutoUpdateInterval()) {
      autoUpdateInterval.set(String(value));
      return;
    }
    await saveVergePatch({ profile_auto_update_interval: value }, (saved) => {
      const stored =
        typeof saved.profile_auto_update_interval === "number"
          ? saved.profile_auto_update_interval
          : value;
      savedAutoUpdateInterval.set(stored);
      autoUpdateInterval.set(String(stored));
    });
  };

  const startDisplay = () => {
    const route = routes.find((entry) => startValue(entry) === startPage()) ?? routes[0];
    return t(route.label);
  };
  const setStartPage = (path: string) => {
    startPage.set(path);
    Native.patchVerge(JSON.stringify({ start_page: path })).catch((error) =>
      console.warn(`start_page=${path} is shown but not saved: ${error}`),
    );
  };
  const languageName = () => languages().find(({ tag }) => tag === language())?.name ?? language();

  return (
    <Card testID="settings-system" title={t("settings.sections.system.title")} icon={themeSystem} tone="primary">
      <SettingGroups>
      <SettingList title={t("shell.settings.general")}>
        <SettingItem
          label={t("settings.components.verge.basic.fields.themeMode")}
          testID="setting-theme-row"
        >
          <SettingSelect
            testID="setting-theme"
            label={t("settings.components.verge.basic.fields.themeMode")}
            items={THEMES.map((entry) => ({ value: entry.mode, title: t(entry.label) }))}
            value={themeMode()}
            display={t(THEME_SCHEME[themeMode()])}
            onChange={(value) => {
              const next = THEMES.find((entry) => entry.mode === value)?.mode;
              if (next) setThemeMode(next);
            }}
          />
        </SettingItem>
        <SettingItem label={t("settings.components.verge.basic.fields.language")}>
          <SettingSelect
            testID="setting-language"
            label={t("settings.components.verge.basic.fields.language")}
            items={languages().map(({ tag, name }) => ({ value: tag, title: name }))}
            value={language()}
            display={languageName()}
            onChange={setLanguage}
          />
        </SettingItem>
        <SettingItem label={t("settings.components.verge.basic.fields.startPage")}>
          <SettingSelect
            testID="setting-start-page"
            label={t("settings.components.verge.basic.fields.startPage")}
            items={routes.map((route) => ({ value: startValue(route), title: t(route.label) }))}
            value={startPage()}
            display={startDisplay()}
            onChange={setStartPage}
          />
        </SettingItem>
        <SettingItem label={t("settings.sections.system.fields.autoLaunch")}>
          <ToggleSwitch
            testID="setting-auto-launch"
            label={t("settings.sections.system.fields.autoLaunch")}
            checked={autoLaunch()}
            disabled={systemBusy()}
            onChange={(checked) =>
              void toggleSystem(
                checked,
                () => Native.enableAutoLaunch(checked),
                (value) => autoLaunch.set(value),
              )
            }
          />
        </SettingItem>
        <SettingItem
          label={t("settings.sections.system.fields.silentStart")}
          hint={t("settings.sections.system.tooltips.silentStart")}
        >
          <ToggleSwitch
            testID="setting-silent-start"
            label={t("settings.sections.system.fields.silentStart")}
            checked={silentStart()}
            disabled={systemBusy()}
            onChange={toggleSilentStart}
          />
        </SettingItem>
        <SettingItem
          label={t("shell.settings.autoUpdate.label")}
          hint={t("shell.settings.autoUpdate.hint")}
          testID="setting-auto-update-row"
        >
          <Input
            testID="setting-profile-auto-update-interval"
            accessibilityLabel={t("shell.settings.autoUpdate.label")}
            value={autoUpdateInterval()}
            onChange={({ value }) => {
              autoUpdateInterval.set(value);
              if (systemError()) systemError.set("");
            }}
            onBlur={() => void commitAutoUpdateInterval()}
            onSubmit={() => void commitAutoUpdateInterval()}
            keyboardType="number-pad"
            autoCorrect={false}
            disabled={systemBusy()}
            class={CLASH_INPUT}
          />
        </SettingItem>
      </SettingList>
      <SettingList title={t("shell.settings.network")}>
        <SettingItem label={t("settings.sections.system.toggles.systemProxy")}>
          <ToggleSwitch
            testID="setting-system-proxy"
            label={t("settings.sections.system.toggles.systemProxy")}
            checked={systemProxy()}
            disabled={systemBusy()}
            onChange={(checked) =>
              void toggleSystem(
                checked,
                () => Native.enableSystemProxy(checked),
                (value) => systemProxy.set(value),
              )
            }
          />
        </SettingItem>
        <SettingItem
          label={t("shell.settings.proxy.mode")}
          hint={t("shell.settings.proxy.modeHint")}
          testID="setting-proxy-mode-row"
        >
          <SettingSelect
            testID="setting-proxy-mode"
            label={t("shell.settings.proxy.mode")}
            items={[
              { value: "global", title: t("shell.settings.proxy.modeGlobal") },
              { value: "pac", title: t("shell.settings.proxy.modePac") },
            ]}
            value={proxyMode()}
            display={
              proxyMode() === "pac"
                ? t("shell.settings.proxy.modePac")
                : t("shell.settings.proxy.modeGlobal")
            }
            disabled={systemBusy()}
            onChange={(value) => void changeProxyMode(value)}
          />
        </SettingItem>
        <SettingItem
          label={t("shell.settings.bypass.label")}
          hint={t("shell.settings.bypass.labelHint")}
          testID="setting-bypass-row"
        >
          <CoreButton
            testID="setting-bypass-open"
            label={t("shell.settings.edit")}
            onPress={openBypass}
          />
        </SettingItem>
        <SettingItem
          label={t("settings.modals.sysproxy.fields.proxyGuard")}
          hint={t("settings.modals.sysproxy.tooltips.proxyGuard")}
        >
          <ToggleSwitch
            testID="setting-proxy-guard"
            label={t("settings.modals.sysproxy.fields.proxyGuard")}
            checked={proxyGuard()}
            disabled={systemBusy()}
            onChange={toggleProxyGuard}
          />
        </SettingItem>
        <SettingItem label={t("settings.modals.sysproxy.fields.guardDuration")}>
          <Input
            testID="setting-proxy-guard-duration"
            accessibilityLabel={t("settings.modals.sysproxy.fields.guardDuration")}
            value={guardDuration()}
            onChange={({ value }) => {
              guardDuration.set(value);
              if (systemError()) systemError.set("");
            }}
            onBlur={() => void commitGuardDuration()}
            onSubmit={() => void commitGuardDuration()}
            keyboardType="number-pad"
            autoCorrect={false}
            disabled={systemBusy()}
            class={CLASH_INPUT}
          />
        </SettingItem>
        <SettingItem
          label={t("shell.settings.tun.label")}
          hint={t("shell.settings.tun.hint")}
          testID="setting-tun-row"
        >
          <ToggleSwitch
            testID="setting-tun"
            label={t("shell.settings.tun.label")}
            checked={tunEnabled() && serviceReady()}
            disabled={tunBusy() || serviceBusy()}
            onChange={(checked) => void toggleTun(checked)}
          />
        </SettingItem>
        <SettingItem
          label={t("shell.settings.tun.coreMode")}
          value={modeLabel()}
          testID="setting-core-mode"
        />
        <SettingItem
          label={t("shell.settings.tunAdvanced.title")}
          hint={t("shell.settings.tunAdvanced.hint")}
          testID="setting-tun-advanced-row"
        >
          <CoreButton
            testID="setting-tun-advanced-open"
            label={t("shell.settings.tunAdvanced.open")}
            onPress={() => void openTunAdvanced()}
          />
        </SettingItem>
      </SettingList>
      <SettingList title={t("shell.settings.service.group")}>
        <SettingItem
          label={t("shell.settings.service.state")}
          value={serviceValue()}
          hint={serviceHint()}
          testID="setting-service-status"
        />
        <SettingItem
          label={t("shell.settings.recovery.label")}
          value={recoveryValue()}
          hint={recoveryHint()}
          testID="setting-recovery"
        />
        <SettingItem label={t("shell.settings.service.actions")} testID="setting-service-actions">
          <View class="flex-row items-center gap-2">
            <CoreButton
              testID="setting-service-install"
              label={t("shell.settings.service.install")}
              primary
              disabled={serviceBusy()}
              onPress={() => { void runService(() => Native.installService(), true); }}
            />
            <CoreButton
              testID="setting-service-uninstall"
              label={t("shell.settings.service.uninstall")}
              disabled={serviceBusy() || !serviceInstalled()}
              onPress={() => { void runService(() => Native.uninstallService()); }}
            />
          </View>
        </SettingItem>
      </SettingList>
      </SettingGroups>
      <If when={systemError() !== ""}>
        <Text testID="setting-system-error" class="mt-3 text-xs text-destructive" style={{ numberOfLines: 3 }}>
          {systemError()}
        </Text>
      </If>
      <If when={serviceError() !== ""}>
        <Text testID="setting-service-error" class="mt-3 text-xs text-destructive" style={{ numberOfLines: 3 }}>
          {serviceError()}
        </Text>
      </If>
      <TunInstallDialog
        open={() => tunDialog()}
        busy={() => serviceBusy()}
        onClose={() => tunDialog.set(false)}
        onConfirm={() => {
          tunDialog.set(false);
          void runService(() => Native.installService(), true);
        }}
      />
      <TunAdvancedDialog
        open={() => tunAdvancedOpen()}
        busy={() => tunAdvancedBusy()}
        error={() => tunAdvancedError()}
        values={() => tunAdvanced()}
        update={(patch) => {
          tunAdvanced.set({ ...tunAdvanced(), ...patch });
          if (tunAdvancedError()) tunAdvancedError.set("");
        }}
        onClose={() => {
          if (!tunAdvancedBusy()) tunAdvancedOpen.set(false);
        }}
        onSave={() => void saveTunAdvanced()}
      />
      <BypassDialog
        open={() => bypassOpen()}
        busy={() => bypassBusy()}
        error={() => bypassError()}
        useDefault={() => bypassDraftUseDefault()}
        bypass={() => bypassDraft()}
        defaultBypass={() => defaultBypass}
        updateUseDefault={(checked) => bypassDraftUseDefault.set(checked)}
        updateBypass={(value) => {
          bypassDraft.set(value);
          if (bypassError()) bypassError.set("");
        }}
        onRestoreDefault={restoreDefaultBypass}
        onClose={() => {
          if (!bypassBusy()) bypassOpen.set(false);
        }}
        onSave={() => void saveBypass()}
      />
    </Card>
  );
}

function CoreCard(props: { info: AppInfo; corePath: string }) {
  const status = signal(Native.coreStatus());
  const installed = signal("");
  const failure = signal("");
  const busy = signal(false);

  const refresh = () => status.set(Native.coreStatus());
  const tick = setInterval(refresh, 1000);
  cleanup(() => clearInterval(tick));

  const readInstalled = async () => {
    try {
      installed.set(await Native.coreVersion());
    } catch {
      installed.set("");
    }
  };
  readInstalled();

  const run = async (action: () => Promise<unknown>) => {
    busy.set(true);
    failure.set("");
    try {
      await action();
    } catch (error) {
      failure.set(String(error));
    }
    busy.set(false);
    refresh();
  };

  const running = () => status().mode !== "notRunning";
  const statusLabel = () =>
    status().mode === "service"
      ? t("shell.core.serviceMode")
      : running()
        ? t("shell.core.running")
        : t("shell.core.notRunning");
  const error = () => failure() || status().lastError;

  return (
    <Card
      testID="settings-core"
      title={t("settings.sections.clash.title")}
      icon={router}
      tone="info"
      action={
        <Chip
          label={statusLabel()}
          tone={running() ? "primary" : "neutral"}
        />
      }
    >
      <SettingGroups>
        <SettingList title={t("shell.core.title")}>
          <SettingItem label={t("shell.core.path")} value={props.corePath || "—"} />
          <SettingItem
            label={t("shell.core.version")}
            value={(running() ? status().version : installed()) || "—"}
          />
          <If when={running()}>
            <SettingItem label={t("shell.core.pid")} value={String(status().pid)} />
          </If>
          <SettingItem
            label={t("settings.sections.clash.form.fields.clashCore")}
            value={props.info.clashCore}
          />
          <SettingItem label={t("shell.settings.coreActions")} testID="core-actions">
            <View class="flex-row items-center gap-2">
              <CoreButton
                label={t("shell.core.start")}
                primary
                disabled={busy() || running()}
                onPress={() => void run(() => Native.coreStart())}
              />
              <CoreButton
                label={t("shell.core.restart")}
                disabled={busy() || !running()}
                onPress={() => void run(() => Native.coreRestart())}
              />
              <CoreButton
                label={t("shell.core.stop")}
                disabled={busy() || !running()}
                onPress={() => void run(() => Native.coreStop())}
              />
            </View>
          </SettingItem>
          <SettingItem label={t("shell.core.download")} hint={t("shell.core.downloadHint")}>
            <CoreButton
              label={t("shell.settings.download")}
              disabled={busy()}
              onPress={() =>
                void run(async () => {
                  installed.set(await Native.coreDownload());
                })
              }
            />
          </SettingItem>
        </SettingList>

        <If when={error() !== ""}>
          <Text class="text-xs text-destructive" style={{ numberOfLines: 3 }}>
            {error()}
          </Text>
        </If>
      </SettingGroups>
    </Card>
  );
}

function ClashConfigCard(props: { verge: Record<string, unknown>; initial: ClashConfig }) {
  const initial = props.initial;
  const config = signal(initial);
  const userVerge = signal(props.verge);
  const portText = signal(String(initial["mixed-port"] ?? ""));
  const controllerAddress = signal(String(initial["external-controller"] ?? ""));
  const controllerSecret = signal(String(initial["secret"] ?? ""));
  const error = signal("");
  const busy = signal(false);
  const geoBusy = signal(false);
  const geoMessage = signal("");
  const geoError = signal("");

  const updateGeo = async () => {
    if (busy() || geoBusy()) return;
    geoBusy.set(true);
    geoMessage.set("");
    geoError.set("");
    try {
      await Native.updateGeoData();
      geoMessage.set(t("settings.feedback.notifications.clash.geoDataUpdated"));
    } catch (failure) {
      geoError.set(errorMessage(failure));
    }
    geoBusy.set(false);
  };

  const portValue = () => Number(portText().trim());
  const logLevel = () => String(config()["log-level"] ?? "info");
  const allowLan = () => config()["allow-lan"] === true;
  const ipv6 = () => config()["ipv6"] !== false;
  const unifiedDelay = () => config()["unified-delay"] !== false;
  const dnsEnabled = () => {
    const dns = config()["dns"];
    return (
      !!dns &&
      typeof dns === "object" &&
      !Array.isArray(dns) &&
      (dns as Record<string, unknown>).enable === true
    );
  };
  const externalEnabled = () => userVerge()["enable_external_controller"] === true;

  const commit = async (patch: Record<string, unknown>) => {
    if (busy()) return;
    busy.set(true);
    error.set("");
    try {
      const updated = await Native.patchClashConfig(JSON.stringify(patch));
      const next = parseObject(updated);
      config.set(next);
      if ("mixed-port" in patch) portText.set(String(next["mixed-port"] ?? ""));
      if ("external-controller" in patch && typeof next["external-controller"] === "string") {
        controllerAddress.set(next["external-controller"] as string);
      }
    } catch (failure) {
      error.set(errorMessage(failure));
    }
    busy.set(false);
  };

  const commitPort = async () => {
    if (busy()) return;
    const value = portValue();
    if (!Number.isInteger(value) || value < 1 || value > 65535) {
      error.set(t("settings.modals.clashPort.messages.invalidPort"));
      return;
    }
    if (value === config()["mixed-port"]) return;
    await commit({ "mixed-port": value });
  };

  const toggleDns = async (checked: boolean) => {
    if (busy()) return;
    busy.set(true);
    error.set("");
    try {
      const patch = checked ? parseObject(Native.dnsTemplate()) : { dns: null };
      const updated = parseObject(await Native.patchClashConfig(JSON.stringify(patch)));
      config.set(updated);
    } catch (failure) {
      error.set(errorMessage(failure));
    }
    busy.set(false);
  };

  const setExternalController = async (enabled: boolean) => {
    if (busy()) return;
    busy.set(true);
    error.set("");
    try {
      if (enabled) {
        const address = controllerAddress().trim();
        const secret = controllerSecret().trim();
        if (!address) {
          error.set(t("settings.sections.externalController.messages.addressRequired"));
          busy.set(false);
          return;
        }
        if (!secret) {
          error.set(t("settings.sections.externalController.messages.secretRequired"));
          busy.set(false);
          return;
        }
        const saved = parseObject(await Native.patchVerge(JSON.stringify({ enable_external_controller: true })));
        userVerge.set({ ...userVerge(), ...saved, enable_external_controller: true });
        try {
          const updated = parseObject(
            await Native.patchClashConfig(JSON.stringify({ "external-controller": address, secret })),
          );
          config.set(updated);
          if (typeof updated["external-controller"] === "string") {
            controllerAddress.set(updated["external-controller"] as string);
          }
        } catch (failure) {
          try {
            const reverted = parseObject(
              await Native.patchVerge(JSON.stringify({ enable_external_controller: false })),
            );
            userVerge.set({ ...userVerge(), ...reverted, enable_external_controller: false });
          } catch {
            // Keep the original failure; the next status refresh shows the saved switch.
          }
          throw failure;
        }
      } else {
        const saved = parseObject(await Native.patchVerge(JSON.stringify({ enable_external_controller: false })));
        userVerge.set({ ...userVerge(), ...saved, enable_external_controller: false });
        const updated = parseObject(await Native.patchClashConfig(JSON.stringify({ "external-controller": "" })));
        config.set(updated);
        controllerAddress.set("");
      }
    } catch (failure) {
      error.set(errorMessage(failure));
    }
    busy.set(false);
  };

  const commitController = async () => {
    if (busy() || !externalEnabled()) return;
    const address = controllerAddress().trim();
    const secret = controllerSecret().trim();
    if (!address) {
      error.set(t("settings.sections.externalController.messages.addressRequired"));
      return;
    }
    if (!secret) {
      error.set(t("settings.sections.externalController.messages.secretRequired"));
      return;
    }
    await commit({ "external-controller": address, secret });
  };

  return (
    <Card
      testID="settings-clash-config"
      title={t("shell.settings.clashConfig")}
      icon={settingsIcon}
      tone="secondary"
    >
      <SettingGroups>
        <SettingList>
          <SettingItem
            label={t("settings.modals.clashPort.fields.mixed")}
            hint={t("shell.settings.clash.portHint")}
          >
            <Input
              testID="clash-mixed-port"
              accessibilityLabel={t("settings.modals.clashPort.fields.mixed")}
              value={portText()}
              onChange={({ value }) => {
                portText.set(value);
                if (error()) error.set("");
              }}
              onBlur={() => void commitPort()}
              onSubmit={() => void commitPort()}
              keyboardType="number-pad"
              autoCorrect={false}
              disabled={busy()}
              class={CLASH_INPUT}
            />
          </SettingItem>
          <SettingItem label={t("settings.sections.clash.form.fields.logLevel")}>
            <SettingSelect
              testID="clash-log-level"
              label={t("settings.sections.clash.form.fields.logLevel")}
              items={LOG_LEVELS.map((level) => ({ value: level, title: level }))}
              value={logLevel()}
              display={logLevel()}
              disabled={busy()}
              onChange={(value) => void commit({ "log-level": value })}
            />
          </SettingItem>
          <SettingItem label={t("settings.sections.clash.form.fields.allowLan")}>
            <ToggleSwitch
              testID="clash-allow-lan"
              label={t("settings.sections.clash.form.fields.allowLan")}
              checked={allowLan()}
              disabled={busy()}
              onChange={(checked) => void commit({ "allow-lan": checked })}
            />
          </SettingItem>
          <SettingItem label={t("settings.sections.clash.form.fields.ipv6")}>
            <ToggleSwitch
              testID="clash-ipv6"
              label={t("settings.sections.clash.form.fields.ipv6")}
              checked={ipv6()}
              disabled={busy()}
              onChange={(checked) => void commit({ ipv6: checked })}
            />
          </SettingItem>
          <SettingItem label={t("settings.sections.clash.form.fields.unifiedDelay")}>
            <ToggleSwitch
              testID="clash-unified-delay"
              label={t("settings.sections.clash.form.fields.unifiedDelay")}
              checked={unifiedDelay()}
              disabled={busy()}
              onChange={(checked) => void commit({ "unified-delay": checked })}
            />
          </SettingItem>
          <SettingItem
            label={t("settings.sections.clash.form.fields.dnsOverwrite")}
            hint={t("shell.settings.dns.hint")}
          >
            <ToggleSwitch
              testID="clash-dns-overwrite"
              label={t("settings.sections.clash.form.fields.dnsOverwrite")}
              checked={dnsEnabled()}
              disabled={busy()}
              onChange={(checked) => void toggleDns(checked)}
            />
          </SettingItem>
          <SettingItem label={t("settings.sections.externalController.fields.enable")}>
            <ToggleSwitch
              testID="clash-external-controller"
              label={t("settings.sections.externalController.fields.enable")}
              checked={externalEnabled()}
              disabled={busy()}
              onChange={(checked) => void setExternalController(checked)}
            />
          </SettingItem>
          <SettingItem label={t("settings.sections.externalController.fields.address")}>
            <Input
              testID="clash-controller-address"
              accessibilityLabel={t("settings.sections.externalController.fields.address")}
              value={controllerAddress()}
              onChange={({ value }) => controllerAddress.set(value)}
              onBlur={() => void commitController()}
              onSubmit={() => void commitController()}
              placeholder={t("settings.sections.externalController.placeholders.address")}
              autoCorrect={false}
              autoCapitalize="none"
              disabled={busy() || !externalEnabled()}
              class={CLASH_INPUT}
            />
          </SettingItem>
          <SettingItem label={t("settings.sections.externalController.fields.secret")}>
            <Input
              testID="clash-controller-secret"
              accessibilityLabel={t("settings.sections.externalController.fields.secret")}
              value={controllerSecret()}
              onChange={({ value }) => controllerSecret.set(value)}
              onBlur={() => void commitController()}
              onSubmit={() => void commitController()}
              placeholder={t("settings.sections.externalController.placeholders.secret")}
              autoCorrect={false}
              autoCapitalize="none"
              disabled={busy() || !externalEnabled()}
              class={CLASH_INPUT}
            />
          </SettingItem>
          <SettingItem
            label={t("settings.sections.clash.form.fields.updateGeoData")}
            hint={t("shell.settings.geoData.hint")}
            testID="clash-geo-row"
          >
            <CoreButton
              testID="clash-update-geo"
              label={geoBusy() ? t("shell.settings.geoData.updating") : t("settings.sections.clash.form.fields.updateGeoData")}
              primary
              disabled={busy() || geoBusy()}
              onPress={() => void updateGeo()}
            />
          </SettingItem>
        </SettingList>

        <If when={geoMessage() !== ""}>
          <Text testID="clash-geo-success" class="text-xs text-success" style={{ numberOfLines: 2 }}>
            {geoMessage()}
          </Text>
        </If>
        <If when={geoError() !== ""}>
          <Text testID="clash-geo-error" class="text-xs text-destructive" style={{ numberOfLines: 3 }}>
            {geoError()}
          </Text>
        </If>
        <If when={error() !== ""}>
          <Text testID="clash-config-error" class="text-xs text-destructive" style={{ numberOfLines: 3 }}>
            {error()}
          </Text>
        </If>
      </SettingGroups>
    </Card>
  );
}

function DisplayCard(props: { verge: Record<string, unknown> }) {
  const hotkeyOpen = signal(false);
  const hotkeyEnabled = signal(props.verge.enable_global_hotkey !== false);
  const savedHotkeys = signal<Record<string, string>>(parseHotkeys(props.verge.hotkeys));
  const hotkeyMap = signal<Record<string, string>>(parseHotkeys(props.verge.hotkeys));
  const hotkeyError = signal("");
  const hotkeyBusy = signal(false);

  const setHotkey = (id: string, value: string) =>
    hotkeyMap.update((map) => ({ ...map, [id]: value }));

  const saveHotkeys = async () => {
    if (hotkeyBusy()) return;
    hotkeyBusy.set(true);
    hotkeyError.set("");
    try {
      const hotkeys = formatHotkeys(hotkeyMap());
      const saved = parseObject(
        await Native.patchVerge(
          JSON.stringify({ hotkeys, enable_global_hotkey: hotkeyEnabled() }),
        ),
      );
      hotkeyEnabled.set(saved.enable_global_hotkey !== false);
      const map = parseHotkeys("hotkeys" in saved ? saved.hotkeys : hotkeys);
      savedHotkeys.set(map);
      hotkeyMap.set(map);
      hotkeysVersion.set(hotkeysVersion() + 1);
      hotkeyOpen.set(false);
    } catch (failure) {
      hotkeyError.set(errorMessage(failure));
    }
    hotkeyBusy.set(false);
  };

  return (
    <Card
      testID="settings-verge-basic"
      title={t("settings.components.verge.basic.title")}
      icon={developerBoard}
      tone="success"
    >
      <SettingGroups>
        <SettingList title={t("shell.settings.display")}>
          <SettingItem label={t("shell.settings.memoryUsage")}>
            <ToggleSwitch
              testID="setting-memory"
              label={t("shell.settings.memoryUsage")}
              checked={memoryUsage()}
              onChange={setMemoryUsage}
            />
          </SettingItem>
          <SettingItem label={t("shell.settings.trafficGraph")}>
            <ToggleSwitch
              testID="setting-traffic-graph"
              label={t("shell.settings.trafficGraph")}
              checked={trafficGraph()}
              onChange={setTrafficGraph}
            />
          </SettingItem>
        </SettingList>
        <SettingList title={t("shell.settings.hotkeys")}>
          <SettingItem
            label={t("settings.components.verge.basic.fields.hotkeySetting")}
            hint={t("shell.settings.hotkey.hint")}
          >
            <CoreButton
              testID="setting-hotkey-open"
              label={t("shell.settings.edit")}
              onPress={() => {
                hotkeyError.set("");
                hotkeyMap.set(savedHotkeys());
                hotkeyOpen.set(true);
              }}
            />
          </SettingItem>
        </SettingList>
      </SettingGroups>
      <Dialog
        testID="hotkey-dialog"
        open={hotkeyOpen()}
        animation="fade"
        accessibilityLabel={t("settings.modals.hotkey.title")}
        onOpenChange={(event) => {
          if (!event.open) hotkeyOpen.set(false);
        }}
        backdropClass="bg-black/40"
        class="m-auto w-[470px] gap-3 rounded-2xl bg-card p-5"
      >
        <Text class="text-lg font-medium text-card-foreground">
          {t("settings.modals.hotkey.title")}
        </Text>
        <View class="flex-row items-center justify-between gap-3 border-b border-border pb-2">
          <Text class="text-sm text-card-foreground">
            {t("settings.modals.hotkey.toggles.enableGlobal")}
          </Text>
          <ToggleSwitch
            testID="hotkey-enable-global"
            label={t("settings.modals.hotkey.toggles.enableGlobal")}
            checked={hotkeyEnabled()}
            disabled={hotkeyBusy()}
            onChange={(checked) => hotkeyEnabled.set(checked)}
          />
        </View>
        <View class="gap-2">
          <Each of={HOTKEY_FUNCTIONS}>
            {(entry) => (
              <View class="flex-row items-center gap-3">
                <Text class="flex-1 text-sm text-card-foreground" style={{ numberOfLines: 1 }}>
                  {t(entry().label)}
                </Text>
                <Input
                  testID={`hotkey-${entry().id}`}
                  accessibilityLabel={t(entry().label)}
                  value={hotkeyMap()[entry().id] ?? ""}
                  onChange={({ value }) => setHotkey(entry().id, value)}
                  placeholder={t("shell.settings.hotkey.placeholder")}
                  autoCorrect={false}
                  autoCapitalize="none"
                  disabled={hotkeyBusy()}
                  class={CLASH_INPUT}
                />
              </View>
            )}
          </Each>
        </View>
        <If when={hotkeyError() !== ""}>
          <Text testID="hotkey-error" class="text-xs text-destructive" style={{ numberOfLines: 3 }}>
            {hotkeyError()}
          </Text>
        </If>
        <View class="flex-row justify-end gap-2">
          <Button
            testID="hotkey-cancel"
            disabled={hotkeyBusy()}
            onPress={() => hotkeyOpen.set(false)}
            class="h-8 flex-row items-center rounded-lg border border-border px-3 hover:bg-foreground/4 active:bg-foreground/8 disabled:opacity-50"
          >
            <Text class="text-sm text-card-foreground">{t("shared.actions.cancel")}</Text>
          </Button>
          <Button
            testID="hotkey-save"
            disabled={hotkeyBusy()}
            onPress={() => void saveHotkeys()}
            class="h-8 flex-row items-center rounded-lg border border-primary bg-primary px-3 hover:bg-primary/90 active:bg-primary/80 disabled:opacity-50"
          >
            <Text class="text-sm font-medium text-primary-foreground">
              {t("shared.actions.save")}
            </Text>
          </Button>
        </View>
      </Dialog>
    </Card>
  );
}

type WebdavEntry = Awaited<ReturnType<typeof Native.webdavList>>[number];

function formatWebdavSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

function AboutCard(props: {
  info: AppInfo;
  verge: Record<string, unknown>;
  corePath: string;
  systemLanguage: string;
}) {
  const backupBusy = signal(false);
  const backupMessage = signal("");
  const backupError = signal("");
  const restorePath = signal("");
  const webdavUrl = signal(
    typeof props.verge.webdav_url === "string" ? props.verge.webdav_url : "",
  );
  const webdavUsername = signal(
    typeof props.verge.webdav_username === "string" ? props.verge.webdav_username : "",
  );
  const webdavPassword = signal(
    typeof props.verge.webdav_password === "string" ? props.verge.webdav_password : "",
  );
  const webdavBusy = signal(false);
  const webdavMessage = signal("");
  const webdavError = signal("");
  const remoteFiles = signal<WebdavEntry[]>([]);
  const remoteOpen = signal(false);
  const selectedRemote = signal("");
  const licensesOpen = signal(false);
  const licensesText = signal("");

  const webdavValues = () => ({
    url: webdavUrl().trim(),
    username: webdavUsername().trim(),
    password: webdavPassword(),
  });

  const webdavProblem = () => {
    const { url, username, password } = webdavValues();
    if (!url) return t("settings.modals.backup.messages.webdavUrlRequired");
    if (!/^https?:\/\/[^\s/]+/i.test(url)) {
      return t("settings.modals.backup.messages.invalidWebdavUrl");
    }
    if (!username) return t("settings.modals.backup.messages.usernameRequired");
    if (!password) return t("settings.modals.backup.messages.passwordRequired");
    return "";
  };

  const runWebdav = async (action: () => Promise<void>) => {
    if (webdavBusy()) return;
    webdavBusy.set(true);
    webdavMessage.set("");
    webdavError.set("");
    try {
      await action();
    } catch (failure) {
      webdavError.set(errorMessage(failure));
    }
    webdavBusy.set(false);
  };

  const persistWebdav = async () => {
    const { url, username, password } = webdavValues();
    await Native.patchVerge(
      JSON.stringify({ webdav_url: url, webdav_username: username, webdav_password: password }),
    );
  };

  const rejectWebdav = (problem: string) => {
    webdavMessage.set("");
    webdavError.set(problem);
  };

  const saveWebdav = async () => {
    const problem = webdavProblem();
    if (problem) return rejectWebdav(problem);
    await runWebdav(async () => {
      await persistWebdav();
      webdavMessage.set(t("settings.modals.backup.messages.webdavConfigSaved"));
    });
  };

  const testWebdav = async () => {
    const problem = webdavProblem();
    if (problem) return rejectWebdav(problem);
    await runWebdav(async () => {
      const { url, username, password } = webdavValues();
      await Native.webdavTest(url, username, password);
      webdavMessage.set(t("shell.settings.webdav.testSuccess"));
    });
  };

  const backupWebdav = async () => {
    const problem = webdavProblem();
    if (problem) return rejectWebdav(problem);
    await runWebdav(async () => {
      await persistWebdav();
      const filename = await Native.webdavBackup();
      webdavMessage.set(`${t("shell.settings.webdav.backupSuccess")}: ${filename}`);
    });
  };

  const openRemoteRestore = async () => {
    const problem = webdavProblem();
    if (problem) return rejectWebdav(problem);
    await runWebdav(async () => {
      await persistWebdav();
      const files = await Native.webdavList();
      const list = Array.isArray(files) ? files : [];
      remoteFiles.set(list);
      selectedRemote.set("");
      remoteOpen.set(true);
    });
  };

  const restoreWebdav = async () => {
    const filename = selectedRemote();
    if (!filename) return;
    await runWebdav(async () => {
      await Native.webdavRestore(filename);
      remoteOpen.set(false);
      webdavMessage.set(t("shell.settings.webdav.restoreSuccess"));
    });
  };

  const exportBackup = async () => {
    if (backupBusy()) return;
    backupBusy.set(true);
    backupMessage.set("");
    backupError.set("");
    try {
      const path = await Native.pickBackupSavePath();
      if (path) {
        await Native.exportBackup(path);
        backupMessage.set(`${t("shell.settings.backup.exported")}: ${path}`);
      }
    } catch (failure) {
      backupError.set(errorMessage(failure));
    }
    backupBusy.set(false);
  };

  const chooseRestore = async () => {
    if (backupBusy()) return;
    backupBusy.set(true);
    backupMessage.set("");
    backupError.set("");
    try {
      const path = await Native.pickBackupFile();
      if (path) restorePath.set(path);
    } catch (failure) {
      backupError.set(errorMessage(failure));
    }
    backupBusy.set(false);
  };

  const restoreBackup = async () => {
    const path = restorePath();
    restorePath.set("");
    if (!path || backupBusy()) return;
    backupBusy.set(true);
    backupMessage.set("");
    backupError.set("");
    try {
      await Native.importBackup(path);
      backupMessage.set(t("settings.modals.backup.messages.localBackupImported"));
    } catch (failure) {
      backupError.set(errorMessage(failure));
    }
    backupBusy.set(false);
  };

  return (
    <Card
      testID="settings-about"
      title={t("settings.components.verge.advanced.title")}
      icon={infoIcon}
      tone="warning"
    >
      <SettingList title={t("shell.settings.about")}>
        <SettingItem label={t("shell.native.version")} value={Native.version()} />
        <SettingItem label={t("shell.native.systemLanguage")} value={props.systemLanguage || "—"} />
        <SettingItem label={t("shell.native.upstream")} value={Native.upstream()} />
        <SettingItem label={t("shell.native.dataDir")} value={props.info.dataDir || "—"} />
        <SettingItem label={t("shell.core.path")} value={props.corePath || "—"} />
        <SettingItem label={t("shell.settings.thirdPartyLicenses")}>
          <CoreButton
            testID="third-party-licenses"
            label={t("shell.settings.thirdPartyLicenses")}
            onPress={() => {
              licensesText.set(Native.thirdPartyNotices());
              licensesOpen.set(true);
            }}
          />
        </SettingItem>
      </SettingList>
      <View class="mt-2">
        <SettingList title={t("shell.settings.backup")}>
          <SettingItem
            label={t("settings.components.verge.advanced.fields.backupSetting")}
            hint={t("shell.settings.backup.hint")}
          >
            <View class="flex-row items-center gap-2">
              <CoreButton
                testID="backup-export"
                label={t("settings.modals.backup.actions.exportBackup")}
                disabled={backupBusy()}
                onPress={() => void exportBackup()}
              />
              <CoreButton
                testID="backup-import"
                label={t("settings.modals.backup.actions.importBackup")}
                disabled={backupBusy()}
                onPress={() => void chooseRestore()}
              />
            </View>
          </SettingItem>
        </SettingList>
      </View>
      <If when={backupMessage() !== ""}>
        <Text testID="backup-message" class="mt-3 text-xs text-primary" style={{ numberOfLines: 2 }}>
          {backupMessage()}
        </Text>
      </If>
      <If when={backupError() !== ""}>
        <Text testID="backup-error" class="mt-3 text-xs text-destructive" style={{ numberOfLines: 3 }}>
          {backupError()}
        </Text>
      </If>
      <Dialog
        testID="backup-restore-dialog"
        open={restorePath() !== ""}
        animation="fade"
        accessibilityLabel={t("settings.modals.backup.messages.confirmRestore")}
        onOpenChange={(event) => {
          if (!event.open) restorePath.set("");
        }}
        backdropClass="bg-black/40"
        class="m-auto w-[420px] gap-3 rounded-2xl bg-card p-5"
      >
        <Text class="text-lg font-medium text-card-foreground">
          {t("settings.modals.backup.actions.restore")}
        </Text>
        <Text class="text-sm text-muted-foreground">
          {t("settings.modals.backup.messages.confirmRestore")}
        </Text>
        <Text class="text-xs text-muted-foreground" style={{ numberOfLines: 2 }}>
          {restorePath()}
        </Text>
        <View class="flex-row justify-end gap-2">
          <Button
            testID="backup-restore-cancel"
            disabled={backupBusy()}
            onPress={() => restorePath.set("")}
            class="h-8 flex-row items-center rounded-lg border border-border px-3 hover:bg-foreground/4 active:bg-foreground/8 disabled:opacity-50"
          >
            <Text class="text-sm text-card-foreground">{t("shared.actions.cancel")}</Text>
          </Button>
          <Button
            testID="backup-restore-confirm"
            disabled={backupBusy()}
            onPress={() => void restoreBackup()}
            class="h-8 flex-row items-center rounded-lg border border-primary bg-primary px-3 hover:bg-primary/90 active:bg-primary/80 disabled:opacity-50"
          >
            <Text class="text-sm font-medium text-primary-foreground">
              {t("settings.modals.backup.actions.restore")}
            </Text>
          </Button>
        </View>
      </Dialog>
      <Dialog
        testID="third-party-licenses-dialog"
        open={licensesOpen()}
        animation="fade"
        accessibilityLabel={t("shell.settings.thirdPartyLicenses")}
        onOpenChange={(event) => {
          if (!event.open) licensesOpen.set(false);
        }}
        backdropClass="bg-black/40"
        class="m-auto w-[620px] gap-3 rounded-2xl bg-card p-5"
      >
        <Text class="text-lg font-medium text-card-foreground">
          {t("shell.settings.thirdPartyLicenses")}
        </Text>
        <Scroll class="max-h-[420px] rounded-lg bg-background p-3">
          <Text
            testID="third-party-licenses-text"
            class="font-mono text-xs leading-5 text-card-foreground"
          >
            {licensesText()}
          </Text>
        </Scroll>
        <View class="flex-row justify-end">
          <Button
            testID="third-party-licenses-close"
            onPress={() => licensesOpen.set(false)}
            class="h-8 flex-row items-center rounded-lg border border-border px-3 hover:bg-foreground/4 active:bg-foreground/8"
          >
            <Text class="text-sm text-card-foreground">{t("shared.actions.close")}</Text>
          </Button>
        </View>
      </Dialog>
      <View class="mt-2 gap-2">
        <SettingList title={t("shell.settings.webdav")}>
          <SettingItem
            label={t("settings.modals.backup.fields.webdavUrl")}
            hint={t("shell.settings.webdav.hint")}
          >
            <Input
              testID="webdav-url"
              accessibilityLabel={t("settings.modals.backup.fields.webdavUrl")}
              value={webdavUrl()}
              onChange={({ value }) => webdavUrl.set(value)}
              placeholder="https://dav.example.com/webdav"
              autoCorrect={false}
              autoCapitalize="none"
              disabled={webdavBusy()}
              class="h-8 w-[200px] rounded-lg border border-foreground/23 bg-background px-2.5 text-sm text-card-foreground placeholder:text-muted-foreground focus:border-primary disabled:opacity-50"
            />
          </SettingItem>
          <SettingItem label={t("settings.modals.backup.fields.username")}>
            <Input
              testID="webdav-username"
              accessibilityLabel={t("settings.modals.backup.fields.username")}
              value={webdavUsername()}
              onChange={({ value }) => webdavUsername.set(value)}
              autoCorrect={false}
              autoCapitalize="none"
              disabled={webdavBusy()}
              class="h-8 w-[200px] rounded-lg border border-foreground/23 bg-background px-2.5 text-sm text-card-foreground placeholder:text-muted-foreground focus:border-primary disabled:opacity-50"
            />
          </SettingItem>
          <SettingItem label={t("shared.labels.password")}>
            <Input
              testID="webdav-password"
              accessibilityLabel={t("shared.labels.password")}
              masked
              value={webdavPassword()}
              onChange={({ value }) => webdavPassword.set(value)}
              autoCorrect={false}
              autoCapitalize="none"
              disabled={webdavBusy()}
              class="h-8 w-[200px] rounded-lg border border-foreground/23 bg-background px-2.5 text-sm text-card-foreground placeholder:text-muted-foreground focus:border-primary disabled:opacity-50"
            />
          </SettingItem>
        </SettingList>
        <View class="flex-row flex-wrap items-center gap-2 pt-1">
          <CoreButton
            testID="webdav-save"
            label={t("shared.actions.save")}
            disabled={webdavBusy()}
            onPress={() => void saveWebdav()}
          />
          <CoreButton
            testID="webdav-test"
            label={t("shell.settings.webdav.test")}
            disabled={webdavBusy()}
            onPress={() => void testWebdav()}
          />
          <CoreButton
            testID="webdav-backup"
            label={t("shell.settings.webdav.backup")}
            disabled={webdavBusy()}
            onPress={() => void backupWebdav()}
          />
          <CoreButton
            testID="webdav-restore"
            label={t("shell.settings.webdav.restore")}
            disabled={webdavBusy()}
            onPress={() => void openRemoteRestore()}
          />
        </View>
        <If when={webdavMessage() !== ""}>
          <Text testID="webdav-message" class="text-xs text-primary" style={{ numberOfLines: 2 }}>
            {webdavMessage()}
          </Text>
        </If>
        <If when={webdavError() !== ""}>
          <Text testID="webdav-error" class="text-xs text-destructive" style={{ numberOfLines: 3 }}>
            {webdavError()}
          </Text>
        </If>
      </View>
      <Dialog
        testID="webdav-restore-dialog"
        open={remoteOpen()}
        animation="fade"
        accessibilityLabel={t("shell.settings.webdav.restoreListTitle")}
        onOpenChange={(event) => {
          if (!event.open) remoteOpen.set(false);
        }}
        backdropClass="bg-black/40"
        class="m-auto w-[460px] gap-3 rounded-2xl bg-card p-5"
      >
        <Text class="text-lg font-medium text-card-foreground">
          {t("shell.settings.webdav.restoreListTitle")}
        </Text>
        <If when={remoteFiles().length === 0}>
          <Text testID="webdav-no-backups" class="text-sm text-muted-foreground">
            {t("shell.settings.webdav.noBackups")}
          </Text>
        </If>
        <Scroll class="max-h-[280px] gap-1">
          <Each of={remoteFiles()} key={(file) => file.filename}>
            {(file, index) => (
              <Button
                testID={`webdav-file-${index()}`}
                accessibilityLabel={file().filename}
                onPress={() => selectedRemote.set(file().filename)}
                class={`flex-row items-center justify-between gap-3 rounded-lg border px-3 py-2 ${
                  selectedRemote() === file().filename
                    ? "border-primary bg-primary/10"
                    : "border-border hover:bg-foreground/4"
                }`}
              >
                <View class="min-w-0 flex-1">
                  <Text class="text-sm text-card-foreground" style={{ numberOfLines: 1 }}>
                    {file().filename}
                  </Text>
                  <Text class="text-xs text-muted-foreground" style={{ numberOfLines: 1 }}>
                    {[file().lastModified, formatWebdavSize(file().contentLength)]
                      .filter(Boolean)
                      .join(" · ")}
                  </Text>
                </View>
              </Button>
            )}
          </Each>
        </Scroll>
        <If when={webdavError() !== ""}>
          <Text testID="webdav-dialog-error" class="text-xs text-destructive" style={{ numberOfLines: 3 }}>
            {webdavError()}
          </Text>
        </If>
        <View class="flex-row justify-end gap-2">
          <Button
            testID="webdav-restore-cancel"
            disabled={webdavBusy()}
            onPress={() => remoteOpen.set(false)}
            class="h-8 flex-row items-center rounded-lg border border-border px-3 hover:bg-foreground/4 active:bg-foreground/8 disabled:opacity-50"
          >
            <Text class="text-sm text-card-foreground">{t("shared.actions.cancel")}</Text>
          </Button>
          <Button
            testID="webdav-restore-confirm"
            disabled={webdavBusy() || selectedRemote() === ""}
            onPress={() => void restoreWebdav()}
            class="h-8 flex-row items-center rounded-lg border border-primary bg-primary px-3 hover:bg-primary/90 active:bg-primary/80 disabled:opacity-50"
          >
            <Text class="text-sm font-medium text-primary-foreground">
              {t("settings.modals.backup.actions.restore")}
            </Text>
          </Button>
        </View>
      </Dialog>
    </Card>
  );
}

type SettingsData = {
  info: AppInfo;
  verge: Record<string, unknown>;
  clash: ClashConfig;
  corePath: string;
  systemLanguage: string;
};

function SettingsSkeleton() {
  return (
    <View testID="settings-loading" class="flex-row items-start gap-3">
      <View class="flex-1 gap-3">
        <View class="h-72 rounded-xl border border-border bg-card" />
        <View class="h-56 rounded-xl border border-border bg-card" />
      </View>
      <View class="flex-1 gap-3">
        <View class="h-64 rounded-xl border border-border bg-card" />
        <View class="h-48 rounded-xl border border-border bg-card" />
        <View class="h-56 rounded-xl border border-border bg-card" />
      </View>
    </View>
  );
}

const EMPTY_SETTINGS_DATA: SettingsData = {
  info: {
    dataDir: "",
    profilesDir: "",
    logsDir: "",
    runtimeConfig: "",
    mixedPort: 0,
    externalController: "",
    secret: null,
    clashCore: "",
    logLevel: "",
  },
  verge: {},
  clash: {},
  corePath: "",
  systemLanguage: "",
};

export function SettingsPage() {
  const data = signal<SettingsData>(EMPTY_SETTINGS_DATA);
  const ready = signal(false);
  const failure = signal("");
  let active = true;

  const load = async () => {
    try {
      const [info, verge, clash, corePath, systemLanguage] = await Promise.all([
        Native.loadAppInfo(),
        Native.loadVerge(),
        Native.loadClashConfig(),
        Native.loadCorePath(),
        Native.loadSystemLanguage(),
      ]);
      if (!active) return;
      data.set({
        info,
        verge: parseObject(verge),
        clash: parseObject(clash),
        corePath,
        systemLanguage,
      });
      ready.set(true);
    } catch (error) {
      if (active) failure.set(error instanceof Error ? error.message : String(error));
    }
  };
  const timer = setTimeout(() => void load(), 0);
  cleanup(() => {
    active = false;
    clearTimeout(timer);
  });

  return (
    <If
      when={ready()}
      else={
        <View class="gap-3">
          <SettingsSkeleton />
          <If when={failure() !== ""}>
            <Text class="text-xs text-destructive" style={{ numberOfLines: 3 }}>
              {failure()}
            </Text>
          </If>
        </View>
      }
    >
      <View class="flex-row items-start gap-3">
        <View class="flex-1 gap-3">
          <SystemCard verge={data().verge} />
          <CoreCard info={data().info} corePath={data().corePath} />
        </View>
        <View class="flex-1 gap-3">
          <ClashConfigCard verge={data().verge} initial={data().clash} />
          <DisplayCard verge={data().verge} />
          <AboutCard
            info={data().info}
            verge={data().verge}
            corePath={data().corePath}
            systemLanguage={data().systemLanguage}
          />
        </View>
      </View>
    </If>
  );
}
