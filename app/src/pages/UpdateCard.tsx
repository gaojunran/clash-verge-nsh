// The update card at the top of the home page (P5/P7): checks the signed
// release manifest on mount, then downloads, verifies and installs the update
// for this installation (directory, AppImage or deb) with progress, an
// installing state and a restart prompt; failures keep the release page link.
import { openUrl, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { t } from "nsh/i18n";
import { Native } from "clash-verge-native";
import { afterFirstFrame } from "../first-frame";
import cloudDownload from "../../assets/icons/ui/cloud-download.svg";
import close from "../../assets/icons/ui/close.svg";
import { Card } from "../components/Card";
import { IconButton } from "../components/IconButton";

type UpdateInfo = Awaited<ReturnType<typeof Native.checkUpdate>>;

type Stage = "checking" | "ready" | "available" | "downloading" | "installing" | "installed" | "error";

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${Math.round(bytes)} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

function UpdateButton(props: {
  label: string;
  testID: string;
  primary?: boolean;
  disabled?: boolean;
  onPress: () => void;
}) {
  const tone = props.primary
    ? "border-primary bg-primary hover:bg-primary/90"
    : "border-border hover:bg-foreground/4 active:bg-foreground/8";
  return (
    <Button
      testID={props.testID}
      accessibilityLabel={props.label}
      disabled={props.disabled}
      onPress={props.onPress}
      class={`h-7 flex-row items-center rounded-lg border px-2.5 disabled:opacity-50 ${tone}`}
    >
      <Text class={`text-xs font-medium ${props.primary ? "text-primary-foreground" : "text-card-foreground"}`}>
        {props.label}
      </Text>
    </Button>
  );
}

export function UpdateCard() {
  const stage = signal<Stage>("checking");
  const info = signal<UpdateInfo>(null);
  const error = signal("");
  const dismissed = signal(false);
  const received = signal(0);
  const total = signal<number | null>(null);

  const busy = () => stage() === "downloading" || stage() === "installing";

  const check = async () => {
    stage.set("checking");
    error.set("");
    received.set(0);
    total.set(null);
    try {
      const found = await Native.checkUpdate();
      info.set(found);
      if (found) stage.set("available");
      else stage.set("ready");
    } catch (failure) {
      info.set(null);
      stage.set("error");
      error.set(errorMessage(failure));
    }
  };
  afterFirstFrame(() => void check());

  const percent = () => {
    const all = total();
    if (all === null || all <= 0) return null;
    return Math.max(0, Math.min(100, Math.round((received() / all) * 100)));
  };

  const install = async () => {
    const update = info();
    if (!update || !update.downloadUrl || !update.sha256 || busy()) return;
    stage.set("downloading");
    error.set("");
    received.set(0);
    total.set(null);
    try {
      const downloaded = await Native.downloadUpdate(update.downloadUrl, update.sha256, (progress) => {
        received.set(progress.received);
        total.set(progress.total ?? null);
      });
      stage.set("installing");
      await Native.installUpdate(downloaded.path);
      stage.set("installed");
    } catch (failure) {
      stage.set("error");
      error.set(errorMessage(failure));
    }
  };

  const restart = async () => {
    error.set("");
    try {
      await Native.restartUpdate();
    } catch (failure) {
      stage.set("error");
      error.set(errorMessage(failure));
    }
  };

  const openRelease = () => {
    const url = info()?.url;
    if (url) void openUrl(url);
  };

  const statusText = () => {
    if (stage() === "checking") return t("shell.update.checking");
    if (stage() === "ready") return t("shell.update.upToDate");
    if (stage() === "downloading") {
      const value = percent();
      const detail = value === null ? formatBytes(received()) : `${value}%`;
      return `${t("shell.update.downloading")} · ${detail}`;
    }
    if (stage() === "installing") return t("shell.update.installing");
    if (stage() === "installed") return `${t("shell.update.installed")} · v${info()?.latest ?? ""}`;
    if (stage() === "error") {
      return info() === null ? t("shell.update.failed") : t("shell.update.installFailed");
    }
    return `${t("shell.update.available")} · v${info()?.latest ?? ""}`;
  };

  const barWidth = (): `${number}%` => {
    if (stage() === "installing") return "100%";
    return `${percent() ?? 0}%` as `${number}%`;
  };

  return (
    <If when={!dismissed()}>
      <Card
        testID="update-card"
        title={t("shell.update.title")}
        icon={cloudDownload}
        tone="info"
        action={
          <IconButton
            testID="update-dismiss"
            icon={close}
            label={t("shell.update.dismiss")}
            onPress={() => dismissed.set(true)}
          />
        }
      >
        <View class="gap-2">
          <View class="flex-row items-center gap-3">
            <Text
              testID="update-status-text"
              class="flex-1 text-sm font-medium text-card-foreground"
              style={{ numberOfLines: 2 }}
            >
              {statusText()}
            </Text>
            <UpdateButton
              testID="update-check"
              label={t("shell.update.retry")}
              disabled={stage() === "checking" || busy()}
              onPress={() => void check()}
            />
            <If when={stage() === "available" && info() !== null}>
              <If
                when={info()?.canInstall === true}
                else={
                  <UpdateButton
                    testID="update-release"
                    label={t("shell.update.releasePage")}
                    onPress={openRelease}
                  />
                }
              >
                <UpdateButton
                  testID="update-install"
                  label={t("shell.update.install")}
                  primary
                  disabled={busy()}
                  onPress={() => void install()}
                />
              </If>
            </If>
            <If when={stage() === "error" && info() !== null}>
              <UpdateButton
                testID="update-release"
                label={t("shell.update.releasePage")}
                onPress={openRelease}
              />
            </If>
            <If when={stage() === "installed"}>
              <UpdateButton
                testID="update-restart"
                label={t("shell.update.restartNow")}
                primary
                onPress={() => void restart()}
              />
            </If>
          </View>
          <If when={stage() === "downloading" || stage() === "installing"}>
            <View testID="update-progress" class="w-full">
              <View class="h-1.5 w-full overflow-hidden rounded-full bg-foreground/10">
                <View
                  testID="update-progress-bar"
                  class="h-full rounded-full bg-primary"
                  style={{ width: barWidth() }}
                />
              </View>
            </View>
          </If>
          <If when={stage() === "available" && info() !== null && (info()?.notes ?? "") !== ""}>
            <Text
              testID="update-notes"
              class="text-xs text-muted-foreground"
              style={{ numberOfLines: 3 }}
            >
              {info()?.notes ?? ""}
            </Text>
          </If>
          <If when={stage() === "error"}>
            <Text testID="update-error" class="text-xs text-destructive" style={{ numberOfLines: 4 }}>
              {error()}
            </Text>
          </If>
        </View>
      </Card>
    </If>
  );
}
