// The system proxy bypass dialog: edits `use_default_bypass` and the custom
// entries stored in `verge.yaml`. The dialog validates the textarea before
// calling `setSystemProxyBypass`, which re-applies an enabled system proxy.
import { Text, View } from "nsh";
import { t } from "nsh/i18n";
import { Button } from "./Button";
import { Dialog } from "./Dialog";
import { Input } from "./Input";
import { ToggleSwitch } from "./ToggleSwitch";

export function BypassDialog(props: {
  open: () => boolean;
  busy: () => boolean;
  error: () => string;
  useDefault: () => boolean;
  bypass: () => string;
  defaultBypass: () => string;
  updateUseDefault: (checked: boolean) => void;
  updateBypass: (value: string) => void;
  onRestoreDefault: () => void;
  onClose: () => void;
  onSave: () => void;
}) {
  return (
    <Dialog
      testID="bypass-dialog"
      open={props.open()}
      title={t("shell.settings.bypass.title")}
      widthClass="w-[480px]"
      onOpenChange={(event) => {
        if (!event.open && !props.busy()) props.onClose();
      }}
      footer={
        <View class="w-full flex-row items-center justify-between gap-2">
          <Button
            testID="bypass-restore-default"
            variant="secondary"
            label={t("shell.settings.bypass.restoreDefault")}
            disabled={props.busy()}
            onPress={props.onRestoreDefault}
          />
          <View class="flex-row items-center gap-2">
            <Button
              testID="bypass-cancel"
              variant="secondary"
              label={t("shared.actions.cancel")}
              disabled={props.busy()}
              onPress={props.onClose}
            />
            <Button
              testID="bypass-save"
              variant="primary"
              label={props.busy() ? t("shared.statuses.saving") : t("shared.actions.save")}
              disabled={props.busy()}
              onPress={props.onSave}
            />
          </View>
        </View>
      }
    >
      <View class="flex-row items-center justify-between gap-3 border-b border-separator pb-3">
        <View class="min-w-0 flex-1">
          <Text class="text-sm text-card-foreground">{t("shell.settings.bypass.useDefault")}</Text>
          <Text class="text-xs text-muted-foreground" style={{ numberOfLines: 2 }}>
            {t("shell.settings.bypass.useDefaultHint")}
          </Text>
        </View>
        <ToggleSwitch
          testID="bypass-use-default"
          label={t("shell.settings.bypass.useDefault")}
          checked={props.useDefault()}
          disabled={props.busy()}
          onChange={props.updateUseDefault}
        />
      </View>
      <View class="gap-1.5">
        <Text class="text-sm text-card-foreground">{t("shell.settings.bypass.entries")}</Text>
        <Input
          testID="bypass-input"
          multiline
          accessibilityLabel={t("shell.settings.bypass.entries")}
          value={props.bypass()}
          onChange={({ value }) => props.updateBypass(value)}
          autoCorrect={false}
          autoCapitalize="none"
          disabled={props.busy()}
          class="h-[132px] w-full px-3 py-2 font-mono text-xs leading-5"
        />
        <Text testID="bypass-default-hint" class="text-xs text-muted-foreground" style={{ numberOfLines: 3 }}>
          {t("shell.settings.bypass.defaultList", { list: props.defaultBypass() })}
        </Text>
      </View>
      <If when={props.error() !== ""}>
        <Text testID="bypass-error" class="text-xs text-destructive" style={{ numberOfLines: 3 }}>
          {props.error()}
        </Text>
      </If>
    </Dialog>
  );
}
