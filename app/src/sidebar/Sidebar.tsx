// The sidebar as upstream lays it out (`layout-sidebar.tsx`, `layout-item.tsx`,
// `layout.scss`): the logo, the eight routes in its order, and the traffic and
// appearance at its foot. Collapsed, it is a column of icons. Dragging the routes
// into another order and the right-click menu come with the settings stage.
import { colorScheme, Image, Scroll, Text, View } from "nsh";
import { Button, TitleBar as Bar } from "nsh/base";
import { t } from "nsh/i18n";
import collapseNav from "../../assets/icons/ui/collapse-nav.svg";
import expandNav from "../../assets/icons/ui/expand-nav.svg";
import iconDark from "../../assets/logo/icon-dark.svg";
import iconLight from "../../assets/logo/icon-light.svg";
import wordmark from "../../assets/logo/wordmark.svg";
import { Icon } from "../components/Icon";
import { IconButton } from "../components/IconButton";
import { platformName, platformTokens, shellChrome } from "../platform";
import { routes, type RouteId } from "../routes";
import { TrafficFooter } from "./TrafficFooter";

function Logo(props: { collapsed: boolean; onToggle: () => void }) {
  const tokens = platformTokens[platformName];
  const chrome = shellChrome();
  const icon = () => (colorScheme() === "dark" ? iconDark : iconLight);
  const label = () => (props.collapsed ? t("shell.sidebar.expand") : t("shell.sidebar.collapse"));
  return (
    <Bar
      testID="sidebar-titlebar"
      class={`shrink-0 group ${chrome.sidebarTitlebarClass}`}
      style={{ height: tokens.titlebarHeight }}
    >
      <If
        when={!props.collapsed}
        else={
          // Collapsed, the logo is the way back: it turns into the menu icon under the pointer.
          <View class="flex-1 items-center justify-center">
            <Button
              testID="sidebar-toggle"
              accessibilityLabel={label()}
              onPress={props.onToggle}
              class="group items-center justify-center rounded-(--radius-control) hover:bg-foreground/4"
              style={{ width: tokens.rowHeight + 12, height: tokens.rowHeight + 12 }}
            >
              <Image src={icon()} class="group-hover:hidden" style={{ width: tokens.logoSize, height: tokens.logoSize }} />
              <Icon src={expandNav} class="hidden tint-foreground group-hover:flex" />
            </Button>
          </View>
        }
      >
        <View class="flex-1 flex-row items-center gap-2 px-3">
          <Image src={icon()} style={{ width: tokens.logoSize, height: tokens.logoSize }} />
          <Image
            src={wordmark}
            class="tint-foreground shrink-0"
            style={{ width: tokens.wordmarkWidth, height: Math.round((tokens.wordmarkWidth * 27) / 117) }}
          />
          <View class="flex-1" />
          <View class="opacity-0 group-hover:opacity-100 focus-within:opacity-100">
            <IconButton testID="sidebar-toggle" icon={collapseNav} size="small" label={label()} onPress={props.onToggle} />
          </View>
        </View>
      </If>
    </Bar>
  );
}

export function Sidebar(props: {
  current: () => RouteId | null;
  onSelect: (id: RouteId) => void;
  collapsed: () => boolean;
  onToggleCollapsed: () => void;
}) {
  const tokens = platformTokens[platformName];
  const chrome = shellChrome();
  const active = (id: RouteId) => props.current() === id;
  return (
    <View
      testID="sidebar"
      class={`shrink-0 flex-col border-r border-sidebar-border ${chrome.sidebarClass}`}
      style={{ width: props.collapsed() ? tokens.collapsedSidebarWidth : tokens.sidebarWidth }}
    >
      <Logo collapsed={props.collapsed()} onToggle={props.onToggleCollapsed} />
      <Scroll class="flex-1 min-h-0" scrollbar={false}>
        <View class="pt-1">
          <Each of={routes}>
            {(route) => (
              <Button
                testID={`route-${route().id}`}
                accessibilityLabel={props.collapsed() ? t(route().label) : undefined}
                tooltip={props.collapsed() ? <Text>{t(route().label)}</Text> : undefined}
                selected={active(route().id)}
                onPress={() => props.onSelect(route().id)}
                class={
                  props.collapsed()
                    ? "mx-auto my-0.5 items-center justify-center rounded-(--radius-control) hover:bg-foreground/4 selected:bg-sidebar-accent"
                    : "mx-2.5 my-0.5 flex-row items-center rounded-(--radius-control) px-2 hover:bg-foreground/4 selected:bg-sidebar-accent"
                }
                style={
                  props.collapsed()
                    ? { width: tokens.rowHeight + 12, height: tokens.rowHeight + 12 }
                    : { height: tokens.rowHeight }
                }
              >
                <Icon
                  src={route().icon}
                  class={props.collapsed() ? (active(route().id) ? "tint-primary" : "tint-sidebar-foreground") : active(route().id) ? "ml-1.5 tint-primary" : "ml-1.5 tint-sidebar-foreground"}
                />
                <If when={!props.collapsed()}>
                  {/* Centred over the row past the icon, as upstream's 56-wide icon box with -35px does. */}
                  <Text
                    class={`-ml-[3px] flex-1 text-center text-base font-bold ${active(route().id) ? "text-sidebar-accent-foreground" : "text-sidebar-foreground"}`}
                    style={{ numberOfLines: 1 }}
                  >
                    {t(route().label)}
                  </Text>
                </If>
              </Button>
            )}
          </Each>
        </View>
      </Scroll>
      <If when={!props.collapsed()}>
        <TrafficFooter />
      </If>
    </View>
  );
}
