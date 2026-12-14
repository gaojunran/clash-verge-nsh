// The profiles page at its P2-B stage: what `profiles.yaml` holds — the current
// profile and the chain it renders through — plus the one action this stage has,
// rendering that profile into `<home>/clash-verge.yaml` (`docs/p2-runtime.md`
// §2 P2-B). Adding and refreshing a subscription is P3, so nothing here writes
// the index.
import { effect, signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import { Native } from "clash-verge-native";
import { CardRow } from "../components/CardRow";

type Summary = ReturnType<typeof Native.profileSummary>;
type Generated = Awaited<ReturnType<typeof Native.generateConfig>>;

// A pressable row in the card's footer: the app has no button component of its
// own yet, and the sidebar's rows are the same shape.
function Action(props: { label: string; disabled: boolean; onPress: () => void }) {
  return (
    <View
      onPress={() => {
        if (!props.disabled) props.onPress();
      }}
      class="flex-row items-center justify-center rounded-md border border-border px-3 py-1.5"
      classList={{ "bg-primary/15": !props.disabled, "opacity-50": props.disabled }}
    >
      <Text class="text-sm text-card-foreground">{props.label}</Text>
    </View>
  );
}

// One entry of `profiles.yaml`: the type the renderer dispatches on, the name the
// user gave it, and the uid it is known by.
function Entry(props: { entry: () => Summary["items"][number]; current: () => boolean }) {
  return (
    <View class="flex-row items-center gap-3">
      <Text
        class="w-16 shrink-0 text-xs text-muted-foreground"
        classList={{ "font-medium text-primary": props.current() }}
      >
        {props.entry().type}
      </Text>
      <Text class="flex-1 text-sm text-card-foreground" style={{ numberOfLines: 1 }}>
        {props.entry().name || props.entry().uid}
      </Text>
      <Text class="shrink-0 text-xs text-muted-foreground">{props.entry().uid}</Text>
    </View>
  );
}

function SummaryCard(props: { summary: Summary }) {
  const current = () => props.summary.current;
  const name = () =>
    props.summary.items.find((item) => item.uid === current())?.name ?? current() ?? "";
  return (
    <View class="gap-2 rounded-(--radius) border border-border bg-card p-4">
      {/* The file this card shows, as a name rather than a translation. */}
      <Text class="text-sm font-medium text-card-foreground">profiles.yaml</Text>
      <If
        when={current() !== null}
        else={<CardRow label={t("shell.profiles.current")} value={t("shell.profiles.empty")} />}
      >
        <CardRow label={t("shell.profiles.current")} value={name()} />
        <CardRow
          label={t("shell.profiles.chain")}
          value={[
            props.summary.chain.merge,
            props.summary.chain.script,
            props.summary.chain.rules,
            props.summary.chain.proxies,
            props.summary.chain.groups,
          ].join(" · ")}
        />
        <View class="gap-1">
          <Text class="text-xs text-muted-foreground">{t("shell.profiles.items")}</Text>
          <Each of={props.summary.items}>
            {(entry) => <Entry entry={entry} current={() => entry().uid === current()} />}
          </Each>
        </View>
      </If>
    </View>
  );
}

// What the last render produced: the file the core reads, how many keys the
// pipeline saw, and what the chain items said (a merge or script that sets an
// app-owned key is noted there).
function RuntimeCard(props: {
  generated: () => Generated | null;
  failure: () => string | null;
  busy: () => boolean;
  onGenerate: () => void;
}) {
  const keyCount = () => props.generated()?.keys.length ?? 0;
  return (
    <View class="gap-2 rounded-(--radius) border border-border bg-card p-4">
      <Text class="text-sm font-medium text-card-foreground">{t("shell.profiles.runtime")}</Text>
      <CardRow label={t("shell.profiles.keys")} value={String(keyCount())} />
      <If when={props.generated() !== null}>
        <CardRow label={t("shell.profiles.path")} value={props.generated()?.path ?? "—"} />
      </If>
      <Each of={logsOf(props.generated())}>
        {(line) => (
          <Text class="text-xs text-muted-foreground" style={{ numberOfLines: 2 }}>
            {line()}
          </Text>
        )}
      </Each>
      <If when={props.failure() !== null}>
        <Text class="text-xs text-destructive">{t("shell.profiles.failed")}</Text>
        <Text class="text-xs text-muted-foreground" style={{ numberOfLines: 3 }}>
          {props.failure() ?? ""}
        </Text>
      </If>
      <View class="flex-row pt-1">
        <Action
          label={props.busy() ? t("shell.profiles.generating") : t("shell.profiles.generate")}
          disabled={props.busy()}
          onPress={props.onGenerate}
        />
      </View>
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
  const summary = Native.profileSummary();
  const generated = signal<Generated | null>(null);
  const failure = signal<string | null>(null);
  const busy = signal(false);

  const generate = async () => {
    busy.set(true);
    failure.set(null);
    try {
      generated.set(await Native.generateConfig());
    } catch (error) {
      failure.set(error instanceof Error ? error.message : String(error));
    } finally {
      busy.set(false);
    }
  };

  // Rendering on arrival is what this stage's page is for, and the numbers it
  // shows are the ones the core would read. With no current profile there is
  // nothing to render — and on the web target there are no files at all.
  effect(() => {
    if (summary.current) void generate();
  });

  return (
    <View class="gap-4">
      <SummaryCard summary={summary} />
      <RuntimeCard
        generated={generated}
        failure={failure}
        busy={busy}
        onGenerate={() => void generate()}
      />
    </View>
  );
}
