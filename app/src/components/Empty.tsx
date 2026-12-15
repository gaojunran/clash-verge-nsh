// A quiet empty state: an inbox icon, one line of what is missing and an
// optional hint/action beneath it.
import { type ImageAsset, type JSX, Text, View } from "nsh";
import { t } from "nsh/i18n";
import empty from "../../assets/icons/ui/empty.svg";
import { Icon } from "./Icon";

export function Empty(props: { icon?: ImageAsset; text?: string; hint?: string; action?: JSX.Element }) {
  return (
    <View class="items-center justify-center gap-2 py-6">
      <Icon src={props.icon ?? empty} size={40} class="tint-muted-foreground/75" />
      <Text class="text-sm text-muted-foreground">{props.text ?? t("shared.statuses.empty")}</Text>
      <If when={props.hint}>
        <Text class="text-center text-xs text-muted-foreground">{props.hint}</Text>
      </If>
      <If when={props.action}>{props.action}</If>
    </View>
  );
}
