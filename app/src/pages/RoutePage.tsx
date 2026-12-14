// What a route shows in P1: its title and what the page will hold. The settings
// page also shows what the Rust extension reports — P2-A's paths and the values
// of `config.yaml` and `verge.yaml` — so the shell alone proves the store is
// linked and has read the files.
import { Scroll, Text, View } from "nsh";
import { t } from "nsh/i18n";
import { Native } from "clash-verge-native";
import { CardRow } from "../components/CardRow";
import { PageHeader } from "../components/PageHeader";
import type { Route, RouteId } from "../routes";
import { CoreLogs } from "./CoreLogs";
import { CorePanel } from "./CorePanel";
import { HomePage } from "./Home";
import { ProfilesPage } from "./ProfilesPage";
import { ProxiesPage } from "./Proxies";

type NativeInfo = ReturnType<typeof Native.appInfo>;

// The extension itself, and where the store puts the app's files. The web target
// has no data directory (`docs/p2-runtime.md` §1.6), so an empty path shows a dash.
function NativePanel(props: { info: NativeInfo }) {
  return (
    <View class="gap-2 rounded-(--radius) border border-border bg-card p-4">
      <Text class="text-sm font-medium text-card-foreground">{t("shell.native.title")}</Text>
      <CardRow label={t("shell.native.version")} value={Native.version()} />
      <CardRow label={t("shell.native.systemLanguage")} value={Native.systemLanguage()} />
      <CardRow label={t("shell.native.upstream")} value={Native.upstream()} />
      <CardRow label={t("shell.native.dataDir")} value={props.info.dataDir || "—"} />
    </View>
  );
}

// What the two config files say: `config.yaml`'s endpoint, and the fields of
// `verge.yaml` that a user would look for first.
function ConfigPanel(props: { info: NativeInfo; verge: Record<string, unknown> }) {
  const setting = (key: string) => String(props.verge[key] ?? "—");
  return (
    <View class="gap-2 rounded-(--radius) border border-border bg-card p-4">
      <Text class="text-sm font-medium text-card-foreground">{t("shell.native.config")}</Text>
      <CardRow label={t("settings.sections.clash.form.fields.clashCore")} value={props.info.clashCore} />
      <CardRow label={t("settings.sections.clash.form.fields.logLevel")} value={props.info.logLevel} />
      <CardRow label={t("settings.modals.clashPort.fields.mixed")} value={String(props.info.mixedPort)} />
      <CardRow label={t("settings.sections.clash.form.fields.external")} value={props.info.externalController} />
      <CardRow label={t("shell.native.secret")} value={props.info.secret || "—"} />
      <CardRow label={t("settings.components.verge.basic.fields.themeMode")} value={setting("theme_mode")} />
      <CardRow label={t("settings.components.verge.basic.fields.language")} value={setting("language")} />
      <CardRow label={t("settings.components.verge.basic.fields.startPage")} value={setting("start_page")} />
      <CardRow label={t("settings.modals.tun.title")} value={setting("enable_tun_mode")} />
      <CardRow label={t("settings.sections.proxyControl.fields.systemProxy")} value={setting("enable_system_proxy")} />
    </View>
  );
}

// One snapshot of the store for both panels: the paths and the config values
// are read together, so the page cannot show two different generations.
function SettingsSection() {
  const info = Native.appInfo();
  const verge = JSON.parse(Native.verge()) as Record<string, unknown>;
  return (
    <View class="gap-4">
      <NativePanel info={info} />
      <ConfigPanel info={info} verge={verge} />
    </View>
  );
}

export function RoutePage(props: { route: () => Route; onNavigate: (id: RouteId) => void }) {
  // The routes with a page of their own; the rest still show what they will hold.
  const built = () => ["home", "proxies", "profiles"].includes(props.route().id);
  const planned = () => props.route().planned ?? "shell.placeholder.body";
  return (
    <If
      when={props.route().id === "proxies"}
      else={
        <View class="flex-1">
          <PageHeader title={t(props.route().label)} />
          <Scroll class="flex-1 bg-background">
            <View class="gap-3 px-2.5 py-2.5">
              <If when={!built()}>
                <Text class="text-sm text-muted-foreground">{t("shell.placeholder.title")}</Text>
              </If>

              {/* The settings page still uses the core's own control while its cards are pending. */}
              <If when={props.route().id === "settings"}>
                <CorePanel />
              </If>

              {/* P2-C's `coreLogs()` has a surface from the start: the logs page shows the core's
                  own output until the app's log files arrive. */}
              <If when={props.route().id === "logs"}>
                <CoreLogs />
              </If>

              <If when={!built()}>
                <View class="gap-2 rounded-2xl bg-card p-4">
                  <Text class="text-sm text-card-foreground">{t(planned())}</Text>
                  <Text class="text-xs text-muted-foreground">{t("shell.placeholder.body")}</Text>
                </View>
              </If>

              {/* P2-D: the core's own data, on the two pages that read it. */}
              <If when={props.route().id === "home"}>
                <HomePage onOpenProfiles={() => props.onNavigate("profiles")} />
              </If>

              <If when={props.route().id === "profiles"}>
                <ProfilesPage />
              </If>

              <If when={props.route().id === "settings"}>
                <SettingsSection />
              </If>
            </View>
          </Scroll>
        </View>
      }
    >
      <ProxiesPage />
    </If>
  );
}
