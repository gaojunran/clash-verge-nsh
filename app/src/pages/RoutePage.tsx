// The page the sidebar selects: proxies, profiles, logs, rules, connections and
// tests carry their own page header with their actions; home and settings open
// their pages directly, settings inside this frame's header. The right-hand panel
// owns the page background for every route so pages never paint their own.
import { View } from "nsh";
import { t } from "nsh/i18n";
import { shellChrome } from "../platform";
import { PageScroll } from "../components/PageContent";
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
    <View testID="page-panel" class={`flex-1 min-h-0 ${shellChrome().pageClass}`}>
      <If
        when={id() === "proxies"}
        else={
          <If
            when={ownHeader()}
            else={
              <View class="flex-1 min-h-0">
                <PageHeader title={t("settings.page.title")} />
                <PageScroll>
                  <SettingsPage />
                </PageScroll>
              </View>
            }
          >
            <OwnHeaderPage id={id} onNavigate={props.onNavigate} />
          </If>
        }
      >
        <ProxiesPage />
      </If>
    </View>
  );
}
