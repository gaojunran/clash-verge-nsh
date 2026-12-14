// The core as the native side sees it (P2-C, `docs/p2-runtime.md` §2): whether it runs,
// which binary it would run, and what can be done about it. Both the home and the
// settings page show this panel, because the core's state is the app's state.
import { cleanup, signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import { Native } from "clash-verge-native";

type Status = ReturnType<typeof Native.coreStatus>;

// The core can also stop on its own — a crash, a signal — so the panel follows the
// process rather than the last button pressed.
const POLL = 1000;

function Field(props: { label: string; value: string }) {
  return (
    <View class="flex-row items-center gap-4">
      <Text class="shrink-0 text-sm text-muted-foreground">{props.label}</Text>
      <Text class="flex-1 text-right text-sm text-card-foreground" style={{ numberOfLines: 1 }}>
        {props.value}
      </Text>
    </View>
  );
}

function Action(props: { label: string; primary?: boolean; disabled?: boolean; onPress: () => void }) {
  const tone = props.primary
    ? "border-primary bg-primary"
    : "border-border hover:bg-muted active:bg-accent";
  const text = props.primary ? "text-primary-foreground" : "text-card-foreground";
  return (
    <View
      role="button"
      accessibilityLabel={props.label}
      onPress={props.disabled ? undefined : props.onPress}
      class={`rounded-(--radius) border px-3 py-1 ${tone} ${props.disabled ? "opacity-50" : ""}`}
    >
      <Text class={`text-xs ${text}`}>{props.label}</Text>
    </View>
  );
}

export function CorePanel() {
  const status = signal<Status>(Native.coreStatus());
  // `coreVersion()` runs `<core> -v`, so it is read once and again after a download.
  const installed = signal("");
  const failure = signal("");
  const busy = signal(false);

  const refresh = () => status.set(Native.coreStatus());
  const tick = setInterval(refresh, POLL);
  cleanup(() => clearInterval(tick));

  const readInstalled = async () => {
    try {
      installed.set(await Native.coreVersion());
    } catch {
      installed.set("");
    }
  };
  readInstalled();

  const run = async (action: () => Promise<unknown>) => {
    busy.set(true);
    failure.set("");
    try {
      await action();
    } catch (error) {
      failure.set(String(error));
    }
    busy.set(false);
    refresh();
  };

  const running = () => status().mode === "sidecar";
  const error = () => failure() || status().lastError;

  return (
    <View class="gap-2 rounded-(--radius) border border-border bg-card p-4">
      <View class="flex-row items-center gap-2">
        <Text class="text-sm font-medium text-card-foreground">{t("shell.core.title")}</Text>
        <View
          class={`rounded-(--radius) px-2 py-0.5 ${running() ? "bg-primary" : "border border-border"}`}
        >
          <Text class={`text-xs ${running() ? "text-primary-foreground" : "text-muted-foreground"}`}>
            {running() ? t("shell.core.running") : t("shell.core.notRunning")}
          </Text>
        </View>
        <View class="flex-1" />
        <Action
          label={t("shell.core.start")}
          primary
          disabled={busy() || running()}
          onPress={() => run(() => Native.coreStart())}
        />
        <Action label={t("shell.core.restart")} disabled={busy() || !running()} onPress={() => run(() => Native.coreRestart())} />
        <Action label={t("shell.core.stop")} disabled={busy() || !running()} onPress={() => run(() => Native.coreStop())} />
      </View>

      <Field label={t("shell.core.path")} value={Native.corePath() || "—"} />
      <Field label={t("shell.core.version")} value={(running() ? status().version : installed()) || "—"} />
      <If when={running()}>
        <Field label={t("shell.core.pid")} value={String(status().pid)} />
      </If>
      <If when={error() !== ""}>
        <Text class="text-xs text-destructive">{error()}</Text>
      </If>

      <View class="flex-row items-center gap-2 pt-1">
        <Action
          label={t("shell.core.download")}
          disabled={busy()}
          onPress={() =>
            run(async () => {
              installed.set(await Native.coreDownload());
            })
          }
        />
        <Text class="text-xs text-muted-foreground">{t("shell.core.downloadHint")}</Text>
      </View>
    </View>
  );
}
