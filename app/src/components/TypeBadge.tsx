// A proxy or provider type stamp: neutral text on surface-2 with a small inner
// radius derived from the platform radius-control token.
import { Text, View } from "nsh";
import { controlChrome } from "../platform";

export function TypeBadge(props: { label: string }) {
  const chrome = controlChrome();
  return (
    <View
      class="shrink-0 justify-center border border-separator bg-surface-2/60 px-1.5"
      style={{ borderRadius: chrome.badgeRadius }}
    >
      <Text class="text-[10px] font-medium text-muted-foreground">{props.label}</Text>
    </View>
  );
}
