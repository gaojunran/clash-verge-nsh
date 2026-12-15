// The home page at P2-D (`docs/p2-runtime.md` §2): what the core is and what it is
// doing — the version and ports it reports, the mode it runs in, the node the first
// group picked, the traffic it moves, and how many connections it holds.
//
// Every number comes from the core's own API through the Rust extension. The web
// target has no core at all, so the calls reject there and the cards keep their dashes
// rather than printing zeroes as if they were measurements.
import { cleanup, effect, openUrl, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { Native } from "clash-verge-native";
import { perfMark } from "../perf";
import { afterFirstFrame } from "../first-frame";
import lightweightIcon from "../../assets/icons/ui/lightweight.svg";
import helpIcon from "../../assets/icons/ui/help.svg";
import settingsIcon from "../../assets/icons/nav/settings.svg";
import { HomeCardsDialog } from "../components/HomeCardsDialog";
import { IconButton } from "../components/IconButton";
import { PageScroll } from "../components/PageContent";
import { PageHeader } from "../components/PageHeader";
import { DEFAULT_HOME_CARDS, type HomeCardKey, parseHomeCards } from "../home-cards";
import { coreStartVersion } from "../core-start";
import { profileSummaryVersion } from "../profile-summary";
import { type ProxyGroup, type ProxyView } from "../proxy-view";
import { enterLightweightMode } from "../window";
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
type Summary = ReturnType<typeof Native.profileSummary>;
type AppInfo = ReturnType<typeof Native.appInfo>;
type SystemInfo = ReturnType<typeof Native.systemInfo>;

const EMPTY_SUMMARY: Summary = {
  current: null,
  items: [],
  chain: { merge: "", script: "", rules: "", proxies: "", groups: "" },
};

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function parseObject(text: string): Record<string, unknown> {
  try {
    const value = JSON.parse(text);
    return value !== null && typeof value === "object" && !Array.isArray(value)
      ? (value as Record<string, unknown>)
      : {};
  } catch {
    return {};
  }
}

export function HomePage(props: { onOpenProfiles: () => void; onOpenSettings: () => void }) {
  perfMark("home-render-start");
  const version = signal<Version | null>(null);
  const configs = signal<Configs | null>(null);
  const view = signal<ProxyView | null>(null);
  const status = signal<Status>(Native.coreStatus());
  const profiles = signal<Summary>(EMPTY_SUMMARY);
  const verge = signal<Record<string, unknown>>({});
  const info = signal<AppInfo | null>(null);
  const corePath = signal("");
  const systemInfo = signal<SystemInfo | null>(null);
  const failure = signal("");
  const busy = signal(false);
  const cards = signal<Record<string, boolean>>({ ...DEFAULT_HOME_CARDS });
  const ready = signal(false);
  const cardsOpen = signal(false);
  const cardsBusy = signal(false);
  const cardsError = signal("");

  let lastRaw = "";
  const load = async () => {
    perfMark("home-load-start");
    // profiles.yaml can change on the profiles page while this page is mounted.
    void Native.loadProfileSummary()
      .then((next) => profiles.set(next))
      .catch(() => {});
    try {
      const [reported, settings, raw] = await Promise.all([
        Native.mihomoVersion(),
        Native.mihomoConfigs(),
        Native.proxyView(),
      ]);
      perfMark("home-load-done");
      version.set(reported);
      configs.set(settings);
      if (raw !== lastRaw) {
        lastRaw = raw;
        view.set(JSON.parse(raw) as ProxyView);
      }
      status.set(Native.coreStatus());
      failure.set("");
    } catch (error) {
      failure.set(errorMessage(error));
    }
  };

  let active = true;
  let pageLoaded = false;
  const loadPage = async () => {
    try {
      const [summary, vergeRaw, appInfo, path, machine] = await Promise.all([
        Native.loadProfileSummary(),
        Native.loadVerge(),
        Native.loadAppInfo(),
        Native.loadCorePath(),
        Native.loadSystemInfo(),
      ]);
      if (!active) return;
      profiles.set(summary);
      verge.set(parseObject(vergeRaw));
      cards.set(parseHomeCards(vergeRaw));
      info.set(appInfo);
      corePath.set(path);
      systemInfo.set(machine);
      ready.set(true);
    } catch (error) {
      if (!active) return;
      failure.set(errorMessage(error));
    }
    pageLoaded = true;
    void load();
  };
  afterFirstFrame(() => void loadPage());
  cleanup(() => {
    active = false;
  });

  // The core is another process: it starts, restarts and stops under the app, and this
  // page is the one that says what it is doing, so the read follows it. The whole
  // proxy view is a much larger read than the status fields, so it follows on
  // upstream's 15-second cadence while the small fields keep their faster tick.
  const settingsTick = setInterval(() => {
    void (async () => {
      try {
        const [reported, settings] = await Promise.all([
          Native.mihomoVersion(),
          Native.mihomoConfigs(),
        ]);
        version.set(reported);
        configs.set(settings);
      } catch (error) {
        failure.set(errorMessage(error));
      }
      status.set(Native.coreStatus());
    })();
  }, 5000);
  const viewTick = setInterval(() => {
    void (async () => {
      try {
        const raw = await Native.proxyView();
        if (raw !== lastRaw) {
          lastRaw = raw;
          view.set(JSON.parse(raw) as ProxyView);
        }
        failure.set("");
      } catch (error) {
        failure.set(errorMessage(error));
      }
      status.set(Native.coreStatus());
    })();
  }, 15000);
  cleanup(() => {
    clearInterval(settingsTick);
    clearInterval(viewTick);
  });
  effect(() => {
    profileSummaryVersion();
    coreStartVersion();
    if (pageLoaded) void load();
  });

  const switchMode = async (mode: string) => {
    busy.set(true);
    try {
      // The core applies this without a restart; re-reading is what makes the card
      // show what it did rather than what was asked for.
      await Native.mihomoPatchConfig(JSON.stringify({ mode }));
      await load();
    } catch (error) {
      failure.set(errorMessage(error));
    } finally {
      busy.set(false);
    }
  };

  const mode = () => configs()?.mode ?? "";
  const shows = (key: HomeCardKey) => cards()[key] === true;

  const toggleCard = async (key: HomeCardKey, checked: boolean) => {
    if (cardsBusy()) return;
    const previous = cards();
    const next = { ...previous, [key]: checked };
    cards.set(next);
    cardsBusy.set(true);
    cardsError.set("");
    try {
      await Native.patchVerge(JSON.stringify({ home_cards: next }));
    } catch (error) {
      cards.set(previous);
      cardsError.set(errorMessage(error));
    } finally {
      cardsBusy.set(false);
    }
  };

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
      failure.set(errorMessage(error));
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
      failure.set(errorMessage(error));
    } finally {
      busy.set(false);
    }
  };

  const openManual = async () => {
    try {
      const result = await openUrl("https://clash-verge-rev.github.io/index.html");
      if (!result.opened) console.warn("manual: no browser handled the URL");
    } catch (error) {
      console.warn(`manual: ${errorMessage(error)}`);
    }
  };

  return (
    <View testID="home-page" class="flex-1 min-h-0">
      <PageHeader title={t("home.page.title")}>
        <IconButton
          testID="home-lightweight"
          icon={lightweightIcon}
          label={t("home.page.tooltips.lightweightMode")}
          onPress={enterLightweightMode}
        />
        <IconButton
          testID="home-manual"
          icon={helpIcon}
          label={t("home.page.tooltips.manual")}
          onPress={() => void openManual()}
        />
        <IconButton
          testID="home-cards-settings"
          icon={settingsIcon}
          label={t("home.page.tooltips.settings")}
          onPress={() => {
            cardsError.set("");
            cardsOpen.set(true);
          }}
        />
      </PageHeader>
      <PageScroll>
        <View class="grid grid-cols-12 gap-(--group-gap)">
            <View class="col-span-12">
              <UpdateCard />
            </View>
            <If when={shows("profile") && ready()}>
              <View class="col-span-6">
                <HomeProfileCard summary={profiles} onOpenProfiles={props.onOpenProfiles} />
              </View>
            </If>
            <If when={shows("proxy")}>
              <View class="col-span-6">
                <CurrentProxyCard
                  view={view()}
                  mode={mode()}
                  busy={busy()}
                  onSelect={(group, node) => void select(group, node)}
                  onMeasure={(group) => void measure(group)}
                />
              </View>
            </If>

            <If when={shows("network") && ready() && info()}>
              <View class="col-span-6">
                <NetworkCard verge={verge()} info={info()!} />
              </View>
            </If>
            <If when={shows("mode")}>
              <View class="col-span-6">
                <ClashModeCard mode={mode()} busy={busy()} onSwitch={(next) => void switchMode(next)} />
              </View>
            </If>

            <If when={shows("traffic")}>
              <View class="col-span-12">
                <TrafficStatsCard />
              </View>
            </If>

            <If when={shows("test")}>
              <View class="col-span-6">
                <TestCard />
              </View>
            </If>
            <If when={shows("ip")}>
              <View class="col-span-6">
                <IpInfoCard />
              </View>
            </If>

            <If when={shows("clashinfo") && ready() && info()}>
              <View class="col-span-6">
                <ClashInfoCard
                  version={version()}
                  configs={configs()}
                  status={status()}
                  failure={failure()}
                  info={info()!}
                  corePath={corePath()}
                  onReload={() => void load()}
                />
              </View>
            </If>
            <If when={shows("systeminfo") && ready() && systemInfo()}>
              <View class="col-span-6">
                <SystemInfoCard info={systemInfo()!} onOpenSettings={props.onOpenSettings} />
              </View>
            </If>
        </View>
      </PageScroll>
      <HomeCardsDialog
        open={cardsOpen}
        cards={cards}
        busy={cardsBusy}
        error={cardsError}
        onClose={() => cardsOpen.set(false)}
        onToggle={(key, checked) => void toggleCard(key, checked)}
      />
    </View>
  );
}
