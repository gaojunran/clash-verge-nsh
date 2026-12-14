// Upstream's `ClashInfoCard` (`clash-info-card.tsx`): the core's version, ports and
// paths as divided rows, with the restart icon button in the header. Only rows the
// extension actually has data for are shown; system proxy needs the service (P2).
import { cleanup, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { Native } from "clash-verge-native";
import developerBoard from "../../assets/icons/ui/developer-board.svg";
import restart from "../../assets/icons/ui/restart.svg";
import { Card } from "../components/Card";
import { CardRow } from "../components/CardRow";
import { ErrorState } from "../components/ErrorState";
import { IconButton } from "../components/IconButton";

type Version = Awaited<ReturnType<typeof Native.mihomoVersion>>;
type Configs = Awaited<ReturnType<typeof Native.mihomoConfigs>>;
type Status = ReturnType<typeof Native.coreStatus>;

function formatUptime(seconds: number): string {
  const total = Math.max(0, Math.floor(seconds));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const secs = total % 60;
  return `${hours}:${String(minutes).padStart(2, "0")}:${String(secs).padStart(2, "0")}`;
}

export function ClashInfoCard(props: {
  version: Version | null;
  configs: Configs | null;
  status: Status;
  failure: string;
  busy: boolean;
  onRestart: () => void;
  onRetry: () => void;
}) {
  const info = Native.appInfo();
  const corePath = Native.corePath();
  const now = signal(Math.floor(Date.now() / 1000));
  const tick = setInterval(() => now.set(Math.floor(Date.now() / 1000)), 1000);
  cleanup(() => clearInterval(tick));

  return (
    <Card
      testID="clash-info"
      title={t("home.components.clashInfo.title")}
      icon={developerBoard}
      tone="warning"
      action={
        <IconButton
          testID="core-restart"
          icon={restart}
          label={t("shared.actions.restart")}
          disabled={props.busy}
          onPress={props.onRestart}
        />
      }
    >
      <View>
        <CardRow
          label={t("home.components.clashInfo.fields.coreVersion")}
          value={props.version?.version || "—"}
        />
        <CardRow
          label={t("home.components.clashInfo.fields.mixedPort")}
          value={String(props.configs?.mixedPort ?? "—")}
        />
        <CardRow
          label={t("settings.sections.clash.form.fields.logLevel")}
          value={props.configs?.logLevel || "—"}
        />
        <CardRow
          label={t("settings.sections.clash.form.fields.external")}
          value={info.externalController || "—"}
        />
        <CardRow label={t("shell.core.path")} value={corePath || "—"} />
        <If when={props.status.mode !== "notRunning" && props.status.since > 0}>
          <CardRow
            label={t("home.components.clashInfo.fields.uptime")}
            value={formatUptime(now() - props.status.since)}
          />
        </If>
      </View>
      <If when={props.failure !== ""}>
        <View class="mt-3">
          <ErrorState
            title={t("shared.feedback.errors.operationFailed")}
            message={props.failure}
            onRetry={props.onRetry}
          />
        </View>
      </If>
    </Card>
  );
}
