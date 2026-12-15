// One native form row: `row-height` minimum, the label and optional hint on the
// left, the control or read-only value on the right, and a hairline separator
// between rows of the same group.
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
      class="min-h-(--row-height) flex-row items-center gap-4 border-t border-separator py-1.5 first:border-t-0"
    >
      <View class="min-w-0 flex-1">
        <Text class="text-sm text-foreground" style={{ numberOfLines: 1 }}>
          {props.label}
        </Text>
        <If when={props.hint}>
          <Text class="text-xs text-muted-foreground">{props.hint ?? ""}</Text>
        </If>
      </View>
      <If
        when={props.children}
        else={
          <Text
            class="max-w-[60%] text-right text-sm text-muted-foreground"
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
