// A platform segmented control: surface-2 track, selected segment in the accent
// color with a sliding pill, no underline tail or press bounce.
import { type ImageAsset, Text, View } from "nsh";
import { Button } from "nsh/base";
import { Icon } from "./Icon";

export interface SegmentItem {
  value: string;
  label: string;
  icon?: ImageAsset;
  testID?: string;
}

export const SEGMENTED_INDICATOR_CLASS =
  "absolute inset-y-0 left-0 rounded-(--radius-control) bg-surface shadow-sm transition-transform duration-150 ease-out motion-reduce:transition-none";

export function SegmentedControl(props: {
  items: SegmentItem[];
  value: string;
  disabled?: boolean;
  testID?: string;
  onChange: (value: string) => void;
}) {
  const activeIndex = () => Math.max(0, props.items.findIndex((item) => item.value === props.value));
  return (
    <View
      testID={props.testID}
      class="h-(--control-height) flex-row rounded-(--radius-control) border border-separator bg-surface-2 p-[3px]"
    >
      <View class="relative flex-1 flex-row">
        <View
          class={SEGMENTED_INDICATOR_CLASS}
          style={{
            width: `${100 / Math.max(1, props.items.length)}%`,
            translate: `${activeIndex() * 100}% 0`,
          }}
        />
        <Each of={props.items} key={(item) => item.value}>
          {(item) => {
            const selected = () => props.value === item().value;
            return (
              <Button
                testID={item().testID}
                accessibilityLabel={item().label}
                selected={selected()}
                disabled={props.disabled}
                onPress={() => props.onChange(item().value)}
                class="relative h-full flex-1 flex-row items-center justify-center gap-1.5 rounded-(--radius-control) px-3 transition-colors duration-[120ms] motion-reduce:transition-none focus-visible:ring-2 focus-visible:ring-primary disabled:opacity-45"
              >
                <If when={item().icon}>
                  <Icon
                    src={item().icon!}
                    size={16}
                    class={selected() ? "tint-primary" : "tint-muted-foreground"}
                  />
                </If>
                <Text
                  class={`text-[13px] font-medium ${selected() ? "text-primary" : "text-muted-foreground"}`}
                  style={{ numberOfLines: 1 }}
                >
                  {item().label}
                </Text>
              </Button>
            );
          }}
        </Each>
      </View>
    </View>
  );
}
