// The TUN advanced settings dialog (`docs/tun.md`): stack, device, routing and
// MTU fields saved through the existing `patchClashConfig` pipeline.
import { type JSX, Text, View } from "nsh";
import { Button, Dialog, Input } from "nsh/base";
import { t } from "nsh/i18n";
import type { TunAdvancedValues, TunStack } from "../tunAdvanced";
import { ToggleSwitch } from "./ToggleSwitch";

const INPUT_CLASS =
  "h-8 w-[190px] rounded-lg border border-foreground/23 bg-background px-2.5 text-sm text-card-foreground placeholder:text-muted-foreground focus:border-primary disabled:opacity-50";

const STACKS: TunStack[] = ["system", "gvisor", "mixed"];

function Row(props: { label: string; children: JSX.Element }) {
  return (
    <View class="flex-row items-center justify-between gap-3 border-t border-border py-2 first:border-t-0">
      <Text class="min-w-0 flex-1 text-sm text-card-foreground" style={{ numberOfLines: 1 }}>
        {props.label}
      </Text>
      <View class="shrink-0 flex-row items-center">{props.children}</View>
    </View>
  );
}

export function TunAdvancedDialog(props: {
  open: () => boolean;
  busy: () => boolean;
  error: () => string;
  values: () => TunAdvancedValues;
  update: (patch: Partial<TunAdvancedValues>) => void;
  onClose: () => void;
  onSave: () => void;
}) {
  const values = () => props.values();
  return (
    <Dialog
      testID="tun-advanced-dialog"
      open={props.open()}
      animation="fade"
      accessibilityLabel={t("shell.settings.tunAdvanced.title")}
      onOpenChange={(event) => {
        if (!event.open) props.onClose();
      }}
      backdropClass="bg-black/40"
      class="m-auto w-[440px] gap-3 rounded-2xl bg-card p-5"
    >
      <Text class="text-lg font-medium text-card-foreground">
        {t("shell.settings.tunAdvanced.title")}
      </Text>
      <View>
        <Row label={t("shell.settings.tunAdvanced.stack")}>
          <View class="flex-row items-center gap-1">
            <Each of={STACKS}>
              {(stack) => (
                <Button
                  testID={`tun-advanced-stack-${stack()}`}
                  accessibilityLabel={stack()}
                  disabled={props.busy()}
                  onPress={() => props.update({ stack: stack() })}
                  class={`h-7 flex-row items-center rounded-lg border px-2.5 ${
                    values().stack === stack()
                      ? "border-primary bg-primary"
                      : "border-border hover:bg-foreground/4"
                  }`}
                >
                  <Text
                    class={`text-xs font-medium ${
                      values().stack === stack()
                        ? "text-primary-foreground"
                        : "text-card-foreground"
                    }`}
                  >
                    {stack()}
                  </Text>
                </Button>
              )}
            </Each>
          </View>
        </Row>
        <Row label={t("shell.settings.tunAdvanced.device")}>
          <Input
            testID="tun-advanced-device"
            accessibilityLabel={t("shell.settings.tunAdvanced.device")}
            value={values().device}
            onChange={({ value }) => props.update({ device: value })}
            autoCorrect={false}
            autoCapitalize="none"
            disabled={props.busy()}
            class={INPUT_CLASS}
          />
        </Row>
        <Row label={t("shell.settings.tunAdvanced.autoRoute")}>
          <ToggleSwitch
            testID="tun-advanced-auto-route"
            label={t("shell.settings.tunAdvanced.autoRoute")}
            checked={values().autoRoute}
            disabled={props.busy()}
            onChange={(checked) => props.update({ autoRoute: checked })}
          />
        </Row>
        <Row label={t("shell.settings.tunAdvanced.autoDetectInterface")}>
          <ToggleSwitch
            testID="tun-advanced-auto-detect-interface"
            label={t("shell.settings.tunAdvanced.autoDetectInterface")}
            checked={values().autoDetectInterface}
            disabled={props.busy()}
            onChange={(checked) => props.update({ autoDetectInterface: checked })}
          />
        </Row>
        <Row label={t("shell.settings.tunAdvanced.dnsHijack")}>
          <Input
            testID="tun-advanced-dns-hijack"
            accessibilityLabel={t("shell.settings.tunAdvanced.dnsHijack")}
            value={values().dnsHijack}
            onChange={({ value }) => props.update({ dnsHijack: value })}
            placeholder="any:53"
            autoCorrect={false}
            autoCapitalize="none"
            disabled={props.busy()}
            class={INPUT_CLASS}
          />
        </Row>
        <Row label={t("shell.settings.tunAdvanced.strictRoute")}>
          <ToggleSwitch
            testID="tun-advanced-strict-route"
            label={t("shell.settings.tunAdvanced.strictRoute")}
            checked={values().strictRoute}
            disabled={props.busy()}
            onChange={(checked) => props.update({ strictRoute: checked })}
          />
        </Row>
        <Row label={t("shell.settings.tunAdvanced.mtu")}>
          <Input
            testID="tun-advanced-mtu"
            accessibilityLabel={t("shell.settings.tunAdvanced.mtu")}
            value={values().mtu}
            onChange={({ value }) => props.update({ mtu: value })}
            placeholder="1500"
            keyboardType="number-pad"
            autoCorrect={false}
            disabled={props.busy()}
            class={INPUT_CLASS}
          />
        </Row>
      </View>
      <If when={props.error() !== ""}>
        <Text testID="tun-advanced-error" class="text-xs text-destructive" style={{ numberOfLines: 3 }}>
          {props.error()}
        </Text>
      </If>
      <View class="flex-row justify-end gap-2">
        <Button
          testID="tun-advanced-cancel"
          disabled={props.busy()}
          onPress={props.onClose}
          class="h-8 flex-row items-center rounded-lg border border-border px-3 hover:bg-foreground/4 active:bg-foreground/8 disabled:opacity-50"
        >
          <Text class="text-sm text-card-foreground">{t("shared.actions.cancel")}</Text>
        </Button>
        <Button
          testID="tun-advanced-save"
          disabled={props.busy()}
          onPress={props.onSave}
          class="h-8 flex-row items-center rounded-lg border border-primary bg-primary px-3 hover:bg-primary/90 active:bg-primary/80 disabled:opacity-50"
        >
          <Text class="text-sm font-medium text-primary-foreground">
            {t("shared.actions.save")}
          </Text>
        </Button>
      </View>
    </Dialog>
  );
}
