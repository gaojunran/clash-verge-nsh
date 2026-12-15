// The system proxy bypass dialog: edits `use_default_bypass` and the custom
// entries stored in `verge.yaml`. The dialog validates the textarea before
// calling `setSystemProxyBypass`, which re-applies an enabled system proxy.
import { Text, View } from "nsh";
import { Button, Dialog, Input } from "nsh/base";
import { t } from "nsh/i18n";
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
      animation="fade"
      accessibilityLabel={t("shell.settings.bypass.title")}
      onOpenChange={(event) => {
        if (!event.open && !props.busy()) props.onClose();
      }}
      backdropClass="bg-black/40"
      class="m-auto w-[480px] max-w-[92%] gap-3 rounded-2xl bg-card p-5"
    >
      <Text class="text-lg font-medium text-card-foreground">
        {t("shell.settings.bypass.title")}
      </Text>
      <View class="flex-row items-center justify-between gap-3 border-t border-border py-2">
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
      <View class="gap-1.5 border-t border-border pt-2">
        <Text class="text-sm text-card-foreground">{t("shell.settings.bypass.entries")}</Text>
        <View class="h-[132px] rounded-lg border border-foreground/23 bg-background">
          <Input
            testID="bypass-input"
            multiline
            accessibilityLabel={t("shell.settings.bypass.entries")}
            value={props.bypass()}
            onChange={({ value }) => props.updateBypass(value)}
            autoCorrect={false}
            autoCapitalize="none"
            disabled={props.busy()}
            class="h-full w-full rounded-lg px-3 py-2 font-mono text-xs text-card-foreground focus:border-primary"
          />
        </View>
        <Text testID="bypass-default-hint" class="text-xs text-muted-foreground" style={{ numberOfLines: 3 }}>
          {t("shell.settings.bypass.defaultList", { list: props.defaultBypass() })}
        </Text>
      </View>
      <If when={props.error() !== ""}>
        <Text testID="bypass-error" class="text-xs text-destructive" style={{ numberOfLines: 3 }}>
          {props.error()}
        </Text>
      </If>
      <View class="flex-row items-center justify-between gap-2">
        <Button
          testID="bypass-restore-default"
          disabled={props.busy()}
          onPress={props.onRestoreDefault}
          class="h-8 flex-row items-center rounded-lg border border-border px-3 hover:bg-foreground/4 active:bg-foreground/8 disabled:opacity-50"
        >
          <Text class="text-sm text-card-foreground">
            {t("shell.settings.bypass.restoreDefault")}
          </Text>
        </Button>
        <View class="flex-row gap-2">
          <Button
            testID="bypass-cancel"
            disabled={props.busy()}
            onPress={props.onClose}
            class="h-8 flex-row items-center rounded-lg border border-border px-3 hover:bg-foreground/4 active:bg-foreground/8 disabled:opacity-50"
          >
            <Text class="text-sm text-card-foreground">{t("shared.actions.cancel")}</Text>
          </Button>
          <Button
            testID="bypass-save"
            disabled={props.busy()}
            onPress={props.onSave}
            class="h-8 flex-row items-center rounded-lg border border-primary bg-primary px-3 hover:bg-primary/90 active:bg-primary/80 disabled:opacity-50"
          >
            <Text class="text-sm font-medium text-primary-foreground">
              {props.busy() ? t("shared.statuses.saving") : t("shared.actions.save")}
            </Text>
          </Button>
        </View>
      </View>
    </Dialog>
  );
}
