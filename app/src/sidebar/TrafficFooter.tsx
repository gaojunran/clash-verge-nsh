// The foot of the sidebar, as upstream's `LayoutTraffic` (`layout-traffic.tsx`): a
// sparkline of the last 30 seconds, the upload and download rates and the core's
// memory, then the appearance switch the shell adds there.
import { effect, signal, Text, View, type ImageAsset } from "nsh";
import { Line, Plot } from "nsh/base/plot";
import { t } from "nsh/i18n";
import { Native } from "clash-verge-native";
import { perfMark } from "../perf";
import down from "../../assets/icons/ui/down.svg";
import memoryIcon from "../../assets/icons/ui/memory.svg";
import themeDark from "../../assets/icons/ui/theme-dark.svg";
import themeLight from "../../assets/icons/ui/theme-light.svg";
import themeSystem from "../../assets/icons/ui/theme-system.svg";
import up from "../../assets/icons/ui/up.svg";
import { Icon } from "../components/Icon";
import { IconButton } from "../components/IconButton";
import { memoryUsage } from "../preferences";
import { trafficParts } from "../proxy-view";
import { setThemeMode, themeMode, type ThemeMode } from "../theme";

const traffic = await Native.traffic();
const memory = await Native.memory();

// Upstream's graph keeps 30 points (`traffic-graph.tsx:5`); one more keeps the left edge filled.
const POINTS = 31;

const THEMES: { mode: ThemeMode; icon: ImageAsset; label: "settings.sections.appearance.light" | "settings.sections.appearance.dark" | "settings.sections.appearance.system" }[] = [
  { mode: "light", icon: themeLight, label: "settings.sections.appearance.light" },
  { mode: "dark", icon: themeDark, label: "settings.sections.appearance.dark" },
  { mode: "system", icon: themeSystem, label: "settings.sections.appearance.system" },
];

function Metric(props: { icon: ImageAsset; iconClass: string; valueClass: string; bytes: number; suffix: string; label: string }) {
  const parts = () => trafficParts(props.bytes);
  return (
    <View accessibilityLabel={props.label} tooltip={<Text>{props.label}</Text>} class="h-6 flex-row items-center">
      <Icon src={props.icon} size={16} class={props.iconClass} />
      <Text class={`ml-2 flex-1 text-center text-base ${props.valueClass}`}>{parts()[0]}</Text>
      <Text class="w-[34px] text-right text-xs text-muted-foreground">{`${parts()[1]}${props.suffix}`}</Text>
    </View>
  );
}

export function TrafficFooter() {
  perfMark("traffic-footer-render-start");
  const samples = signal(Array.from({ length: POINTS }, () => ({ up: 0, down: 0 })));
  effect(() => {
    const { up: rateUp, down: rateDown } = traffic();
    perfMark("traffic-footer-update");
    samples.update((list) => [...list.slice(1), { up: rateUp, down: rateDown }]);
  });
  // A domain from zero keeps an idle link on the floor rather than in the middle.
  const peak = () => Math.max(1024, ...samples().flatMap((sample) => [sample.up, sample.down]));

  return (
    // Upstream's gaps are 6 (`layout-traffic.tsx:117-127`); 4 here keeps the eighth route
    // and the appearance row inside the default window.
    <View class="gap-1 px-5 pb-0.5">
      <Plot data={samples()} interactive={false} yScale={{ type: "linear", domain: [0, peak()] }} style={{ height: 60 }} class="w-full">
        <Line y="up" curve="natural" class="stroke-secondary stroke-2" />
        <Line y="down" curve="natural" class="stroke-primary stroke-2" />
      </Plot>
      <Metric
        icon={up}
        iconClass={traffic().up > 0 ? "tint-secondary" : "tint-foreground/26"}
        valueClass="text-secondary"
        bytes={traffic().up}
        suffix="/s"
        label={t("home.components.traffic.metrics.uploadSpeed")}
      />
      <Metric
        icon={down}
        iconClass={traffic().down > 0 ? "tint-primary" : "tint-foreground/26"}
        valueClass="text-primary"
        bytes={traffic().down}
        suffix="/s"
        label={t("home.components.traffic.metrics.downloadSpeed")}
      />
      <If when={memoryUsage()}>
        <Metric
          icon={memoryIcon}
          iconClass="tint-foreground/26"
          valueClass="text-muted-foreground"
          bytes={memory().inuse}
          suffix=""
          label={t("home.components.traffic.metrics.memoryUsage")}
        />
      </If>
      <View class="flex-row items-center justify-center gap-2">
        {THEMES.map((entry) => (
          <IconButton
            testID={`theme-${entry.mode}`}
            size="small"
            icon={entry.icon}
            label={t(entry.label)}
            selected={themeMode() === entry.mode}
            onPress={() => setThemeMode(entry.mode)}
          />
        ))}
      </View>
    </View>
  );
}
