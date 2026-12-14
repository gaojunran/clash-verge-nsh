// The profiles page at design batch 3 (`docs/design-spec.md` §4.4): the
// subscription entries of `profiles.yaml` as upstream's card list, the current one
// marked with the primary bar, plus the runtime-config actions and their result.
// Importing, updating or switching a subscription is P3, so no card action pretends
// to do it.
import { effect, Scroll, signal, Text, View } from "nsh";
import { t, type TranslationKey } from "nsh/i18n";
import { Native } from "clash-verge-native";
import checkCircle from "../../assets/icons/ui/check-circle.svg";
import generateIcon from "../../assets/icons/ui/generate.svg";
import retry from "../../assets/icons/ui/retry.svg";
import { Empty } from "../components/Empty";
import { ErrorState } from "../components/ErrorState";
import { Icon } from "../components/Icon";
import { IconButton } from "../components/IconButton";
import { Loading } from "../components/Loading";
import { PageHeader } from "../components/PageHeader";

type Summary = ReturnType<typeof Native.profileSummary>;
type Entry = Summary["items"][number];
type Generated = Awaited<ReturnType<typeof Native.generateConfig>>;

const TYPE_LABEL: Record<string, TranslationKey> = {
  local: "profiles.modals.profileForm.types.local",
  remote: "profiles.modals.profileForm.types.remote",
};

function typeLabel(type: string) {
  const key = TYPE_LABEL[type];
  return key ? t(key) : type;
}

function formatTime(unixSeconds: number): string {
  const date = new Date(unixSeconds * 1000);
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

function ProfileCard(props: {
  entry: () => Entry;
  selected: () => boolean;
  busy: () => boolean;
  onGenerate: () => void;
}) {
  const updated = () => {
    const value = props.entry().updated;
    return value && value > 0 ? formatTime(value) : "";
  };
  return (
    <View
      testID={`profile-${props.entry().uid}`}
      class="flex-row items-center gap-3 rounded-lg bg-card px-4 py-2"
      classList={{ "-ml-[3px] border-l-[3px] border-primary": props.selected() }}
    >
      <View class="min-w-0 flex-1 gap-0.5">
        <Text
          class="text-lg font-medium"
          classList={{
            "text-primary": props.selected(),
            "text-card-foreground": !props.selected(),
          }}
          style={{ numberOfLines: 1 }}
        >
          {props.entry().name || props.entry().uid}
        </Text>
        <Text class="text-sm text-muted-foreground" style={{ numberOfLines: 1 }}>
          {[typeLabel(props.entry().type), updated()].filter(Boolean).join(" · ")}
        </Text>
      </View>
      <If when={props.selected()}>
        <IconButton
          testID="profile-generate"
          icon={generateIcon}
          label={props.busy() ? t("shell.profiles.generating") : t("shell.profiles.generate")}
          disabled={props.busy()}
          onPress={props.onGenerate}
        />
      </If>
    </View>
  );
}

function RuntimeStatus(props: {
  busy: () => boolean;
  generated: () => Generated | null;
  failure: () => string | null;
  onRetry: () => void;
}) {
  return (
    <View testID="profiles-runtime" class="rounded-lg bg-card px-4 py-2">
      <If when={props.busy()}>
        <Loading label={t("shell.profiles.generating")} />
      </If>
      <If when={!props.busy() && props.failure() !== null}>
        <ErrorState
          title={t("shell.profiles.failed")}
          message={props.failure() ?? ""}
          onRetry={props.onRetry}
        />
      </If>
      <If when={!props.busy() && props.failure() === null && props.generated() !== null}>
        <View class="gap-1 py-1">
          <View class="flex-row items-center gap-2">
            <Icon src={checkCircle} size={16} class="tint-success" />
            <Text class="text-sm font-medium text-success">{t("shell.profiles.generated")}</Text>
          </View>
          <View class="flex-row items-center gap-2">
            <Text class="shrink-0 text-xs text-muted-foreground">{t("shell.profiles.path")}</Text>
            <View class="flex-1" selectable>
              <Text class="text-xs text-muted-foreground" style={{ numberOfLines: 1 }}>
                {props.generated()?.path ?? ""}
              </Text>
            </View>
          </View>
          <View class="flex-row items-center gap-2">
            <Text class="shrink-0 text-xs text-muted-foreground">{t("shell.profiles.keys")}</Text>
            <Text testID="profiles-keys" class="text-xs font-medium text-card-foreground">
              {String(props.generated()?.keys.length ?? 0)}
            </Text>
          </View>
          <Each of={logsOf(props.generated())}>
            {(line) => (
              <Text class="text-xs text-muted-foreground" style={{ numberOfLines: 2 }}>
                {line()}
              </Text>
            )}
          </Each>
        </View>
      </If>
    </View>
  );
}

// The chain logs as one list of readable lines: `Script warn: …` reads better in a
// card than a nested object, and the renderer's notes already carry their level.
function logsOf(generated: Generated | null) {
  const logs = (generated?.logs ?? {}) as Record<string, string[]>;
  return Object.entries(logs).flatMap(([uid, lines]) =>
    lines.map((line) => `${uid || "profile"} ${line}`),
  );
}

export function ProfilesPage() {
  const summary = signal<Summary>(Native.profileSummary());
  const generated = signal<Generated | null>(null);
  const failure = signal<string | null>(null);
  const busy = signal(false);

  const profiles = () =>
    summary().items.filter((item) => item.type === "local" || item.type === "remote");

  const generate = async () => {
    busy.set(true);
    failure.set(null);
    generated.set(null);
    try {
      generated.set(await Native.generateConfig());
      summary.set(Native.profileSummary());
    } catch (error) {
      failure.set(error instanceof Error ? error.message : String(error));
    } finally {
      busy.set(false);
    }
  };

  const reload = async () => {
    busy.set(true);
    failure.set(null);
    generated.set(null);
    try {
      await Native.reloadConfig();
      summary.set(Native.profileSummary());
    } catch (error) {
      failure.set(error instanceof Error ? error.message : String(error));
      busy.set(false);
      return;
    }
    busy.set(false);
    if (summary().current) await generate();
  };

  // Rendering on arrival is what this stage's page is for, and the numbers it
  // shows are the ones the core would read. With no current profile there is
  // nothing to render — and on the web target there are no files at all.
  let started = false;
  effect(() => {
    if (!started && summary().current) {
      started = true;
      void generate();
    }
  });

  return (
    <View testID="profiles-page" class="flex-1 bg-background">
      <PageHeader title={t("layout.components.navigation.tabs.profiles")}>
        <IconButton
          testID="profiles-reload"
          icon={retry}
          label={t("shared.actions.refresh")}
          disabled={busy()}
          onPress={() => void reload()}
        />
        <IconButton
          testID="profiles-generate"
          icon={generateIcon}
          label={busy() ? t("shell.profiles.generating") : t("shell.profiles.generate")}
          disabled={busy() || summary().current === null}
          onPress={() => void generate()}
        />
      </PageHeader>

      <Scroll class="flex-1">
        <View class="gap-3 px-2.5 py-2.5">
          <If when={busy() || failure() !== null || generated() !== null}>
            <RuntimeStatus
              busy={busy}
              generated={generated}
              failure={failure}
              onRetry={() => void generate()}
            />
          </If>

          <If
            when={profiles().length > 0}
            else={
              <View class="py-6">
                <Empty
                  text={t("shell.profiles.empty")}
                  hint={t("shell.profiles.emptyHint")}
                />
              </View>
            }
          >
            <View class="gap-3">
              <Each of={profiles()} key={(item) => item.uid}>
                {(entry) => (
                  <ProfileCard
                    entry={entry}
                    selected={() => entry().uid === summary().current}
                    busy={busy}
                    onGenerate={() => void generate()}
                  />
                )}
              </Each>
            </View>
          </If>
        </View>
      </Scroll>
    </View>
  );
}
