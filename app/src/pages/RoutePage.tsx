// The page the sidebar selects: the built pages render their own content, and the
// pages still under construction show what they will do. Proxies, profiles, logs
// and connections carry their own page header with their actions; the rest share
// the header here.
import { Scroll, View } from "nsh";
import { t } from "nsh/i18n";
import { Empty } from "../components/Empty";
import { PageHeader } from "../components/PageHeader";
import type { Route, RouteId } from "../routes";
import { ConnectionsPage } from "./ConnectionsPage";
import { CoreLogs } from "./CoreLogs";
import { HomePage } from "./Home";
import { ProfilesPage } from "./ProfilesPage";
import { ProxiesPage } from "./Proxies";
import { RulesPage } from "./RulesPage";
import { SettingsPage } from "./SettingsPage";

function comingSoonKey(id: RouteId) {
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
  const id = () => props.route().id;
  const builtHere = () => id() === "home" || id() === "settings";
  const ownHeader = () =>
    id() === "profiles" || id() === "logs" || id() === "rules" || id() === "connections";
  return (
    <If
      when={id() === "proxies"}
      else={
        <If
          when={ownHeader()}
          else={
            <View class="flex-1">
              <PageHeader title={t(props.route().label)} />
              <If when={builtHere()} else={<ComingSoon route={() => props.route()} />}>
                <Scroll class="flex-1 bg-background">
                  <View class="gap-3 px-2.5 py-2.5">
                    <If when={id() === "home"}>
                      <HomePage onOpenProfiles={() => props.onNavigate("profiles")} />
                    </If>

                    <If when={id() === "settings"}>
                      <SettingsPage />
                    </If>
                  </View>
                </Scroll>
              </If>
            </View>
          }
        >
          <If
            when={id() === "profiles"}
            else={
              <If
                when={id() === "rules"}
                else={
                  <If when={id() === "connections"} else={<CoreLogs />}>
                    <ConnectionsPage />
                  </If>
                }
              >
                <RulesPage />
              </If>
            }
          >
            <ProfilesPage />
          </If>
        </If>
      }
    >
      <ProxiesPage />
    </If>
  );
}
