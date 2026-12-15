// MUI's small `Switch` as the settings and home cards draw it: a checked-track
// tinted with the primary color and a travelling thumb.
import { Switch } from "nsh/base";

export function ToggleSwitch(props: {
  testID: string;
  label: string;
  checked: boolean;
  disabled?: boolean;
  onChange: (checked: boolean) => void;
}) {
  return (
    <Switch
      testID={props.testID}
      accessibilityLabel={props.label}
      checked={props.checked}
      disabled={props.disabled}
      onChange={(event) => props.onChange(event.checked)}
      trackClass="w-9 rounded-full bg-foreground/20 p-0.5 transition-colors checked:bg-primary"
      thumbClass="size-4 rounded-full bg-white transition-transform checked:translate-x-4"
    />
  );
}
