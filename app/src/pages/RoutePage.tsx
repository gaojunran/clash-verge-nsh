// The page the sidebar selects: proxies, profiles, logs, rules, connections and
// tests carry their own page header with their actions; home and settings open
// their pages directly, settings inside this frame's header.
import { Scroll, View } from "nsh";
import { t } from "nsh/i18n";
import { PageHeader } from "../components/PageHeader";
import type { Route, RouteId } from "../routes";
import { ConnectionsPage } from "./ConnectionsPage";
import { CoreLogs } from "./CoreLogs";
import { HomePage } from "./Home";
import { ProfilesPage } from "./ProfilesPage";
import { ProxiesPage } from "./Proxies";
import { RulesPage } from "./RulesPage";
import { SettingsPage } from "./SettingsPage";
import { TestsPage } from "./TestsPage";

function OwnHeaderPage(props: { id: () => RouteId; onNavigate: (id: RouteId) => void }) {
  const id = () => props.id();
  return (
    <If
      when={id() === "home"}
      else={
        <If
          when={id() === "profiles"}
          else={
            <If
              when={id() === "rules"}
              else={
                <If
                  when={id() === "connections"}
                  else={
                    <If when={id() === "logs"} else={<TestsPage />}>
                      <CoreLogs />
                    </If>
                  }
                >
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
      }
    >
      <HomePage
        onOpenProfiles={() => props.onNavigate("profiles")}
        onOpenSettings={() => props.onNavigate("settings")}
      />
    </If>
  );
}

export function RoutePage(props: { route: () => Route; onNavigate: (id: RouteId) => void }) {
  const id = () => props.route().id;
  const ownHeader = () =>
    id() === "home" ||
    id() === "profiles" ||
    id() === "logs" ||
    id() === "rules" ||
    id() === "connections" ||
    id() === "unlock";
  return (
    <If
      when={id() === "proxies"}
      else={
        <If
          when={ownHeader()}
          else={
            <View class="flex-1">
              <PageHeader title={t(props.route().label)} />
              <Scroll class="flex-1 bg-background">
                <View class="gap-3 px-2.5 py-2.5">
                  <If when={id() === "settings"}>
                    <SettingsPage />
                  </If>
                </View>
              </Scroll>
            </View>
          }
        >
          <OwnHeaderPage id={id} onNavigate={props.onNavigate} />
        </If>
      }
    >
      <ProxiesPage />
    </If>
  );
}
