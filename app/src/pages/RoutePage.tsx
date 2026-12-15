// The page the sidebar selects: proxies, profiles, logs, rules, connections and
// tests carry their own page header with their actions; home and settings open
// their pages directly, settings inside this frame's header. The right-hand panel
// owns the page background for every route so pages never paint their own.
import { createMotion, Easing, type JSX, reduceMotion, View } from "nsh";
import { t } from "nsh/i18n";
import { shellChrome } from "../platform";
import { MOTION_PAGE_MS } from "../motion";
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

// Every route enters with a 160ms fade and a 4px upward settle; no horizontal
// slide. Reduced motion mounts it at rest with no motion (`docs/native-design-plan.md` §5.1).
function PageFade(props: { children: JSX.Element }) {
  const motion = createMotion(
    reduceMotion()
      ? {}
      : {
          enter: {
            duration: MOTION_PAGE_MS,
            easing: Easing.bezier(0.2, 0, 0, 1),
            keyframes: { opacity: [0, 1], translateY: [4, 0] },
          },
        },
  );
  return (
    <View class="flex-1 min-h-0 flex-col" style={motion.style}>
      {props.children}
    </View>
  );
}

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
                    <If when={id() === "logs"} else={<PageFade><TestsPage /></PageFade>}>
                      <PageFade><CoreLogs /></PageFade>
                    </If>
                  }
                >
                  <PageFade><ConnectionsPage /></PageFade>
                </If>
              }
            >
              <PageFade><RulesPage /></PageFade>
            </If>
          }
        >
          <PageFade><ProfilesPage /></PageFade>
        </If>
      }
    >
      <PageFade>
        <HomePage
          onOpenProfiles={() => props.onNavigate("profiles")}
          onOpenSettings={() => props.onNavigate("settings")}
        />
      </PageFade>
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
              <PageFade>
                <View class="flex-1 min-h-0">
                  <PageHeader title={t("settings.page.title")} />
                  <PageScroll>
                    <SettingsPage />
                  </PageScroll>
                </View>
              </PageFade>
            }
          >
            <OwnHeaderPage id={id} onNavigate={props.onNavigate} />
          </If>
        }
      >
        <PageFade><ProxiesPage /></PageFade>
      </If>
    </View>
  );
}
