// Upstream's `CompactStatCard` (`enhanced-traffic-stats.tsx:47-129`): a rounded tile
// tinted by its tone, with a 32px icon circle and a caption over a bold value + unit.
import { type ImageAsset, Text, View } from "nsh";
import type { Tone } from "./Card";
import { Icon } from "./Icon";

const TILE: Record<Tone, string> = {
  primary: "bg-primary/5 border-primary/15",
  secondary: "bg-secondary/5 border-secondary/15",
  info: "bg-info/5 border-info/15",
  success: "bg-success/5 border-success/15",
  warning: "bg-warning/5 border-warning/15",
  error: "bg-destructive/5 border-destructive/15",
};

const CIRCLE: Record<Tone, string> = {
  primary: "bg-primary/10",
  secondary: "bg-secondary/10",
  info: "bg-info/10",
  success: "bg-success/10",
  warning: "bg-warning/10",
  error: "bg-destructive/10",
};

const ICON: Record<Tone, string> = {
  primary: "tint-primary",
  secondary: "tint-secondary",
  info: "tint-info",
  success: "tint-success",
  warning: "tint-warning",
  error: "tint-destructive",
};

export function StatTile(props: {
  icon: ImageAsset;
  title: string;
  value: string;
  unit: string;
  tone: Tone;
  testID?: string;
}) {
  return (
    <View
      testID={props.testID}
      class={`flex-row items-center rounded-2xl border p-2 ${TILE[props.tone]}`}
    >
      <View
        class={`mx-0.5 mr-2 size-8 shrink-0 items-center justify-center rounded-full ${CIRCLE[props.tone]}`}
      >
        <Icon src={props.icon} size={20} class={ICON[props.tone]} />
      </View>
      <View class="min-w-0 flex-1">
        <Text class="text-xs text-muted-foreground" style={{ numberOfLines: 1 }}>
          {props.title}
        </Text>
        <View class="flex-row items-baseline">
          <Text class="mr-0.5 text-base font-bold text-card-foreground" style={{ numberOfLines: 1 }}>
            {props.value}
          </Text>
          <Text class="text-xs text-muted-foreground" style={{ numberOfLines: 1 }}>
            {props.unit}
          </Text>
        </View>
      </View>
    </View>
  );
}
