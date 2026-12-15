// Upstream's `HomeSettingsDialog` (`src/pages/home.tsx:108`): one checkbox per
// home card. Unlike upstream's Save button this app applies each switch at once
// and writes `home_cards` back to `verge.yaml`, rolling it back if the write fails.
import { Text, View } from "nsh";
import { Checkbox } from "nsh/base";
import { t } from "nsh/i18n";
import { HOME_CARD_ORDER, type HomeCardKey } from "../home-cards";
import { controlChrome } from "../platform";
import { MOTION_INTERACTIVE_CLASS } from "../motion";
import { Button } from "./Button";
import { Dialog } from "./Dialog";

export function HomeCardsDialog(props: {
  open: () => boolean;
  cards: () => Record<string, boolean>;
  busy: () => boolean;
  error: () => string;
  onClose: () => void;
  onToggle: (key: HomeCardKey, checked: boolean) => void;
}) {
  const chrome = controlChrome();
  return (
    <Dialog
      testID="home-cards-dialog"
      open={props.open()}
      title={t("home.page.settings.title")}
      widthClass="w-[420px]"
      onOpenChange={(event) => {
        if (!event.open) props.onClose();
      }}
      footer={
        <View class="flex-row items-center gap-2">
          <Button
            testID="home-cards-close"
            variant="secondary"
            label={t("shared.actions.close")}
            onPress={props.onClose}
          />
        </View>
      }
    >
      <View class="gap-0.5">
        <Each of={HOME_CARD_ORDER} key={(entry) => entry.key}>
          {(entry) => (
            <Checkbox
              testID={`home-card-${entry().key}`}
              checked={props.cards()[entry().key] === true}
              disabled={props.busy()}
              onChange={({ checked }) => props.onToggle(entry().key, checked)}
              class={`min-h-(--row-height) flex-row items-center gap-2.5 rounded-(--radius-control) px-1.5 py-1 ${MOTION_INTERACTIVE_CLASS} hover:bg-surface-2 focus-visible:ring-2 focus-visible:ring-primary disabled:opacity-45`}
              indicatorClass={`group size-[18px] shrink-0 items-center justify-center ${chrome.badgeRadiusClass} border border-input bg-surface ${MOTION_INTERACTIVE_CLASS} checked:border-primary checked:bg-primary`}
              indicator={
                <Text class="hidden text-(length:--text-caption) font-semibold text-primary-foreground group-checked:flex">
                  ✓
                </Text>
              }
            >
              <Text class="text-sm text-card-foreground">{t(entry().label)}</Text>
            </Checkbox>
          )}
        </Each>
      </View>
      <If when={props.error() !== ""}>
        <Text testID="home-cards-error" class="text-xs text-destructive" style={{ numberOfLines: 3 }}>
          {props.error()}
        </Text>
      </If>
    </Dialog>
  );
}
