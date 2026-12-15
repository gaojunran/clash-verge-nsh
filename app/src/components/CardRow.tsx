// One label-and-value row of an information surface: the label quiet on the
// left, the value on the right, and a hairline between rows.
import { Text, View } from "nsh";

export function CardRow(props: { label: string; value: string }) {
  return (
    <View class="flex-row items-center gap-4 border-t border-separator py-2 first:border-t-0 first:pt-0 last:pb-0">
      <Text class="shrink-0 text-sm text-muted-foreground">{props.label}</Text>
      <Text class="flex-1 text-right text-sm text-foreground" style={{ numberOfLines: 1 }}>
        {props.value}
      </Text>
    </View>
  );
}
