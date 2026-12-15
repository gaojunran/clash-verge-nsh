// The home page at P2-D (`docs/p2-runtime.md` §2): what the core is and what it is
// doing — the version and ports it reports, the mode it runs in, the node the first
// group picked, the traffic it moves, and how many connections it holds.
//
// Every number comes from the core's own API through the Rust extension. The web
// target has no core at all, so the calls reject there and the cards keep their dashes
// rather than printing zeroes as if they were measurements.
import { cleanup, effect, signal, View } from "nsh";
import { Native } from "clash-verge-native";
import { type ProxyGroup, type ProxyView } from "../proxy-view";
import { ClashInfoCard } from "./ClashInfoCard";
import { ClashModeCard } from "./ClashModeCard";
import { CurrentProxyCard } from "./CurrentProxyCard";
import { HomeProfileCard } from "./HomeProfileCard";
import { IpInfoCard } from "./IpInfoCard";
import { NetworkCard } from "./NetworkCard";
import { SystemInfoCard } from "./SystemInfoCard";
import { TestCard } from "./TestCard";
import { TrafficStatsCard } from "./TrafficStatsCard";
import { UpdateCard } from "./UpdateCard";

type Version = Awaited<ReturnType<typeof Native.mihomoVersion>>;
type Configs = Awaited<ReturnType<typeof Native.mihomoConfigs>>;
type Status = ReturnType<typeof Native.coreStatus>;

export function HomePage(props: { onOpenProfiles: () => void; onOpenSettings: () => void }) {
  const version = signal<Version | null>(null);
  const configs = signal<Configs | null>(null);
  const view = signal<ProxyView | null>(null);
  const status = signal<Status>(Native.coreStatus());
  const profiles = signal(Native.profileSummary());
  const failure = signal("");
  const busy = signal(false);

  const load = async () => {
    // profiles.yaml can change on the profiles page while this page is mounted.
    profiles.set(Native.profileSummary());
    try {
      const [reported, settings, raw] = await Promise.all([
        Native.mihomoVersion(),
        Native.mihomoConfigs(),
        Native.proxyView(),
      ]);
      version.set(reported);
      configs.set(settings);
      view.set(JSON.parse(raw) as ProxyView);
      status.set(Native.coreStatus());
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
    <View class="grid grid-cols-12 gap-3">
      <View class="col-span-12">
        <UpdateCard />
      </View>
      <View class="col-span-6">
        <HomeProfileCard summary={profiles} onOpenProfiles={props.onOpenProfiles} />
      </View>
      <View class="col-span-6">
        <CurrentProxyCard
          view={view()}
          mode={mode()}
          busy={busy()}
          onSelect={(group, node) => void select(group, node)}
          onMeasure={(group) => void measure(group)}
        />
      </View>

      <View class="col-span-6">
        <NetworkCard />
      </View>
      <View class="col-span-6">
        <ClashModeCard mode={mode()} busy={busy()} onSwitch={(next) => void switchMode(next)} />
      </View>

      <View class="col-span-12">
        <TrafficStatsCard />
      </View>

      <View class="col-span-6">
        <TestCard />
      </View>
      <View class="col-span-6">
        <IpInfoCard />
      </View>

      <View class="col-span-6">
        <ClashInfoCard
          version={version()}
          configs={configs()}
          status={status()}
          failure={failure()}
          onReload={() => void load()}
        />
      </View>
      <View class="col-span-6">
        <SystemInfoCard onOpenSettings={props.onOpenSettings} />
      </View>
    </View>
  );
}
