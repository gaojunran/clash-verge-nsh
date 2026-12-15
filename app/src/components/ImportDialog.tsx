// The subscription URL dialog shared by the profiles page and a deep link:
// imported from a link, the URL is prefilled and the user confirms before the
// app downloads or stores anything.
import { Text, View } from "nsh";
import { t } from "nsh/i18n";
import { Button } from "./Button";
import { Dialog } from "./Dialog";
import { Input } from "./Input";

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
      title={t("shell.profiles.newSubscription")}
      widthClass="w-[420px]"
      onOpenChange={(event) => {
        if (!event.open) props.onOpenChange(false);
      }}
      footer={
        <View class="flex-row items-center gap-2">
          <Button
            testID={id("cancel")}
            variant="secondary"
            label={t("shared.actions.cancel")}
            disabled={props.busy()}
            onPress={() => props.onOpenChange(false)}
          />
          <Button
            testID={id("submit")}
            variant="primary"
            label={props.busy() ? t("shell.profiles.importing") : t("profiles.page.actions.import")}
            disabled={props.busy() || props.url().trim() === ""}
            onPress={() => props.onSubmit()}
          />
        </View>
      }
    >
      <Input
        testID={id("url")}
        value={props.url()}
        onChange={({ value }) => props.onUrlChange(value)}
        placeholder={t("profiles.modals.profileForm.fields.subscriptionUrl")}
        autoCorrect={false}
        autoCapitalize="none"
        onSubmit={() => props.onSubmit()}
        class="w-full"
      />
      <If when={props.error() !== null}>
        <Text testID={id("error")} class="text-sm text-destructive">
          {`${t("profiles.page.feedback.errors.importFailed")}: ${props.error() ?? ""}`}
        </Text>
      </If>
    </Dialog>
  );
}
