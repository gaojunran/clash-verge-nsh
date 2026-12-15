// Upstream's `HomeSettingsDialog` (`src/pages/home.tsx:108`): one checkbox per
// home card. Unlike upstream's Save button this app applies each switch at once
// and writes `home_cards` back to `verge.yaml`, rolling it back if the write fails.
import { Text, View } from "nsh";
import { Button, Checkbox, Dialog } from "nsh/base";
import { t } from "nsh/i18n";
import { HOME_CARD_ORDER, type HomeCardKey } from "../home-cards";

export function HomeCardsDialog(props: {
  open: () => boolean;
  cards: () => Record<string, boolean>;
  busy: () => boolean;
  error: () => string;
  onClose: () => void;
  onToggle: (key: HomeCardKey, checked: boolean) => void;
}) {
  return (
    <Dialog
      testID="home-cards-dialog"
      open={props.open()}
      animation="fade"
      accessibilityLabel={t("home.page.settings.title")}
      onOpenChange={(event) => {
        if (!event.open) props.onClose();
      }}
      backdropClass="bg-black/40"
      class="m-auto w-[420px] gap-3 rounded-2xl bg-card p-5"
    >
      <Text class="text-lg font-medium text-card-foreground">
        {t("home.page.settings.title")}
      </Text>
      <View class="gap-0.5">
        <Each of={HOME_CARD_ORDER} key={(entry) => entry.key}>
          {(entry) => (
            <Checkbox
              testID={`home-card-${entry().key}`}
              checked={props.cards()[entry().key] === true}
              disabled={props.busy()}
              onChange={({ checked }) => props.onToggle(entry().key, checked)}
              class="flex-row items-center gap-2.5 rounded-md px-1 py-1.5 hover:bg-foreground/4 disabled:opacity-50"
              indicatorClass="group size-5 shrink-0 items-center justify-center rounded-[4px] border-2 border-foreground/40 transition-colors checked:border-primary checked:bg-primary"
              indicator={
                <Text class="hidden text-sm font-bold text-primary-foreground group-checked:flex">
                  ✓
                </Text>
              }
            >
              <Text class="text-base text-card-foreground">{t(entry().label)}</Text>
            </Checkbox>
          )}
        </Each>
      </View>
      <If when={props.error() !== ""}>
        <Text testID="home-cards-error" class="text-xs text-destructive" style={{ numberOfLines: 3 }}>
          {props.error()}
        </Text>
      </If>
      <View class="flex-row justify-end gap-2">
        <Button
          testID="home-cards-close"
          onPress={props.onClose}
          class="h-8 flex-row items-center rounded-lg border border-border px-3 hover:bg-foreground/4 active:bg-foreground/8"
        >
          <Text class="text-sm text-card-foreground">{t("shared.actions.close")}</Text>
        </Button>
      </View>
    </Dialog>
  );
}
