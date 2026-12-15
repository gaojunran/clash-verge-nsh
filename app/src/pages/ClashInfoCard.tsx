// Upstream's `ClashInfoCard` (`clash-info-card.tsx`) merged with the core controls
// the old standalone core card carried: a status badge, the core's version, port,
// log level, controller and path, the start/stop/restart icon buttons in the
// header, and a download entry in the body.
import { cleanup, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { t } from "nsh/i18n";
import { Native } from "clash-verge-native";
import { afterFirstFrame } from "../first-frame";
import cloudDownload from "../../assets/icons/ui/cloud-download.svg";
import developerBoard from "../../assets/icons/ui/developer-board.svg";
import pause from "../../assets/icons/ui/pause.svg";
import play from "../../assets/icons/ui/play.svg";
import restart from "../../assets/icons/ui/restart.svg";
import { Card } from "../components/Card";
import { CardRow } from "../components/CardRow";
import { Chip } from "../components/Chip";
import { ErrorState } from "../components/ErrorState";
import { Icon } from "../components/Icon";
import { IconButton } from "../components/IconButton";

type Version = Awaited<ReturnType<typeof Native.mihomoVersion>>;
type Configs = Awaited<ReturnType<typeof Native.mihomoConfigs>>;
type Status = ReturnType<typeof Native.coreStatus>;
type AppInfo = ReturnType<typeof Native.appInfo>;

function formatUptime(seconds: number): string {
  const total = Math.max(0, Math.floor(seconds));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const secs = total % 60;
  return `${hours}:${String(minutes).padStart(2, "0")}:${String(secs).padStart(2, "0")}`;
}

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

export function ClashInfoCard(props: {
  version: Version | null;
  configs: Configs | null;
  status: Status;
  failure: string;
  info: AppInfo;
  corePath: string;
  onReload: () => void;
}) {
  const info = props.info;
  const corePath = props.corePath;
  const now = signal(Math.floor(Date.now() / 1000));
  const installed = signal("");
  const busy = signal(false);
  const actionError = signal("");
  const tick = setInterval(() => now.set(Math.floor(Date.now() / 1000)), 1000);
  cleanup(() => clearInterval(tick));

  const readInstalled = async () => {
    try {
      installed.set(await Native.coreVersion());
    } catch {
      installed.set("");
    }
  };
  afterFirstFrame(() => void readInstalled());

  const running = () => props.status.mode !== "notRunning";
  const statusLabel = () =>
    props.status.mode === "service"
      ? t("shell.core.serviceMode")
      : running()
        ? t("shell.core.running")
        : t("shell.core.notRunning");

  const run = async (action: () => Promise<unknown>) => {
    if (busy()) return;
    busy.set(true);
    actionError.set("");
    try {
      await action();
    } catch (error) {
      actionError.set(errorMessage(error));
    }
    busy.set(false);
    props.onReload();
  };

  const versionText = () =>
    props.version?.version ||
    (running() ? props.status.version : "") ||
    installed() ||
    "—";

  return (
    <Card
      testID="clash-info"
      title={t("home.components.clashInfo.title")}
      icon={developerBoard}
      tone="warning"
      action={
        <View class="flex-row items-center gap-1">
          <View testID="core-status">
            <Chip
              label={statusLabel()}
              tone={running() ? "primary" : "neutral"}
            />
          </View>
          <IconButton
            testID="core-start"
            icon={play}
            label={t("shell.core.start")}
            disabled={busy() || running()}
            onPress={() => void run(() => Native.coreStart())}
          />
          <IconButton
            testID="core-stop"
            icon={pause}
            label={t("shell.core.stop")}
            disabled={busy() || !running()}
            onPress={() => void run(() => Native.coreStop())}
          />
          <IconButton
            testID="core-restart"
            icon={restart}
            label={t("shared.actions.restart")}
            disabled={busy() || !running()}
            onPress={() => void run(() => Native.coreRestart())}
          />
        </View>
      }
    >
      <View>
        <CardRow
          label={t("home.components.clashInfo.fields.coreVersion")}
          value={versionText()}
        />
        <CardRow
          label={t("home.components.clashInfo.fields.mixedPort")}
          value={String(props.configs?.mixedPort ?? info.mixedPort ?? "—")}
        />
        <CardRow
          label={t("settings.sections.clash.form.fields.logLevel")}
          value={props.configs?.logLevel || info.logLevel || "—"}
        />
        <CardRow
          label={t("settings.sections.clash.form.fields.external")}
          value={info.externalController || "—"}
        />
        <CardRow label={t("shell.core.path")} value={corePath || "—"} />
        <If when={running() && props.status.since > 0}>
          <CardRow
            label={t("home.components.clashInfo.fields.uptime")}
            value={formatUptime(now() - props.status.since)}
          />
        </If>
      </View>

      <View class="mt-3 flex-row items-center gap-2 border-t border-border pt-3">
        <Button
          testID="core-download"
          accessibilityLabel={t("shell.core.download")}
          disabled={busy()}
          onPress={() =>
            void run(async () => {
              installed.set(await Native.coreDownload());
            })
          }
          class="h-8 flex-row items-center gap-1.5 rounded-lg border border-border px-3 hover:bg-foreground/4 active:bg-foreground/8 disabled:opacity-50"
        >
          <Icon src={cloudDownload} size={18} class="tint-foreground" />
          <Text class="text-sm font-medium text-card-foreground">
            {t("shell.core.download")}
          </Text>
        </Button>
        <Text class="min-w-0 flex-1 text-xs text-muted-foreground" style={{ numberOfLines: 2 }}>
          {t("shell.core.downloadHint")}
        </Text>
      </View>

      <If when={actionError() !== "" || props.status.lastError !== ""}>
        <Text class="mt-2 text-xs text-destructive" style={{ numberOfLines: 3 }}>
          {actionError() || props.status.lastError}
        </Text>
      </If>
      <If when={props.failure !== ""}>
        <View class="mt-3">
          <ErrorState
            testID="clash-info-error"
            title={t("shared.feedback.errors.operationFailed")}
            message={props.failure}
            onRetry={props.onReload}
          />
        </View>
      </If>
    </Card>
  );
}
