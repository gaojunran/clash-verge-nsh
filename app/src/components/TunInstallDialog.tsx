// The guided install shown when TUN mode is switched on before the privileged
// service is installed (`docs/tun.md` §4): the settings card owns the same dialog
// the home network card opens, so both surfaces explain and install the service
// the same way.
import { Text, View } from "nsh";
import { t } from "nsh/i18n";
import { Button } from "./Button";
import { Dialog } from "./Dialog";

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
      title={t("shell.settings.tun.needsServiceTitle")}
      widthClass="w-[420px]"
      onOpenChange={(event) => {
        if (!event.open) props.onClose();
      }}
      footer={
        <View class="flex-row items-center gap-2">
          <Button
            testID={id("cancel")}
            variant="secondary"
            label={t("shared.actions.cancel")}
            disabled={props.busy()}
            onPress={props.onClose}
          />
          <Button
            testID={id("confirm")}
            variant="primary"
            label={t("shell.settings.service.install")}
            disabled={props.busy()}
            onPress={props.onConfirm}
          />
        </View>
      }
    >
      <Text class="text-sm text-muted-foreground">
        {t("shell.settings.tun.needsServiceMessage")}
      </Text>
    </Dialog>
  );
}
