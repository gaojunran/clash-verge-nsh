// A frameless grouped surface (`docs/native-design-plan.md` §5.3 B3): a neutral
// `surface` with one monochrome 18px icon and a spacing-separated header — no
// border, shadow, colored icon plate or title divider. `iconTone` is reserved for
// icons that carry status (e.g. signal bars).
import { type ImageAsset, type JSX, Text, View } from "nsh";
import { Icon } from "./Icon";

export type Tone = "primary" | "secondary" | "info" | "success" | "warning" | "error";

export const TINT: Record<Tone | "neutral", string> = {
  neutral: "tint-muted-foreground",
  primary: "tint-primary",
  secondary: "tint-secondary",
  info: "tint-info",
  success: "tint-success",
  warning: "tint-warning",
  error: "tint-destructive",
};

export function Card(props: {
  title: string;
  icon: ImageAsset;
  /** Kept for call-site compatibility; grouped surfaces use a monochrome icon. */
  tone?: Tone;
  /** Kept for call-site compatibility; status is shown in the body, not the icon. */
  iconTone?: Tone | "neutral";
  iconLabel?: string;
  action?: JSX.Element;
  noPadding?: boolean;
  testID?: string;
  children: JSX.Element;
}) {
  return (
    <View testID={props.testID} class="h-full rounded-(--radius-surface) bg-surface">
      <View class="flex-row items-center gap-2 px-4 pt-3 pb-2">
        <View accessibilityLabel={props.iconLabel} class="shrink-0">
          <Icon src={props.icon} size={18} class={TINT[props.iconTone ?? "neutral"]} />
        </View>
        <Text class="flex-1 text-sm font-semibold text-foreground" style={{ numberOfLines: 1 }}>
          {props.title}
        </Text>
        <If when={props.action}>
          <View class="ml-2 shrink-0 flex-row items-center gap-2">{props.action}</View>
        </If>
      </View>
      <View class={props.noPadding ? "" : "px-4 pb-4"}>{props.children}</View>
    </View>
  );
}
