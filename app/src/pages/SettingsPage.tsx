// The settings page at design batch 3 (`docs/design-spec.md` §4.3): two columns of
// cards — system and Clash on the left, Verge basic and advanced on the right — with
// only controls the app can actually carry out.
import { cleanup, signal, Text, View } from "nsh";
import { Button, Select, Switch, type SelectItem } from "nsh/base";
import { t, type TranslationKey } from "nsh/i18n";
import { Native } from "clash-verge-native";
import developerBoard from "../../assets/icons/ui/developer-board.svg";
import dropdown from "../../assets/icons/ui/dropdown.svg";
import infoIcon from "../../assets/icons/ui/info.svg";
import router from "../../assets/icons/ui/router.svg";
import themeSystem from "../../assets/icons/ui/theme-system.svg";
import { Card } from "../components/Card";
import { Chip } from "../components/Chip";
import { Icon } from "../components/Icon";
import { SettingItem } from "../components/SettingItem";
import { SettingList } from "../components/SettingList";
import { language, languages, setLanguage } from "../i18n";
import { memoryUsage, setMemoryUsage, setTrafficGraph, trafficGraph } from "../preferences";
import { routes, type Route } from "../routes";
import { setThemeMode, themeMode, type ThemeMode } from "../theme";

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

function SettingSelect(props: {
  testID: string;
  label: string;
  items: SelectItem[];
  value: string;
  display: string;
  onChange: (value: string) => void;
}) {
  return (
    <Select
      testID={props.testID}
      accessibilityLabel={props.label}
      items={props.items}
      value={props.value}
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

function SettingSwitch(props: {
  testID: string;
  label: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
}) {
  return (
    <Switch
      testID={props.testID}
      accessibilityLabel={props.label}
      checked={props.checked}
      onChange={(event) => props.onChange(event.checked)}
      trackClass="w-9 rounded-full bg-foreground/20 p-0.5 transition-colors checked:bg-primary"
      thumbClass="size-4 rounded-full bg-white transition-transform checked:translate-x-4"
    />
  );
}

function CoreButton(props: { label: string; primary?: boolean; disabled?: boolean; onPress: () => void }) {
  const tone = props.primary
    ? "border-primary bg-primary hover:bg-primary/90"
    : "border-border hover:bg-foreground/4 active:bg-foreground/8";
  return (
    <Button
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

function SystemCard(props: { verge: Record<string, unknown> }) {
  const storedStart = typeof props.verge.start_page === "string" ? props.verge.start_page : "/";
  const startPage = signal(routes.some((route) => startValue(route) === storedStart) ? storedStart : "/");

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
      </SettingList>
    </Card>
  );
}

function CoreCard(props: { info: AppInfo }) {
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

  const running = () => status().mode === "sidecar";
  const error = () => failure() || status().lastError;

  return (
    <Card
      testID="settings-core"
      title={t("settings.sections.clash.title")}
      icon={router}
      tone="info"
      action={
        <Chip
          label={running() ? t("shell.core.running") : t("shell.core.notRunning")}
          tone={running() ? "primary" : "neutral"}
        />
      }
    >
      <View class="gap-5">
        <SettingList title={t("shell.core.title")}>
          <SettingItem label={t("shell.core.path")} value={Native.corePath() || "—"} />
          <SettingItem
            label={t("shell.core.version")}
            value={(running() ? status().version : installed()) || "—"}
          />
          <If when={running()}>
            <SettingItem label={t("shell.core.pid")} value={String(status().pid)} />
          </If>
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

        <SettingList title={t("shell.settings.clashConfig")}>
          <SettingItem
            label={t("settings.modals.clashPort.fields.mixed")}
            value={String(props.info.mixedPort)}
          />
          <SettingItem
            label={t("settings.sections.clash.form.fields.logLevel")}
            value={props.info.logLevel}
          />
          <SettingItem
            label={t("settings.sections.clash.form.fields.external")}
            value={props.info.externalController}
          />
          <SettingItem label={t("shell.native.secret")} value={props.info.secret || "—"} />
          <SettingItem
            label={t("settings.sections.clash.form.fields.clashCore")}
            value={props.info.clashCore}
          />
        </SettingList>
      </View>
    </Card>
  );
}

function DisplayCard() {
  return (
    <Card
      testID="settings-verge-basic"
      title={t("settings.components.verge.basic.title")}
      icon={developerBoard}
      tone="success"
    >
      <SettingList title={t("shell.settings.display")}>
        <SettingItem label={t("shell.settings.memoryUsage")}>
          <SettingSwitch
            testID="setting-memory"
            label={t("shell.settings.memoryUsage")}
            checked={memoryUsage()}
            onChange={setMemoryUsage}
          />
        </SettingItem>
        <SettingItem label={t("shell.settings.trafficGraph")}>
          <SettingSwitch
            testID="setting-traffic-graph"
            label={t("shell.settings.trafficGraph")}
            checked={trafficGraph()}
            onChange={setTrafficGraph}
          />
        </SettingItem>
      </SettingList>
    </Card>
  );
}

function AboutCard(props: { info: AppInfo }) {
  return (
    <Card
      testID="settings-about"
      title={t("settings.components.verge.advanced.title")}
      icon={infoIcon}
      tone="warning"
    >
      <SettingList title={t("shell.settings.about")}>
        <SettingItem label={t("shell.native.version")} value={Native.version()} />
        <SettingItem label={t("shell.native.systemLanguage")} value={Native.systemLanguage()} />
        <SettingItem label={t("shell.native.upstream")} value={Native.upstream()} />
        <SettingItem label={t("shell.native.dataDir")} value={props.info.dataDir || "—"} />
        <SettingItem label={t("shell.core.path")} value={Native.corePath() || "—"} />
      </SettingList>
    </Card>
  );
}

export function SettingsPage() {
  const info = Native.appInfo();
  const verge = JSON.parse(Native.verge()) as Record<string, unknown>;
  return (
    <View class="grid grid-cols-12 gap-3">
      <View class="col-span-6">
        <SystemCard verge={verge} />
      </View>
      <View class="col-span-6">
        <DisplayCard />
      </View>
      <View class="col-span-6">
        <CoreCard info={info} />
      </View>
      <View class="col-span-6">
        <AboutCard info={info} />
      </View>
    </View>
  );
}
