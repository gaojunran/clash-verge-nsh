// Upstream's `SystemInfoCard` (`system-info-card.tsx`) with the machine facts the
// Rust side reads from `/etc/os-release` and `/proc`: distribution, kernel,
// architecture, memory use and uptime. The web target has no `/proc` and answers
// empty fields, which the rows show as dashes rather than invented numbers.
import { cleanup, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { Native } from "clash-verge-native";
import infoIcon from "../../assets/icons/ui/info.svg";
import settingsIcon from "../../assets/icons/nav/settings.svg";
import { Card } from "../components/Card";
import { CardRow } from "../components/CardRow";
import { IconButton } from "../components/IconButton";

type Info = ReturnType<typeof Native.systemInfo>;

function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"] as const;
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  const text = value >= 100 || unit === 0 ? String(Math.round(value)) : value.toFixed(1);
  return `${text} ${units[unit]}`;
}

function formatUptime(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds <= 0) return "—";
  const total = Math.floor(seconds);
  const days = Math.floor(total / 86400);
  const hours = Math.floor((total % 86400) / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const secs = total % 60;
  const pad = (value: number) => String(value).padStart(2, "0");
  const clock = `${pad(hours)}:${pad(minutes)}:${pad(secs)}`;
  return days > 0 ? `${days}d ${clock}` : clock;
}

function memoryText(info: Info): string {
  if (info.memoryTotal <= 0) return "—";
  const percent = Math.round((info.memoryUsed / info.memoryTotal) * 100);
  return `${formatBytes(info.memoryUsed)} / ${formatBytes(info.memoryTotal)} (${percent}%)`;
}

export function SystemInfoCard(props: { info: Info; onOpenSettings: () => void }) {
  const info = signal<Info>(props.info);
  const tick = setInterval(() => {
    void Native.loadSystemInfo()
      .then((next) => info.set(next))
      .catch(() => {});
  }, 2000);
  cleanup(() => clearInterval(tick));

  return (
    <Card
      testID="system-info"
      title={t("home.components.systemInfo.title")}
      icon={infoIcon}
      tone="error"
      action={
        <IconButton
          testID="system-info-settings"
          icon={settingsIcon}
          label={t("home.components.systemInfo.actions.settings")}
          onPress={props.onOpenSettings}
        />
      }
    >
      <View>
        <CardRow
          label={t("shell.systemInfo.fields.os")}
          value={info().os || "—"}
        />
        <CardRow
          label={t("shell.systemInfo.fields.kernel")}
          value={info().kernel || "—"}
        />
        <CardRow
          label={t("shell.systemInfo.fields.arch")}
          value={info().arch || "—"}
        />
        <CardRow
          label={t("shell.systemInfo.fields.memory")}
          value={memoryText(info())}
        />
        <CardRow
          label={t("shell.systemInfo.fields.uptime")}
          value={formatUptime(info().uptime)}
        />
      </View>
    </Card>
  );
}
