// One label-and-value row of a card, a divider above every row but the first
// (upstream's `clash-info-card.tsx:61-107`): the label quiet, the value the one to read.
import { Text, View } from "nsh";

export function CardRow(props: { label: string; value: string }) {
  return (
    <View class="flex-row items-center gap-4 border-t border-border py-1.5 first:border-t-0 first:pt-0 last:pb-0">
      <Text class="shrink-0 text-sm text-muted-foreground">{props.label}</Text>
      <Text class="flex-1 text-right text-sm font-medium text-card-foreground" style={{ numberOfLines: 1 }}>
        {props.value}
      </Text>
    </View>
  );
}
