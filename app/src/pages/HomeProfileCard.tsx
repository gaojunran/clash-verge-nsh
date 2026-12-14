// Upstream's `HomeProfileCard` (`home-profile-card.tsx`) with the data P2-B has:
// the current profile's name, its type and its last update, plus the button to the
// profiles page. Usage, expiry and the progress bar have no real data yet.
import { Text, View } from "nsh";
import { Button } from "nsh/base";
import { t } from "nsh/i18n";
import type { Native } from "clash-verge-native";
import cloudUpload from "../../assets/icons/ui/cloud-upload-outline.svg";
import profilesIcon from "../../assets/icons/nav/profiles.svg";
import { Card } from "../components/Card";
import { CardRow } from "../components/CardRow";
import { Empty } from "../components/Empty";
import { Icon } from "../components/Icon";

function formatTime(unixSeconds: number): string {
  const date = new Date(unixSeconds * 1000);
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

type Summary = ReturnType<typeof Native.profileSummary>;

export function HomeProfileCard(props: { summary: () => Summary; onOpenProfiles: () => void }) {
  const current = () => {
    const summary = props.summary();
    return summary.items.find((item) => item.uid === summary.current) ?? null;
  };
  const name = () => {
    const item = current();
    return item ? item.name || item.uid : t("profiles.page.title");
  };

  return (
    <Card
      testID="home-profile"
      title={name()}
      icon={cloudUpload}
      tone="info"
      action={
        <Button
          testID="home-profile-open"
          accessibilityLabel={t("shell.homeProfile.open")}
          onPress={props.onOpenProfiles}
          class="h-8 flex-row items-center gap-1.5 rounded-xl border border-foreground/23 px-2.5 hover:bg-foreground/4 active:bg-foreground/8"
        >
          <Text class="text-sm font-medium text-card-foreground">
            {t("shell.homeProfile.open")}
          </Text>
          <Icon src={profilesIcon} size={18} class="tint-foreground/70" />
        </Button>
      }
    >
      <If
        when={current() !== null}
        else={
          <Empty
            text={t("shell.homeProfile.empty")}
            hint={t("profiles.components.card.labels.clickToImport")}
          />
        }
      >
        <View>
          <If when={current()?.type}>
            <CardRow
              label={t("shell.homeProfile.type")}
              value={current()?.type ?? ""}
            />
          </If>
          <If when={(current()?.updated ?? 0) > 0}>
            <CardRow
              label={t("shared.labels.updateTime")}
              value={formatTime(current()?.updated ?? 0)}
            />
          </If>
        </View>
      </If>
    </Card>
  );
}
