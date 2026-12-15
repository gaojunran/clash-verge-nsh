// An error inside the card it belongs to, as upstream's traffic card shows one
// (`enhanced-traffic-stats.tsx:158-185`): what failed, why, and a way to try again.
import { Text, View } from "nsh";
import { Button } from "nsh/base";
import { t } from "nsh/i18n";
import error from "../../assets/icons/ui/error.svg";
import retry from "../../assets/icons/ui/retry.svg";
import { Icon } from "./Icon";

export function ErrorState(props: { title: string; message: string; testID?: string; onRetry?: () => void }) {
  return (
    <View testID={props.testID} class="items-center gap-2 rounded-lg bg-destructive/10 p-4">
      <Icon src={error} size={48} class="tint-destructive" />
      <Text class="text-base font-medium text-foreground">{props.title}</Text>
      <Text class="text-center text-sm text-muted-foreground" style={{ numberOfLines: 3 }}>
        {props.message}
      </Text>
      <If when={props.onRetry}>
        <Button
          onPress={() => props.onRetry?.()}
          class="mt-1 flex-row items-center gap-1.5 rounded-lg border border-destructive/50 px-3 py-1 hover:bg-destructive/8 active:bg-destructive/15"
        >
          <Icon src={retry} size={18} class="tint-destructive" />
          <Text class="text-sm font-medium text-destructive">{t("shared.actions.retry")}</Text>
        </Button>
      </If>
    </View>
  );
}
