// A settings group: a quiet 13/500 secondary-color title over the rows that
// belong to it, with 12px (`group-gap`) between groups.
import { type JSX, Text, View } from "nsh";

export function SettingList(props: { title?: string; children: JSX.Element }) {
  return (
    <View class="gap-2">
      <If when={props.title}>
        <Text class="text-(length:--text-body) font-medium text-muted-foreground">{props.title}</Text>
      </If>
      <View>{props.children}</View>
    </View>
  );
}

/** Groups of SettingList in one settings surface. */
export function SettingGroups(props: { children: JSX.Element }) {
  return <View class="gap-(--group-gap)">{props.children}</View>;
}
