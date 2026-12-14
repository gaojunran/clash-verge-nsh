// A proxy's type, stamped as upstream's `StyledTypeBox` does (`proxy-render.tsx:333-343`).
import { Text, View } from "nsh";

export function TypeBadge(props: { label: string }) {
  return (
    <View class="shrink-0 rounded border border-primary/50 px-1">
      <Text class="text-[10px] text-primary/80">{props.label}</Text>
    </View>
  );
}
