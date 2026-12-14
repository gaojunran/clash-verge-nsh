// The page the sidebar selects: the built pages render their own content, and the
// pages still under construction show what they will do.
import { Scroll, View } from "nsh";
import { t } from "nsh/i18n";
import { Empty } from "../components/Empty";
import { PageHeader } from "../components/PageHeader";
import type { Route, RouteId } from "../routes";
import { CoreLogs } from "./CoreLogs";
import { HomePage } from "./Home";
import { ProfilesPage } from "./ProfilesPage";
import { ProxiesPage } from "./Proxies";
import { SettingsPage } from "./SettingsPage";

function comingSoonKey(id: RouteId) {
  if (id === "connections") return "shell.comingSoon.connections";
  if (id === "rules") return "shell.comingSoon.rules";
  if (id === "unlock") return "shell.comingSoon.unlock";
  return null;
}

function ComingSoon(props: { route: () => Route }) {
  const key = () => comingSoonKey(props.route().id);
  return (
    <View class="flex-1 justify-center px-2.5">
      <Empty
        icon={props.route().icon}
        text={t("shell.comingSoon.title")}
        hint={key() ? t(key()!) : ""}
      />
    </View>
  );
}

export function RoutePage(props: { route: () => Route; onNavigate: (id: RouteId) => void }) {
  const built = () => ["home", "profiles", "logs", "settings"].includes(props.route().id);
  return (
    <If
      when={props.route().id === "proxies"}
      else={
        <View class="flex-1">
          <PageHeader title={t(props.route().label)} />
          <If when={built()} else={<ComingSoon route={() => props.route()} />}>
            <Scroll class="flex-1 bg-background">
              <View class="gap-3 px-2.5 py-2.5">
                <If when={props.route().id === "home"}>
                  <HomePage onOpenProfiles={() => props.onNavigate("profiles")} />
                </If>

                <If when={props.route().id === "profiles"}>
                  <ProfilesPage />
                </If>

                <If when={props.route().id === "logs"}>
                  <CoreLogs />
                </If>

                <If when={props.route().id === "settings"}>
                  <SettingsPage />
                </If>
              </View>
            </Scroll>
          </If>
        </View>
      }
    >
      <ProxiesPage />
    </If>
  );
}
