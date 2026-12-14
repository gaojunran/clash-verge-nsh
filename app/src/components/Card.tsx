// Upstream's `EnhancedCard` (`src/components/home/enhanced-card.tsx`): a header of an
// icon plate, an 18/500 title and the card's actions over a divider, then the body.
import { type ImageAsset, type JSX, Text, View } from "nsh";
import { Icon } from "./Icon";

export type Tone = "primary" | "secondary" | "info" | "success" | "warning" | "error";

const PLATE: Record<Tone, string> = {
  primary: "bg-primary/12",
  secondary: "bg-secondary/12",
  info: "bg-info/12",
  success: "bg-success/12",
  warning: "bg-warning/12",
  error: "bg-destructive/12",
};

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
  const tone = () => props.tone ?? "primary";
  return (
    <View testID={props.testID} class="h-full rounded-2xl bg-card">
      <View class="flex-row items-center border-b border-border px-4 py-2">
        <View
          accessibilityLabel={props.iconLabel}
          class={`mr-3 size-[38px] shrink-0 items-center justify-center rounded-xl ${PLATE[tone()]}`}
        >
          <Icon src={props.icon} class={TINT[props.iconTone ?? tone()]} />
        </View>
        <Text class="flex-1 text-lg font-medium text-card-foreground" style={{ numberOfLines: 1 }}>
          {props.title}
        </Text>
        <If when={props.action}>
          <View class="ml-4 shrink-0 flex-row items-center gap-2">{props.action}</View>
        </If>
      </View>
      <View class={props.noPadding ? "" : "p-4"}>{props.children}</View>
    </View>
  );
}
