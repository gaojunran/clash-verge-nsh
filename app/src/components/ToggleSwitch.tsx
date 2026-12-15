// The one toggle switch used across settings and pages: platform control-height
// track, primary checked color and hover/pressed/focus-visible/disabled states.
import { Switch } from "nsh/base";
import { controlChrome } from "../platform";

export function ToggleSwitch(props: {
  testID: string;
  label: string;
  checked: boolean;
  disabled?: boolean;
  onChange: (checked: boolean) => void;
}) {
  const chrome = controlChrome();
  return (
    <Switch
      testID={props.testID}
      accessibilityLabel={props.label}
      checked={props.checked}
      disabled={props.disabled}
      onChange={(event) => props.onChange(event.checked)}
      trackClass={chrome.toggleTrackClass}
      thumbClass={chrome.toggleThumbClass}
    />
  );
}
