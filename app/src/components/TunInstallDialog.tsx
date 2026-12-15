// The guided install shown when TUN mode is switched on before the privileged
// service is installed (`docs/tun.md` §4): the settings card owns the same dialog
// the home network card opens, so both surfaces explain and install the service
// the same way.
import { Text, View } from "nsh";
import { Button, Dialog } from "nsh/base";
import { t } from "nsh/i18n";

export function TunInstallDialog(props: {
  open: () => boolean;
  busy: () => boolean;
  idPrefix?: string;
  onClose: () => void;
  onConfirm: () => void;
}) {
  const id = (suffix: string) => `${props.idPrefix ?? "tun-install"}-${suffix}`;
  return (
    <Dialog
      testID={id("dialog")}
      open={props.open()}
      animation="fade"
      accessibilityLabel={t("shell.settings.tun.needsServiceTitle")}
      onOpenChange={(event) => {
        if (!event.open) props.onClose();
      }}
      backdropClass="bg-black/40"
      class="m-auto w-[420px] gap-3 rounded-2xl bg-card p-5"
    >
      <Text class="text-lg font-medium text-card-foreground">
        {t("shell.settings.tun.needsServiceTitle")}
      </Text>
      <Text class="text-sm text-muted-foreground">
        {t("shell.settings.tun.needsServiceMessage")}
      </Text>
      <View class="flex-row justify-end gap-2">
        <Button
          testID={id("cancel")}
          disabled={props.busy()}
          onPress={props.onClose}
          class="h-8 flex-row items-center rounded-lg border border-border px-3 hover:bg-foreground/4 active:bg-foreground/8 disabled:opacity-50"
        >
          <Text class="text-sm text-card-foreground">{t("shared.actions.cancel")}</Text>
        </Button>
        <Button
          testID={id("confirm")}
          disabled={props.busy()}
          onPress={props.onConfirm}
          class="h-8 flex-row items-center rounded-lg border border-primary bg-primary px-3 hover:bg-primary/90 active:bg-primary/80 disabled:opacity-50"
        >
          <Text class="text-sm font-medium text-primary-foreground">
            {t("shell.settings.service.install")}
          </Text>
        </Button>
      </View>
    </Dialog>
  );
}
