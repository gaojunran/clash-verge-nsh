// A text field with the platform control-height, radius-control and a primary
// focus ring (`docs/native-design-plan.md` §5.2).
import { Input as BaseInput, type InputProps } from "nsh/base";
import { MOTION_INTERACTIVE_CLASS } from "../motion";

export const INPUT_BASE_CLASS =
  "h-(--control-height) min-w-0 rounded-(--radius-control) border border-input bg-surface px-2.5 " +
  `text-sm text-foreground placeholder:text-muted-foreground ${MOTION_INTERACTIVE_CLASS} ` +
  "hover:border-foreground/35 focus:border-primary " +
  "focus:ring-2 focus:ring-primary/30 disabled:opacity-45";

export function Input(props: InputProps) {
  const extra = props.class ?? "";
  return <BaseInput {...props} class={`${INPUT_BASE_CLASS} ${extra}`} />;
}
