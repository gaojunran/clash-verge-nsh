// A select with a static left label and a platform-height dropdown button, styled
// by the shared control tokens (`docs/native-design-plan.md` §5.2). `nsh/base`'s
// Select brings the keyboard and the popup.
import { type JSX, Text, View } from "nsh";
import { Select, type SelectEntry, type SelectItem } from "nsh/base";
import dropdown from "../../assets/icons/ui/dropdown.svg";
import { controlChrome } from "../platform";
import {
  MOTION_INTERACTIVE_CLASS,
  MOTION_POPOVER_CLASS,
  MOTION_POPOVER_STARTING_CLASS,
} from "../motion";
import { Icon } from "./Icon";

export function FieldSelect(props: {
  /** Static label at the left (also the screen-reader label unless accessibilityLabel is set). */
  label: string;
  accessibilityLabel?: string;
  /** Draw the left label; false for a standalone dropdown whose label is elsewhere. */
  showLabel?: boolean;
  widthClass?: string;
  items: SelectItem[];
  value: string | null;
  /** What the field shows: the chosen title, or the app's words where nothing is. */
  display: string;
  disabled?: boolean;
  testID?: string;
  renderItem?: (entry: SelectEntry) => JSX.Element;
  onChange: (value: string) => void;
}) {
  const chrome = controlChrome();
  const showLabel = () => props.showLabel !== false;
  const select = (
    <Select
      class="flex-1"
      testID={props.testID}
      accessibilityLabel={props.accessibilityLabel ?? props.label}
      items={props.items}
      value={props.value}
      disabled={props.disabled}
      onChange={(event) => event.value !== null && props.onChange(event.value)}
      popupClass={`max-h-[400px] rounded-(--radius-surface) border border-separator bg-popover py-1 ${chrome.popoverShadowClass} ${MOTION_POPOVER_CLASS}`}
      popupStartingClass={MOTION_POPOVER_STARTING_CLASS}
      popupEndingClass={MOTION_POPOVER_STARTING_CLASS}
      itemClass={`mx-1 flex-row items-center rounded-(--radius-control) px-2.5 py-1.5 text-sm text-popover-foreground ${MOTION_INTERACTIVE_CLASS} hover:bg-surface-2 focus:bg-surface-2 selected:bg-primary/12 selected:text-primary`}
      renderItem={props.renderItem}
      trigger={
        <View
          class={`h-(--control-height) w-full flex-row items-center rounded-(--radius-control) border border-input bg-surface pl-2.5 pr-1.5 ${MOTION_INTERACTIVE_CLASS} hover:border-foreground/35 focus-visible:border-primary focus-visible:ring-2 focus-visible:ring-primary/40 disabled:opacity-45`}
        >
          <Text
            class={`flex-1 text-sm ${props.disabled ? "text-muted-foreground" : "text-foreground"}`}
            style={{ numberOfLines: 1 }}
          >
            {props.display}
          </Text>
          <Icon src={dropdown} size={16} class="ml-1.5 tint-muted-foreground" />
        </View>
      }
    />
  );
  return (
    <View class="flex-row items-center gap-3">
      <If when={showLabel()}>
        <Text class="shrink-0 text-sm text-card-foreground" style={{ numberOfLines: 1 }}>
          {props.label}
        </Text>
      </If>
      <View class={showLabel() ? props.widthClass ?? "min-w-0 flex-1" : props.widthClass ?? "w-[160px]"}>
        {select}
      </View>
    </View>
  );
}

/** A dropdown without a visible label, for toolbars and page headers. */
export function SelectMenu(props: Omit<Parameters<typeof FieldSelect>[0], "showLabel">) {
  return <FieldSelect {...props} showLabel={false} />;
}
