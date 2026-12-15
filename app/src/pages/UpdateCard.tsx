// The update card at the top of the home page (P5): checks the configured
// release manifest on mount, shows an available version with its release page
// button, or the up-to-date/failure state, and can be dismissed.
import { openUrl, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { t } from "nsh/i18n";
import { Native } from "clash-verge-native";
import cloudDownload from "../../assets/icons/ui/cloud-download.svg";
import close from "../../assets/icons/ui/close.svg";
import { Card } from "../components/Card";
import { IconButton } from "../components/IconButton";

type UpdateInfo = Awaited<ReturnType<typeof Native.checkUpdate>>;

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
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
  const status = signal<"checking" | "ready" | "available" | "error">("checking");
  const info = signal<UpdateInfo>(null);
  const error = signal("");
  const dismissed = signal(false);

  const check = async () => {
    status.set("checking");
    error.set("");
    try {
      const found = await Native.checkUpdate();
      info.set(found);
      if (found) status.set("available");
      else status.set("ready");
    } catch (failure) {
      info.set(null);
      status.set("error");
      error.set(errorMessage(failure));
    }
  };
  void check();

  const statusText = () => {
    if (status() === "checking") return t("shell.update.checking");
    if (status() === "ready") return t("shell.update.upToDate");
    if (status() === "error") return t("shell.update.failed");
    return `${t("shell.update.available")} · v${info()?.latest ?? ""}`;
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
              disabled={status() === "checking"}
              onPress={() => void check()}
            />
            <If when={status() === "available" && info() !== null}>
              <UpdateButton
                testID="update-download"
                label={t("shell.update.download")}
                primary
                onPress={() => {
                  const url = info()?.url;
                  if (url) void openUrl(url);
                }}
              />
            </If>
          </View>
          <If when={status() === "available" && info() !== null && (info()?.notes ?? "") !== ""}>
            <Text
              testID="update-notes"
              class="text-xs text-muted-foreground"
              style={{ numberOfLines: 3 }}
            >
              {info()?.notes ?? ""}
            </Text>
          </If>
          <If when={status() === "error"}>
            <Text testID="update-error" class="text-xs text-destructive" style={{ numberOfLines: 3 }}>
              {error()}
            </Text>
          </If>
        </View>
      </Card>
    </If>
  );
}
