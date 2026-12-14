// MUI's small `IconButton` (`color="inherit"`): an icon with a hover plate. An icon
// says nothing to a screen reader, so the label is required, and it is the tooltip too.
import type { ImageAsset } from "nsh";
import { Button, Tooltip } from "nsh/base";
import { Icon } from "./Icon";

export function IconButton(props: {
  icon: ImageAsset;
  label: string;
  onPress: () => void;
  disabled?: boolean;
  selected?: boolean;
  iconSize?: number;
  /** 24 square instead of 28, for a row with no room to spare. */
  size?: "small";
  testID?: string;
}) {
  return (
    <Button
      testID={props.testID}
      accessibilityLabel={props.label}
      disabled={props.disabled}
      selected={props.selected}
      onPress={props.onPress}
      tooltip={<Tooltip class="rounded bg-foreground/85 px-2 py-1 text-[11px] text-background">{props.label}</Tooltip>}
      class={`${props.size === "small" ? "size-6" : "size-7"} items-center justify-center rounded-lg hover:bg-foreground/6 active:bg-foreground/10 selected:bg-primary/15 disabled:opacity-40`}
    >
      <Icon
        src={props.icon}
        size={props.iconSize ?? (props.size === "small" ? 18 : 20)}
        class={props.selected ? "tint-primary" : "tint-foreground"}
      />
    </Button>
  );
}
