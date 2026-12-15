// A neutral error panel inside the card it belongs to: a small destructive icon
// marks the failure, with what failed, why, and a way to try again.
import { Text, View } from "nsh";
import { t } from "nsh/i18n";
import error from "../../assets/icons/ui/error.svg";
import retry from "../../assets/icons/ui/retry.svg";
import { Button } from "./Button";
import { Icon } from "./Icon";

export function ErrorState(props: { title: string; message: string; testID?: string; onRetry?: () => void }) {
  return (
    <View testID={props.testID} class="items-center gap-2 rounded-(--radius-control) bg-surface-2 p-3">
      <Icon src={error} size={32} class="tint-destructive" />
      <Text class="text-sm font-medium text-foreground">{props.title}</Text>
      <Text class="text-center text-xs text-muted-foreground" style={{ numberOfLines: 3 }}>
        {props.message}
      </Text>
      <If when={props.onRetry}>
        <Button
          variant="secondary"
          onPress={() => props.onRetry?.()}
          class="mt-1"
        >
          <Icon src={retry} size={16} class="tint-destructive" />
          <Text class="text-sm font-medium text-destructive">{t("shared.actions.retry")}</Text>
        </Button>
      </If>
    </View>
  );
}
