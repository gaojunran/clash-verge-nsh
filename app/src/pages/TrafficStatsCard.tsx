// Upstream's `EnhancedTrafficStats` (`enhanced-traffic-stats.tsx`): a 240-sample
// rolling area graph over six stat tiles. The rates come from the core's pushed
// `/traffic` stream, the count from `/connections` and the heap from `/memory`.
import { effect, signal, View } from "nsh";
import { Area, Plot } from "nsh/base/plot";
import { t } from "nsh/i18n";
import { Native } from "clash-verge-native";
import cloudDownload from "../../assets/icons/ui/cloud-download.svg";
import cloudUpload from "../../assets/icons/ui/cloud-upload.svg";
import down from "../../assets/icons/ui/down.svg";
import link from "../../assets/icons/ui/link.svg";
import memoryIcon from "../../assets/icons/ui/memory.svg";
import speed from "../../assets/icons/ui/speed.svg";
import up from "../../assets/icons/ui/up.svg";
import { Card } from "../components/Card";
import { StatTile } from "../components/StatTile";
import { trafficParts } from "../proxy-view";

const traffic = await Native.traffic();
const connections = await Native.connectionsCount();
const memory = await Native.memory();

/** Upstream's graph keeps 240 points in a ring (`enhanced-canvas-traffic-graph.tsx`). */
const SAMPLES = 240;

interface Sample {
  t: number;
  up: number;
  down: number;
}

function RateTile(props: {
  testID: string;
  title: string;
  icon: typeof up;
  tone: "primary" | "secondary";
  bytes: number;
}) {
  const parts = () => trafficParts(props.bytes);
  return (
    <StatTile
      testID={props.testID}
      icon={props.icon}
      tone={props.tone}
      title={props.title}
      value={parts()[0]}
      unit={`${parts()[1]}/s`}
    />
  );
}

function TotalTile(props: {
  testID: string;
  title: string;
  icon: typeof up;
  tone: "primary" | "secondary" | "error";
  bytes: number;
}) {
  const parts = () => trafficParts(props.bytes);
  return (
    <StatTile
      testID={props.testID}
      icon={props.icon}
      tone={props.tone}
      title={props.title}
      value={parts()[0]}
      unit={parts()[1]}
    />
  );
}

export function TrafficStatsCard() {
  const samples = signal<Sample[]>(
    Array.from({ length: SAMPLES }, (_, t) => ({ t, up: 0, down: 0 })),
  );
  effect(() => {
    const { up: rateUp, down: rateDown } = traffic();
    samples.update((list) => [
      ...list.slice(1),
      { t: (list.at(-1)?.t ?? 0) + 1, up: rateUp, down: rateDown },
    ]);
  });

  const peak = () => Math.max(1024, ...samples().flatMap((sample) => [sample.up, sample.down]));
  const settings = JSON.parse(Native.verge()) as {
    traffic_graph?: boolean;
    enable_memory_usage?: boolean;
  };
  const showGraph = settings.traffic_graph ?? true;
  const showMemory = settings.enable_memory_usage ?? true;

  return (
    <Card title={t("home.page.cards.trafficStats")} icon={speed} tone="secondary">
      <View class="gap-2">
        <If when={showGraph}>
          <View class="h-[130px] overflow-hidden rounded-2xl border border-border bg-accent">
            <Plot
              data={samples()}
              x="t"
              yScale={{ type: "linear", domain: [0, peak()] }}
              interactive={false}
              class="w-full"
              style={{ height: 130 }}
            >
              <Area
                y1="down"
                curve="natural"
                backgroundClass="bg-linear-to-b from-down/40 to-transparent"
              />
              <Area
                y1="up"
                curve="natural"
                backgroundClass="bg-linear-to-b from-up/35 to-transparent"
              />
            </Plot>
          </View>
        </If>

        <View class="grid grid-cols-12 gap-2">
          <View class="col-span-4">
            <RateTile
              testID="traffic-up"
              title={t("home.components.traffic.metrics.uploadSpeed")}
              icon={up}
              tone="secondary"
              bytes={traffic().up}
            />
          </View>
          <View class="col-span-4">
            <RateTile
              testID="traffic-down"
              title={t("home.components.traffic.metrics.downloadSpeed")}
              icon={down}
              tone="primary"
              bytes={traffic().down}
            />
          </View>
          <View class="col-span-4">
            <StatTile
              testID="traffic-connections"
              icon={link}
              tone="success"
              title={t("home.components.traffic.metrics.activeConnections")}
              value={String(connections())}
              unit=""
            />
          </View>
          <View class="col-span-4">
            <TotalTile
              testID="traffic-uploaded"
              title={t("shared.labels.uploaded")}
              icon={cloudUpload}
              tone="secondary"
              bytes={traffic().upTotal}
            />
          </View>
          <View class="col-span-4">
            <TotalTile
              testID="traffic-downloaded"
              title={t("shared.labels.downloaded")}
              icon={cloudDownload}
              tone="primary"
              bytes={traffic().downTotal}
            />
          </View>
          <If when={showMemory}>
            <View class="col-span-4">
              <TotalTile
                testID="traffic-memory"
                title={t("home.components.traffic.metrics.memoryUsage")}
                icon={memoryIcon}
                tone="error"
                bytes={memory().inuse}
              />
            </View>
          </If>
        </View>
      </View>
    </Card>
  );
}
