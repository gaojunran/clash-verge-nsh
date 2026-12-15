// A compact label: neutral surface and text, with a state dot or text color for
// semantic tones; no filled color capsules (`docs/native-design-plan.md` §5.2).
import { Text, View } from "nsh";

export type ChipTone = "neutral" | "primary" | "success" | "warning" | "error";

const TEXT: Record<ChipTone, string> = {
  neutral: "text-muted-foreground",
  primary: "text-primary",
  success: "text-success",
  warning: "text-warning",
  error: "text-destructive",
};

const DOT: Record<ChipTone, string> = {
  neutral: "bg-muted-foreground",
  primary: "bg-primary",
  success: "bg-success",
  warning: "bg-warning",
  error: "bg-destructive",
};

export function Chip(props: { label: string; tone?: ChipTone; outlined?: boolean }) {
  const tone = () => props.tone ?? "neutral";
  return (
    <View
      class={`h-6 shrink-0 flex-row items-center gap-1.5 rounded-full border border-separator px-2 ${
        props.outlined ? "bg-transparent" : "bg-surface-2"
      }`}
    >
      <If when={tone() !== "neutral"}>
        <View class={`size-1.5 shrink-0 rounded-full ${DOT[tone()]}`} />
      </If>
      <Text class={`text-(length:--text-caption) font-medium ${TEXT[tone()]}`}>{props.label}</Text>
    </View>
  );
}
