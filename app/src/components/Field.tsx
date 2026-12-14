// One label-and-value row: a field of a card. Shared by the pages that show what
// the Rust side reports, so the two cannot drift in spacing or alignment.
import { Text, View } from "nsh";

export function Field(props: { label: string; value: string }) {
  return (
    <View class="flex-row items-center gap-4">
      <Text class="shrink-0 text-sm text-muted-foreground">{props.label}</Text>
      <Text class="flex-1 text-right text-sm text-card-foreground" style={{ numberOfLines: 1 }}>
        {props.value}
      </Text>
    </View>
  );
}
