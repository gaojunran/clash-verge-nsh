// The proxy-mode card as upstream draws it (`clash-mode-card.tsx`, in `home.tsx`'s
// `ClashModeEnhancedCard`): three raised buttons, the chosen one filled and tied by a
// line to the box that says what it does.
import { type ImageAsset, Text, View } from "nsh";
import { Button } from "nsh/base";
import { t, type TranslationKey } from "nsh/i18n";
import directIcon from "../../assets/icons/ui/mode-direct.svg";
import globalIcon from "../../assets/icons/ui/globe.svg";
import router from "../../assets/icons/ui/router.svg";
import ruleIcon from "../../assets/icons/ui/mode-rule.svg";
import { Card } from "../components/Card";
import { Icon } from "../components/Icon";

/** The three modes mihomo runs in, in upstream's order and words. */
const MODES = [
  { mode: "rule", icon: ruleIcon, label: "home.components.clashMode.labels.rule", description: "home.components.clashMode.descriptions.rule" },
  { mode: "global", icon: globalIcon, label: "home.components.clashMode.labels.global", description: "home.components.clashMode.descriptions.global" },
  { mode: "direct", icon: directIcon, label: "home.components.clashMode.labels.direct", description: "home.components.clashMode.descriptions.direct" },
] as const satisfies readonly { mode: string; icon: ImageAsset; label: TranslationKey; description: TranslationKey }[];

export function ClashModeCard(props: { mode: string; busy: boolean; onSwitch: (mode: string) => void }) {
  const description = () => {
    const current = MODES.find((entry) => entry.mode === props.mode);
    // Upstream's words for a card that could not read the mode from the core.
    return current ? t(current.description) : t("home.components.clashMode.errors.communication");
  };

  return (
    <Card title={t("home.page.cards.proxyMode")} icon={router} tone="info">
      <View class="flex-row justify-center gap-2 py-2">
        {MODES.map((entry) => (
          <Button
            testID={`mode-${entry.mode}`}
            accessibilityLabel={t(entry.label)}
            selected={props.mode === entry.mode}
            disabled={props.busy}
            onPress={() => props.onSwitch(entry.mode)}
            class="relative flex-row items-center justify-center gap-2 rounded-xl bg-muted px-4 py-2.5 transition hover:-translate-y-px active:translate-y-px selected:bg-primary"
          >
            <Icon src={entry.icon} size={20} class={props.mode === entry.mode ? "tint-primary-foreground" : "tint-foreground"} />
            <Text
              class={props.mode === entry.mode ? "text-sm font-semibold text-primary-foreground" : "text-sm text-foreground"}
            >
              {t(entry.label)}
            </Text>
            <If when={props.mode === entry.mode}>
              <View class="absolute -bottom-4 left-1/2 h-4 w-0.5 -translate-x-1/2 bg-primary" />
            </If>
          </Button>
        ))}
      </View>
      <View class="my-2 items-center">
        <View class="w-[95%] rounded-lg border border-primary bg-muted p-1.5">
          <Text class="text-center text-xs text-muted-foreground">{description()}</Text>
        </View>
      </View>
    </Card>
  );
}
