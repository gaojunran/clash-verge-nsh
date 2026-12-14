// One row of a settings card (upstream `SettingItem`, `setting-comp.tsx:16-78`):
// a 14 label and optional hint on the left, a control or read-only value on the
// right, and a divider between rows.
import { type JSX, Text, View } from "nsh";

export function SettingItem(props: {
  label: string;
  hint?: string;
  value?: string;
  children?: JSX.Element;
  testID?: string;
}) {
  return (
    <View
      testID={props.testID}
      class="min-h-9 flex-row items-center gap-4 border-t border-border py-1.5 first:border-t-0 first:pt-0 last:pb-0"
    >
      <View class="min-w-0 flex-1">
        <Text class="text-sm text-card-foreground" style={{ numberOfLines: 1 }}>
          {props.label}
        </Text>
        <If when={props.hint}>
          <Text class="text-xs text-muted-foreground" style={{ numberOfLines: 2 }}>
            {props.hint ?? ""}
          </Text>
        </If>
      </View>
      <If
        when={props.children}
        else={
          <Text
            class="max-w-[60%] text-right text-sm font-medium text-muted-foreground"
            style={{ numberOfLines: 1 }}
          >
            {props.value ?? ""}
          </Text>
        }
      >
        <View class="shrink-0 flex-row items-center">{props.children}</View>
      </If>
    </View>
  );
}
