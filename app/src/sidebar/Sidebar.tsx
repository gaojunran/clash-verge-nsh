// The sidebar as upstream lays it out (`layout-sidebar.tsx`, `layout-item.tsx`,
// `layout.scss`): the logo, the eight routes in its order, and the traffic and
// appearance at its foot. Collapsed, it is a column of icons. Dragging the routes
// into another order and the right-click menu come with the settings stage.
import { colorScheme, Image, Scroll, Text, View } from "nsh";
import { Button } from "nsh/base";
import { t } from "nsh/i18n";
import collapseNav from "../../assets/icons/ui/collapse-nav.svg";
import expandNav from "../../assets/icons/ui/expand-nav.svg";
import iconDark from "../../assets/logo/icon-dark.svg";
import iconLight from "../../assets/logo/icon-light.svg";
import wordmark from "../../assets/logo/wordmark.svg";
import { Icon } from "../components/Icon";
import { IconButton } from "../components/IconButton";
import { routes, type RouteId } from "../routes";
import { TrafficFooter } from "./TrafficFooter";

function Logo(props: { collapsed: boolean; onToggle: () => void }) {
  const icon = () => (colorScheme() === "dark" ? iconDark : iconLight);
  const label = () => (props.collapsed ? t("shell.sidebar.expand") : t("shell.sidebar.collapse"));
  return (
    <If
      when={!props.collapsed}
      else={
        // Collapsed, the logo is the way back: it turns into the menu icon under the pointer.
        <Button
          testID="sidebar-toggle"
          accessibilityLabel={label()}
          onPress={props.onToggle}
          class="group mx-auto mt-2 mb-1 size-14 items-center justify-center rounded-xl hover:bg-foreground/4"
        >
          <Image src={icon()} class="group-hover:hidden" style={{ width: 36, height: 36 }} />
          <Icon src={expandNav} class="hidden tint-foreground group-hover:flex" />
        </Button>
      }
    >
      <View class="group relative h-[58px] shrink-0 flex-row items-center px-5">
        <Image src={icon()} style={{ width: 36, height: 36, marginLeft: -3, marginRight: 5 }} />
        <Image src={wordmark} class="tint-foreground" style={{ width: 117, height: 27 }} />
        {/* Over the wordmark's end, where upstream puts its update button. */}
        <View class="absolute right-2.5 opacity-0 group-hover:opacity-100 focus-within:opacity-100">
          <IconButton testID="sidebar-toggle" icon={collapseNav} size="small" label={label()} onPress={props.onToggle} />
        </View>
      </View>
    </If>
  );
}

export function Sidebar(props: {
  current: () => RouteId;
  onSelect: (id: RouteId) => void;
  collapsed: () => boolean;
  onToggleCollapsed: () => void;
}) {
  const active = (id: RouteId) => props.current() === id;
  return (
    <View class="border-r border-sidebar-border bg-sidebar" style={{ width: props.collapsed() ? 72 : 200 }}>
      <Logo collapsed={props.collapsed()} onToggle={props.onToggleCollapsed} />
      <Scroll class="flex-1" scrollbar={false}>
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
                    ? "mx-auto my-1 size-[52px] items-center justify-center rounded-xl hover:bg-foreground/4 selected:bg-sidebar-accent"
                    : "mx-2.5 my-1 h-12 flex-row items-center rounded-2xl px-2 hover:bg-foreground/4 selected:bg-sidebar-accent"
                }
              >
                <Icon src={route().icon} class={props.collapsed() ? "tint-sidebar-foreground" : "ml-1.5 tint-sidebar-foreground"} />
                <If when={!props.collapsed()}>
                  {/* Centred over the row past the icon, as upstream's 56-wide icon box with -35px does. */}
                  <Text class="-ml-[3px] flex-1 text-center text-base font-bold text-sidebar-foreground" style={{ numberOfLines: 1 }}>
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
