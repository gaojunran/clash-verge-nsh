// The app's button: one control-height, radius-control and four variants
// (primary/secondary/ghost/danger) with hover, pressed, focus-visible and
// disabled states (`docs/native-design-plan.md` §5.2).
import { type JSX, Text } from "nsh";
import { Button as BaseButton } from "nsh/base";

export type ButtonVariant = "primary" | "secondary" | "ghost" | "danger";

const VARIANT: Record<ButtonVariant, { root: string; text: string }> = {
  primary: {
    root: "border-primary bg-primary hover:bg-primary/90 active:bg-primary/80",
    text: "text-primary-foreground",
  },
  secondary: {
    root: "border-border bg-surface hover:bg-surface-2 active:bg-foreground/10",
    text: "text-foreground",
  },
  ghost: {
    root: "border-transparent bg-transparent hover:bg-surface-2 active:bg-foreground/10",
    text: "text-foreground",
  },
  danger: {
    root: "border-destructive bg-destructive hover:bg-destructive/90 active:bg-destructive/80",
    text: "text-destructive-foreground",
  },
};

export const BUTTON_BASE_CLASS =
  "h-(--control-height) shrink-0 flex-row items-center justify-center gap-1.5 rounded-(--radius-control) " +
  "border px-3 text-sm font-medium transition-colors duration-[120ms] active:duration-[80ms] " +
  "motion-reduce:transition-none focus-visible:ring-2 focus-visible:ring-primary disabled:opacity-45";

export function buttonClass(variant: ButtonVariant = "secondary", extra = ""): string {
  return `${BUTTON_BASE_CLASS} ${VARIANT[variant].root} ${extra}`;
}

export function Button(props: {
  testID?: string;
  accessibilityLabel?: string;
  variant?: ButtonVariant;
  /** Text-only content; omit when passing children. */
  label?: string;
  children?: JSX.Element;
  disabled?: boolean;
  selected?: boolean;
  onPress: () => void;
  class?: string;
}) {
  const variant = () => props.variant ?? "secondary";
  const look = () => VARIANT[variant()];
  return (
    <BaseButton
      testID={props.testID}
      accessibilityLabel={props.accessibilityLabel}
      disabled={props.disabled}
      selected={props.selected}
      onPress={props.onPress}
      class={buttonClass(variant(), props.class ?? "")}
    >
      <If
        when={props.children}
        else={
          <Text class={`text-sm font-medium ${look().text}`}>{props.label ?? ""}</Text>
        }
      >
        {props.children}
      </If>
    </BaseButton>
  );
}
