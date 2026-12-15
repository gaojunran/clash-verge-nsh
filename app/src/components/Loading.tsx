// Upstream's `BaseLoading` (`base-loading.tsx`): three 6px dots bouncing in
// sequence while an action is under way.
import { reduceMotion, Text, View } from "nsh";

const DOTS = ["0ms", "150ms", "300ms"] as const;

export function Loading(props: { label?: string }) {
  const animate = !reduceMotion();
  return (
    <View class="flex-row items-center justify-center gap-2 py-4">
      <View class="flex-row items-center gap-1.5">
        <Each of={DOTS}>
          {(delay) => (
            <View
              class="size-1.5 rounded-full bg-muted-foreground"
              style={
                animate
                  ? {
                      animationName: "bounce",
                      animationDuration: "0.9s",
                      animationDelay: delay(),
                      animationIterationCount: "infinite",
                    }
                  : {}
              }
            />
          )}
        </Each>
      </View>
      <If when={props.label}>
        <Text class="text-xs text-muted-foreground">{props.label ?? ""}</Text>
      </If>
    </View>
  );
}
