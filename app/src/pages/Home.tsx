// The home page at P2-D (`docs/p2-runtime.md` §2): what the core is and what it is
// doing — the version and ports it reports, the mode it runs in, the node the first
// group picked, the traffic it moves, and how many connections it holds.
//
// Every number comes from the core's own API through the Rust extension. The web
// target has no core at all, so the calls reject there and the cards keep their dashes
// rather than printing zeroes as if they were measurements.
import { cleanup, effect, type JSX, signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import { Native } from "clash-verge-native";
import { bytes, byteRate, type ProxyGroup, type ProxyView } from "../proxy-view";
import { ClashModeCard } from "./ClashModeCard";
import { CurrentProxyCard } from "./CurrentProxyCard";

type Version = Awaited<ReturnType<typeof Native.mihomoVersion>>;
type Configs = Awaited<ReturnType<typeof Native.mihomoConfigs>>;

// The two pushed numbers: Rust owns each value and TSX reads the accessor where it is
// shown, so a write updates that line and not the page around it.
const traffic = await Native.traffic();
const connections = await Native.connectionsCount();

function Card(props: { title: string; children: JSX.Element }) {
  return (
    <View class="gap-2 rounded-(--radius) border border-border bg-card p-4">
      <Text class="text-sm font-medium text-card-foreground">{props.title}</Text>
      {props.children}
    </View>
  );
}

function Row(props: { label: string; value: string }) {
  return (
    <View class="flex-row items-center gap-4">
      <Text class="shrink-0 text-sm text-muted-foreground">{props.label}</Text>
      <Text class="flex-1 text-right text-sm text-card-foreground" style={{ numberOfLines: 1 }}>
        {props.value}
      </Text>
    </View>
  );
}

export function HomePage() {
  const version = signal<Version | null>(null);
  const configs = signal<Configs | null>(null);
  const view = signal<ProxyView | null>(null);
  const failure = signal("");
  const busy = signal(false);

  const load = async () => {
    try {
      const [reported, settings, raw] = await Promise.all([
        Native.mihomoVersion(),
        Native.mihomoConfigs(),
        Native.proxyView(),
      ]);
      version.set(reported);
      configs.set(settings);
      view.set(JSON.parse(raw) as ProxyView);
      failure.set("");
    } catch (error) {
      failure.set(error instanceof Error ? error.message : String(error));
    }
  };

  // The core is another process: it starts, restarts and stops under the app, and this
  // page is the one that says what it is doing, so the read follows it.
  const tick = setInterval(() => void load(), 2000);
  cleanup(() => clearInterval(tick));
  effect(() => void load());

  const switchMode = async (mode: string) => {
    busy.set(true);
    try {
      // The core applies this without a restart; re-reading is what makes the card
      // show what it did rather than what was asked for.
      await Native.mihomoPatchConfig(JSON.stringify({ mode }));
      await load();
    } catch (error) {
      failure.set(error instanceof Error ? error.message : String(error));
    } finally {
      busy.set(false);
    }
  };

  const mode = () => configs()?.mode ?? "";

  // Measuring writes the history the delays come from, so the card re-reads the view
  // afterwards. Upstream's button measures the whole group in view; each node is
  // measured on its own path, a provider's through the provider (`api::delay`).
  const measure = async (group: ProxyGroup) => {
    const drawn = view();
    if (!drawn) return;
    const records = group.members.flatMap((member) =>
      member.kind === "node" && drawn.records[member.recordId] ? [drawn.records[member.recordId]] : [],
    );
    busy.set(true);
    try {
      await Promise.all(
        records.map((record) =>
          Native.mihomoDelay(
            record.source.proxyName,
            record.source.kind === "provider" ? record.source.providerName : "",
          ),
        ),
      );
      await load();
    } catch (error) {
      failure.set(error instanceof Error ? error.message : String(error));
    } finally {
      busy.set(false);
    }
  };

  const select = async (group: string, node: string) => {
    busy.set(true);
    try {
      await Native.mihomoSelect(group, node);
      await load();
    } catch (error) {
      failure.set(error instanceof Error ? error.message : String(error));
    } finally {
      busy.set(false);
    }
  };

  return (
    <View class="gap-3">
      <CurrentProxyCard
        view={view()}
        mode={mode()}
        busy={busy()}
        onSelect={(group, node) => void select(group, node)}
        onMeasure={(group) => void measure(group)}
      />

      <ClashModeCard mode={mode()} busy={busy()} onSwitch={(next) => void switchMode(next)} />

      <Card title={t("home.components.clashInfo.title")}>
        <Row label={t("home.components.clashInfo.fields.coreVersion")} value={version()?.version ?? "—"} />
        <Row
          label={t("home.components.clashInfo.fields.mixedPort")}
          value={String(configs()?.mixedPort ?? "—")}
        />
        <Row label={t("settings.sections.clash.form.fields.logLevel")} value={configs()?.logLevel ?? "—"} />
      </Card>

      <Card title={t("home.page.cards.trafficStats")}>
        <Row label={t("home.components.traffic.legends.download")} value={byteRate(traffic().down)} />
        <Row label={t("home.components.traffic.legends.upload")} value={byteRate(traffic().up)} />
        {/* The rates a core reports are per second; the totals are what it has moved
            since it started, and the one number that moves when nothing is flowing. */}
        <Row label={t("shared.labels.downloaded")} value={bytes(traffic().downTotal)} />
        <Row label={t("shared.labels.uploaded")} value={bytes(traffic().upTotal)} />
      </Card>

      <Card title={t("home.components.traffic.metrics.activeConnections")}>
        <Text class="text-2xl font-semibold text-card-foreground">{String(connections())}</Text>
      </Card>

      <If when={failure() !== ""}>
        <Text class="text-xs text-destructive" style={{ numberOfLines: 3 }}>
          {failure()}
        </Text>
      </If>
    </View>
  );
}
