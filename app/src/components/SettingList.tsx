// Upstream's `SettingList` (`setting-comp.tsx:80-98`): a 16/700 section title over
// the rows that belong to it.
import { type JSX, Text, View } from "nsh";

export function SettingList(props: { title?: string; children: JSX.Element }) {
  return (
    <View class="gap-2">
      <If when={props.title}>
        <Text class="text-base font-bold text-card-foreground">{props.title}</Text>
      </If>
      <View>{props.children}</View>
    </View>
  );
}
