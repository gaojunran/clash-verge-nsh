// The core as the native side sees it (P2-C, `docs/p2-runtime.md` §2): whether it runs,
// which binary it would run, and what can be done about it. The home card sits beside
// the mode card; the settings page draws the same controls as setting rows.
import { cleanup, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { t } from "nsh/i18n";
import { Native } from "clash-verge-native";
import router from "../../assets/icons/ui/router.svg";
import { Card } from "../components/Card";
import { CardRow } from "../components/CardRow";
import { Chip } from "../components/Chip";

type Status = ReturnType<typeof Native.coreStatus>;

// The core can also stop on its own — a crash, a signal — so the panel follows the
// process rather than the last button pressed.
const POLL = 1000;

function Action(props: { label: string; primary?: boolean; disabled?: boolean; onPress: () => void }) {
  const tone = props.primary
    ? "border-primary bg-primary hover:bg-primary/90"
    : "border-border hover:bg-foreground/4 active:bg-foreground/8";
  const text = props.primary ? "text-primary-foreground" : "text-card-foreground";
  return (
    <Button
      accessibilityLabel={props.label}
      disabled={props.disabled}
      onPress={props.onPress}
      class={`h-8 flex-row items-center rounded-lg border px-3 disabled:opacity-50 ${tone}`}
    >
      <Text class={`text-sm font-medium ${text}`}>{props.label}</Text>
    </Button>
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

  const running = () => status().mode !== "notRunning";
  const statusLabel = () =>
    status().mode === "service"
      ? t("shell.core.serviceMode")
      : running()
        ? t("shell.core.running")
        : t("shell.core.notRunning");
  const error = () => failure() || status().lastError;

  return (
    <Card
      testID="core-panel"
      title={t("shell.core.title")}
      icon={router}
      tone="info"
      action={
        <Chip
          label={statusLabel()}
          tone={running() ? "primary" : "neutral"}
        />
      }
    >
      <View>
        <CardRow label={t("shell.core.path")} value={Native.corePath() || "—"} />
        <CardRow
          label={t("shell.core.version")}
          value={(running() ? status().version : installed()) || "—"}
        />
        <If when={running()}>
          <CardRow label={t("shell.core.pid")} value={String(status().pid)} />
        </If>
      </View>

      <If when={error() !== ""}>
        <Text class="mt-2 text-xs text-destructive" style={{ numberOfLines: 3 }}>
          {error()}
        </Text>
      </If>

      <View class="mt-3 flex-row flex-wrap items-center gap-2">
        <Action
          label={t("shell.core.start")}
          primary
          disabled={busy() || running()}
          onPress={() => run(() => Native.coreStart())}
        />
        <Action
          label={t("shell.core.restart")}
          disabled={busy() || !running()}
          onPress={() => run(() => Native.coreRestart())}
        />
        <Action
          label={t("shell.core.stop")}
          disabled={busy() || !running()}
          onPress={() => run(() => Native.coreStop())}
        />
      </View>

      <View class="mt-2 flex-row items-center gap-2">
        <Action
          label={t("shell.core.download")}
          disabled={busy()}
          onPress={() =>
            run(async () => {
              installed.set(await Native.coreDownload());
            })
          }
        />
        <Text class="flex-1 text-xs text-muted-foreground" style={{ numberOfLines: 2 }}>
          {t("shell.core.downloadHint")}
        </Text>
      </View>
    </Card>
  );
}
