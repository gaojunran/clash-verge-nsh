// Upstream's `SettingList` (`setting-comp.tsx:80-98`): a 16/700 section title over
// the rows that belong to it. The 8px title gap plus a row's 8px top padding puts
// 16px between a title and its first row, the same rhythm as between rows and
// around group titles (see SettingItem and SettingGroups).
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

/** Groups of SettingList in one settings card: the 8px gap plus the last row's
 * 8px bottom padding keeps the same 16px rhythm before the next group title. */
export function SettingGroups(props: { children: JSX.Element }) {
  return <View class="gap-2">{props.children}</View>;
}
