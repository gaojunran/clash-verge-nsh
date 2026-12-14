// One raised mode button (`clash-mode-card.tsx`): the active one is filled primary
// and carries the 2×16 line down to the description box.
import { type ImageAsset, Text, View } from "nsh";
import { Button } from "nsh/base";
import { Icon } from "./Icon";

export function ModeButton(props: {
  testID?: string;
  label: string;
  icon: ImageAsset;
  selected: boolean;
  disabled?: boolean;
  onPress: () => void;
}) {
  return (
    <Button
      testID={props.testID}
      accessibilityLabel={props.label}
      selected={props.selected}
      disabled={props.disabled}
      onPress={props.onPress}
      class="relative flex-row items-center justify-center gap-2 rounded-xl bg-muted px-4 py-2.5 transition hover:-translate-y-px active:translate-y-px selected:bg-primary"
    >
      <Icon
        src={props.icon}
        size={20}
        class={props.selected ? "tint-primary-foreground" : "tint-foreground"}
      />
      <Text
        class={
          props.selected
            ? "text-sm font-semibold text-primary-foreground"
            : "text-sm text-foreground"
        }
      >
        {props.label}
      </Text>
      <If when={props.selected}>
        <View class="absolute -bottom-4 left-1/2 h-4 w-0.5 -translate-x-1/2 bg-primary" />
      </If>
    </Button>
  );
}
