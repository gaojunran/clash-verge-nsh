// The proxy-mode card: the same segmented control as the proxies page header.
import { Text, View } from "nsh";
import { t, type TranslationKey } from "nsh/i18n";
import directIcon from "../../assets/icons/ui/mode-direct.svg";
import globalIcon from "../../assets/icons/ui/globe.svg";
import router from "../../assets/icons/ui/router.svg";
import ruleIcon from "../../assets/icons/ui/mode-rule.svg";
import { Card } from "../components/Card";
import { SegmentedControl } from "../components/SegmentedControl";

/** The three modes mihomo runs in, in upstream's order and words. */
const MODES = [
  { mode: "rule", icon: ruleIcon, label: "home.components.clashMode.labels.rule", description: "home.components.clashMode.descriptions.rule" },
  { mode: "global", icon: globalIcon, label: "home.components.clashMode.labels.global", description: "home.components.clashMode.descriptions.global" },
  { mode: "direct", icon: directIcon, label: "home.components.clashMode.labels.direct", description: "home.components.clashMode.descriptions.direct" },
] as const satisfies readonly { mode: string; icon: import("nsh").ImageAsset; label: TranslationKey; description: TranslationKey }[];

export function ClashModeCard(props: { mode: string; busy: boolean; onSwitch: (mode: string) => void }) {
  const description = () => {
    const current = MODES.find((entry) => entry.mode === props.mode);
    // Upstream's words for a card that could not read the mode from the core.
    return current ? t(current.description) : t("home.components.clashMode.errors.communication");
  };

  return (
    <Card title={t("home.page.cards.proxyMode")} icon={router} tone="info">
      <View class="py-2">
        <SegmentedControl
          items={MODES.map((entry) => ({
            value: entry.mode,
            label: t(entry.label),
            icon: entry.icon,
            testID: `mode-${entry.mode}`,
          }))}
          value={props.mode}
          disabled={props.busy}
          onChange={props.onSwitch}
        />
      </View>
      <View class="my-2 items-center">
        <View class="w-[95%] rounded-(--radius-control) border border-separator bg-surface-2 p-1.5">
          <Text class="text-center text-xs text-muted-foreground">{description()}</Text>
        </View>
      </View>
    </Card>
  );
}
