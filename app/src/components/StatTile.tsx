// A borderless numeric block: neutral `surface-2` fill, monochrome icon and a
// caption over a value + unit, without the old tone border and icon circle.
import { type ImageAsset, Text, View } from "nsh";
import type { Tone } from "./Card";
import { Icon } from "./Icon";

export function StatTile(props: {
  icon: ImageAsset;
  title: string;
  value: string;
  unit: string;
  /** Kept for call-site compatibility; the block itself is neutral. */
  tone: Tone;
  testID?: string;
}) {
  return (
    <View
      testID={props.testID}
      class="flex-row items-center gap-3 rounded-(--radius-control) bg-surface-2 px-3 py-2"
    >
      <Icon src={props.icon} size={18} class="shrink-0 tint-muted-foreground" />
      <View class="min-w-0 flex-1">
        <Text class="text-xs text-muted-foreground" style={{ numberOfLines: 1 }}>
          {props.title}
        </Text>
        <View class="flex-row items-baseline">
          <Text class="mr-0.5 text-base font-semibold text-foreground" style={{ numberOfLines: 1 }}>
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
