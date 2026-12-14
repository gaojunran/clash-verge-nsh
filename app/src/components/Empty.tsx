// Upstream's `BaseEmpty` (`base-empty.tsx`): an inbox and a line of what is missing,
// with what the user can do about it under them.
import { type ImageAsset, type JSX, Text, View } from "nsh";
import { t } from "nsh/i18n";
import empty from "../../assets/icons/ui/empty.svg";
import { Icon } from "./Icon";

export function Empty(props: { icon?: ImageAsset; text?: string; hint?: string; action?: JSX.Element }) {
  return (
    <View class="items-center justify-center gap-2 py-8">
      <Icon src={props.icon ?? empty} size={64} class="tint-muted-foreground/75" />
      <Text class="text-xl text-muted-foreground/75">{props.text ?? t("shared.statuses.empty")}</Text>
      <If when={props.hint}>
        <Text class="text-center text-sm text-muted-foreground">{props.hint}</Text>
      </If>
      <If when={props.action}>{props.action}</If>
    </View>
  );
}
