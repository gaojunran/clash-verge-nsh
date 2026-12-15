// The TUN advanced settings dialog (`docs/tun.md`): stack, device, routing and
// MTU fields saved through the existing `patchClashConfig` pipeline.
import { type JSX, Text, View } from "nsh";
import { t } from "nsh/i18n";
import type { TunAdvancedValues, TunStack } from "../tunAdvanced";
import { Button } from "./Button";
import { Dialog } from "./Dialog";
import { Input } from "./Input";
import { SegmentedControl } from "./SegmentedControl";
import { ToggleSwitch } from "./ToggleSwitch";

const STACKS: TunStack[] = ["system", "gvisor", "mixed"];

const INPUT_CLASS = "w-[190px]";

function Row(props: { label: string; children: JSX.Element }) {
  return (
    <View class="flex-row items-center justify-between gap-3 border-t border-separator py-2 first:border-t-0">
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
      title={t("shell.settings.tunAdvanced.title")}
      widthClass="w-[440px]"
      onOpenChange={(event) => {
        if (!event.open) props.onClose();
      }}
      footer={
        <View class="flex-row items-center gap-2">
          <Button
            testID="tun-advanced-cancel"
            variant="secondary"
            label={t("shared.actions.cancel")}
            disabled={props.busy()}
            onPress={props.onClose}
          />
          <Button
            testID="tun-advanced-save"
            variant="primary"
            label={t("shared.actions.save")}
            disabled={props.busy()}
            onPress={props.onSave}
          />
        </View>
      }
    >
      <View>
        <Row label={t("shell.settings.tunAdvanced.stack")}>
          <View class="w-[210px]">
            <SegmentedControl
              items={STACKS.map((stack) => ({
                value: stack,
                label: stack,
                testID: `tun-advanced-stack-${stack}`,
              }))}
              value={values().stack}
              disabled={props.busy()}
              onChange={(stack) => props.update({ stack: stack as TunStack })}
            />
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
    </Dialog>
  );
}
