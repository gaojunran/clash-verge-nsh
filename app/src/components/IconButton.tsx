// An icon-only button sized by the platform control-height token, with a hover
// plate, pressed shade, focus-visible ring and disabled dim.
import type { ImageAsset } from "nsh";
import { Button, Tooltip } from "nsh/base";
import { platformName, platformTokens } from "../platform";
import { MOTION_INTERACTIVE_CLASS, MOTION_POPOVER_CLASS, MOTION_POPOVER_STARTING_CLASS } from "../motion";
import { Icon } from "./Icon";

export function IconButton(props: {
  icon: ImageAsset;
  label: string;
  onPress: () => void;
  disabled?: boolean;
  selected?: boolean;
  iconSize?: number;
  /** Keeps the platform control height; only shrinks the glyph for tight rows. */
  size?: "small";
  testID?: string;
}) {
  const tokens = platformTokens[platformName];
  const glyph = () =>
    props.iconSize ?? (props.size === "small" ? Math.min(18, tokens.controlHeight - 12) : Math.round(tokens.controlHeight * 0.6));
  return (
    <Button
      testID={props.testID}
      accessibilityLabel={props.label}
      disabled={props.disabled}
      selected={props.selected}
      onPress={props.onPress}
      tooltip={
        <Tooltip
          class={`rounded-(--radius-control) border border-separator bg-popover px-2 py-1 text-(length:--text-caption) text-popover-foreground ${MOTION_POPOVER_CLASS}`}
          startingClass={MOTION_POPOVER_STARTING_CLASS}
          endingClass={MOTION_POPOVER_STARTING_CLASS}
        >
          {props.label}
        </Tooltip>
      }
      class={`h-(--control-height) w-(--control-height) items-center justify-center rounded-(--radius-control) ${MOTION_INTERACTIVE_CLASS} hover:bg-surface-2 active:bg-foreground/10 selected:bg-primary/12 focus-visible:ring-2 focus-visible:ring-primary disabled:opacity-45`}
    >
      <Icon
        src={props.icon}
        size={glyph()}
        class={props.selected ? "tint-primary" : "tint-foreground"}
      />
    </Button>
  );
}
