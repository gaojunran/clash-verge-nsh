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
import { bytes, byteRate, delayOf, latencyKey, nowOf, type ProxyView } from "../proxy-view";

type Version = Awaited<ReturnType<typeof Native.mihomoVersion>>;
type Configs = Awaited<ReturnType<typeof Native.mihomoConfigs>>;

// The two pushed numbers: Rust owns each value and TSX reads the accessor where it is
// shown, so a write updates that line and not the page around it.
const traffic = await Native.traffic();
const connections = await Native.connectionsCount();

/** The three modes mihomo runs in, in upstream's order and words. */
const MODES = [
  { mode: "rule", label: "home.components.clashMode.labels.rule", description: "home.components.clashMode.descriptions.rule" },
  { mode: "global", label: "home.components.clashMode.labels.global", description: "home.components.clashMode.descriptions.global" },
  { mode: "direct", label: "home.components.clashMode.labels.direct", description: "home.components.clashMode.descriptions.direct" },
] as const;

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

/** A pressable label: the shell has no button of its own, and its rows are this shape. */
function Action(props: { label: string; testID: string; active: () => boolean; disabled: () => boolean; onPress: () => void }) {
  return (
    <View
      role="button"
      testID={props.testID}
      accessibilityLabel={props.label}
      onPress={() => {
        if (!props.disabled()) props.onPress();
      }}
      class="rounded-(--radius) border px-3 py-1"
      classList={{
        "border-primary bg-primary": props.active(),
        "border-border hover:bg-muted active:bg-accent": !props.active(),
        "opacity-50": props.disabled(),
      }}
    >
      <Text
        class="text-xs"
        classList={{ "text-primary-foreground": props.active(), "text-card-foreground": !props.active() }}
      >
        {props.label}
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
  // Which group "the current node" is the choice of: GLOBAL in global mode, and in rule
  // mode the first group — `ProxyViewV1` draws the groups in the config's order, and
  // that first one is the profile's main selector.
  const group = () => {
    const drawn = view();
    if (!drawn) return null;
    if (mode() === "global") return drawn.global;
    if (mode() === "direct") return null;
    return drawn.groups[0] ?? null;
  };
  const node = () => {
    const drawn = view();
    const owner = group();
    return drawn && owner ? nowOf(drawn, owner) : null;
  };

  // Measuring writes the history the delay comes from, so the card re-reads the view
  // afterwards; a provider's node is measured on the provider's path, a core node on
  // its own (`api::delay`).
  const measure = async () => {
    const record = node();
    if (!record) return;
    const provider = record.source.kind === "provider" ? record.source.providerName : "";
    busy.set(true);
    try {
      await Native.mihomoDelay(record.source.proxyName, provider);
      await load();
    } catch (error) {
      failure.set(error instanceof Error ? error.message : String(error));
    } finally {
      busy.set(false);
    }
  };

  const latency = () => {
    const delay = delayOf(node() ?? undefined);
    const status = t(latencyKey(delay));
    return delay > 0 ? `${delay} ms · ${status}` : status;
  };

  return (
    <View class="gap-4">
      <Card title={t("home.components.clashInfo.title")}>
        <Row label={t("home.components.clashInfo.fields.coreVersion")} value={version()?.version ?? "—"} />
        <Row
          label={t("home.components.clashInfo.fields.mixedPort")}
          value={String(configs()?.mixedPort ?? "—")}
        />
        <Row label={t("settings.sections.clash.form.fields.logLevel")} value={configs()?.logLevel ?? "—"} />
      </Card>

      <Card title={t("home.page.cards.proxyMode")}>
        <View class="flex-row gap-2">
          {MODES.map((entry) => (
            <Action
              label={t(entry.label)}
              testID={`mode-${entry.mode}`}
              active={() => mode() === entry.mode}
              disabled={busy}
              onPress={() => void switchMode(entry.mode)}
            />
          ))}
        </View>
        <Text class="text-xs text-muted-foreground">
          {t(MODES.find((entry) => entry.mode === mode())?.description ?? MODES[0].description)}
        </Text>
      </Card>

      <Card title={t("home.components.currentProxy.title")}>
        <Row
          label={t("home.components.currentProxy.labels.group")}
          value={mode() === "direct" ? t("home.components.currentProxy.labels.directMode") : (group()?.name ?? "—")}
        />
        <Row
          label={t("home.components.currentProxy.labels.proxy")}
          value={node()?.name ?? t("home.components.currentProxy.labels.noActiveNode")}
        />
        <View class="flex-row items-center gap-3">
          <Text class="flex-1 text-sm text-muted-foreground">{latency()}</Text>
          <Action
            label={t("home.components.currentProxy.actions.refreshDelay")}
            testID="delay"
            active={() => false}
            disabled={() => busy() || node() === null}
            onPress={() => void measure()}
          />
        </View>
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
