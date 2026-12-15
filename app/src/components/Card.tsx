// A grouped surface (`docs/native-design-plan.md` §3.4/§5.2): a single-color icon,
// a title and optional actions over the body, with no colored plate or title divider.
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
  tone?: Tone;
  /** The icon's own color where it says more than the plate (a latency's). */
  iconTone?: Tone | "neutral";
  iconLabel?: string;
  action?: JSX.Element;
  noPadding?: boolean;
  testID?: string;
  children: JSX.Element;
}) {
  return (
    <View testID={props.testID} class="h-full rounded-(--radius-surface) bg-surface">
      <View class="flex-row items-center gap-2 px-3 pt-2.5 pb-1.5">
        <View accessibilityLabel={props.iconLabel} class="size-4 shrink-0 items-center justify-center">
          <Icon src={props.icon} size={16} class={TINT[props.iconTone ?? "neutral"]} />
        </View>
        <Text class="flex-1 text-sm font-semibold text-foreground" style={{ numberOfLines: 1 }}>
          {props.title}
        </Text>
        <If when={props.action}>
          <View class="ml-2 shrink-0 flex-row items-center gap-2">{props.action}</View>
        </If>
      </View>
      <View class={props.noPadding ? "" : "px-3 pb-3"}>{props.children}</View>
    </View>
  );
}
