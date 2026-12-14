// A select drawn as MUI's outlined field, the label sitting on its border
// (upstream's `PersistentSelect`, `current-proxy-card.tsx:271-420`); the list is
// `nsh/base`'s `Select`, which brings the keyboard and the popup.
import { type JSX, Text, View } from "nsh";
import { Select, type SelectEntry, type SelectItem } from "nsh/base";
import dropdown from "../../assets/icons/ui/dropdown.svg";
import { Icon } from "./Icon";

export function FieldSelect(props: {
  label: string;
  items: SelectItem[];
  value: string | null;
  /** What the field shows: the chosen title, or the app's words where nothing is. */
  display: string;
  disabled?: boolean;
  testID?: string;
  renderItem?: (entry: SelectEntry) => JSX.Element;
  onChange: (value: string) => void;
}) {
  return (
    <View class="relative pt-1.5">
      <Select
        testID={props.testID}
        accessibilityLabel={props.label}
        items={props.items}
        value={props.value}
        disabled={props.disabled}
        onChange={(event) => event.value !== null && props.onChange(event.value)}
        popupClass="max-h-[400px] rounded-lg bg-popover py-1 shadow-lg"
        itemClass="px-4 py-1.5 text-base text-popover-foreground focus:bg-foreground/6 selected:bg-primary/12"
        renderItem={props.renderItem}
        trigger={
          <View class="h-10 flex-row items-center rounded-lg border border-foreground/23 pl-3.5 pr-2 hover:border-foreground focus-visible:border-2 focus-visible:border-primary disabled:border-foreground/12">
            <Text
              class={`flex-1 text-base ${props.disabled ? "text-foreground/38" : "text-foreground"}`}
              style={{ numberOfLines: 1 }}
            >
              {props.display}
            </Text>
            <Icon src={dropdown} class={props.disabled ? "ml-2 tint-foreground/26" : "ml-2 tint-foreground/54"} />
          </View>
        }
      />
      <Text
        class={`absolute top-0 left-2 bg-card px-1 text-xs ${props.disabled ? "text-foreground/38" : "text-muted-foreground"}`}
      >
        {props.label}
      </Text>
    </View>
  );
}
