// The subscription URL dialog shared by the profiles page and a deep link:
// imported from a link, the URL is prefilled and the user confirms before the
// app downloads or stores anything.
import { Text, View } from "nsh";
import { Button, Dialog, Input } from "nsh/base";
import { t } from "nsh/i18n";

export function ImportDialog(props: {
  open: () => boolean;
  url: () => string;
  busy: () => boolean;
  error: () => string | null;
  idPrefix?: string;
  onOpenChange: (open: boolean) => void;
  onUrlChange: (url: string) => void;
  onSubmit: () => void;
}) {
  const id = (suffix: string) => `${props.idPrefix ?? "profile-import"}-${suffix}`;
  return (
    <Dialog
      testID={id("dialog")}
      open={props.open()}
      animation="fade"
      accessibilityLabel={t("shell.profiles.newSubscription")}
      onOpenChange={(event) => {
        if (!event.open) props.onOpenChange(false);
      }}
      backdropClass="bg-black/40"
      class="m-auto w-[420px] gap-3 rounded-2xl bg-card p-5"
    >
      <Text class="text-lg font-medium text-card-foreground">
        {t("shell.profiles.newSubscription")}
      </Text>
      <Input
        testID={id("url")}
        value={props.url()}
        onChange={({ value }) => props.onUrlChange(value)}
        placeholder={t("profiles.modals.profileForm.fields.subscriptionUrl")}
        autoCorrect={false}
        autoCapitalize="none"
        onSubmit={() => props.onSubmit()}
        class="h-9 rounded-lg border border-foreground/23 bg-background px-2.5 text-sm text-card-foreground placeholder:text-muted-foreground focus:border-primary"
      />
      <If when={props.error() !== null}>
        <Text testID={id("error")} class="text-sm text-destructive">
          {`${t("profiles.page.feedback.errors.importFailed")}: ${props.error() ?? ""}`}
        </Text>
      </If>
      <View class="flex-row justify-end gap-2">
        <Button
          testID={id("cancel")}
          disabled={props.busy()}
          onPress={() => props.onOpenChange(false)}
          class="h-8 flex-row items-center rounded-lg border border-border px-3 hover:bg-foreground/4 active:bg-foreground/8 disabled:opacity-50"
        >
          <Text class="text-sm text-card-foreground">{t("shared.actions.cancel")}</Text>
        </Button>
        <Button
          testID={id("submit")}
          disabled={props.busy() || props.url().trim() === ""}
          onPress={() => props.onSubmit()}
          class="h-8 flex-row items-center rounded-lg border border-primary bg-primary px-3 hover:bg-primary/90 active:bg-primary/80 disabled:opacity-50"
        >
          <Text class="text-sm font-medium text-primary-foreground">
            {props.busy() ? t("shell.profiles.importing") : t("profiles.page.actions.import")}
          </Text>
        </Button>
      </View>
    </Dialog>
  );
}
