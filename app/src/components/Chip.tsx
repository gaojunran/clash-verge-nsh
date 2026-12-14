// MUI's small `Chip` as upstream uses it: filled in a tone for a delay or a mode,
// outlined for a capability (`current-proxy-card.tsx:1118-1145`).
import { Text, View } from "nsh";

export type ChipTone = "neutral" | "primary" | "success" | "warning" | "error";

// The text on a filled chip is MUI's contrast text for that color, which for
// success flips between the two themes.
const FILLED: Record<ChipTone, [string, string]> = {
  neutral: ["bg-foreground/8", "text-foreground"],
  primary: ["bg-primary", "text-primary-foreground"],
  success: ["bg-success", "text-white dark:text-black/87"],
  warning: ["bg-warning", "text-black/87"],
  error: ["bg-destructive", "text-destructive-foreground"],
};

const SOFT: Record<ChipTone, [string, string]> = {
  neutral: ["bg-foreground/8", "text-foreground"],
  primary: ["bg-primary/10", "text-primary"],
  success: ["bg-success/10", "text-success"],
  warning: ["bg-warning/10", "text-warning"],
  error: ["bg-destructive/10", "text-destructive"],
};

const OUTLINED: Record<ChipTone, [string, string]> = {
  neutral: ["border-foreground/25", "text-foreground"],
  primary: ["border-primary/50", "text-primary"],
  success: ["border-success/50", "text-success"],
  warning: ["border-warning/50", "text-warning"],
  error: ["border-destructive/50", "text-destructive"],
};

export function Chip(props: { label: string; tone?: ChipTone; outlined?: boolean; soft?: boolean }) {
  const look = () => (props.outlined ? OUTLINED : props.soft ? SOFT : FILLED)[props.tone ?? "neutral"];
  return (
    <View
      class={`h-6 shrink-0 justify-center rounded-full px-2 ${props.outlined ? "border" : ""} ${look()[0]}`}
    >
      <Text class={`text-[13px] ${look()[1]}`}>{props.label}</Text>
    </View>
  );
}
