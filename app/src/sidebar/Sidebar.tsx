// The eight routes, in upstream's order. Dragging them into another order,
// right-click menu and the monochrome icon option come with the settings stage.
import { Image, Text, View } from "nsh";
import { t } from "nsh/i18n";
import { routes, type RouteId } from "../routes";

export function Sidebar(props: {
  current: () => RouteId;
  onSelect: (id: RouteId) => void;
  collapsed: () => boolean;
}) {
  const active = (id: RouteId) => props.current() === id;
  return (
    <View
      class="gap-0.5 border-r border-sidebar-border bg-sidebar p-2"
      style={{ width: props.collapsed() ? 52 : 180 }}
    >
      <Each of={routes}>
        {(route) => (
          <View
            testID={`route-${route().id}`}
            onPress={() => props.onSelect(route().id)}
            class="flex-row items-center gap-2 rounded-md px-2 py-1.5 hover:bg-sidebar-accent/70"
            classList={{ "bg-sidebar-accent": active(route().id) }}
          >
            <Image src={route().icon} style={{ width: 18, height: 18 }} />
            <If when={!props.collapsed()}>
              <Text
                class="text-sm text-sidebar-foreground"
                classList={{ "font-medium": active(route().id), "text-muted-foreground": !active(route().id) }}
              >
                {t(route().label)}
              </Text>
            </If>
          </View>
        )}
      </Each>
      <View class="flex-1" />
    </View>
  );
}
