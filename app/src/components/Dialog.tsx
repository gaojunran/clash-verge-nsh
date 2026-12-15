// One dialog structure for every modal: title/header, body and actions, with
// radius-surface and the platform popover shadow (`docs/native-design-plan.md` §5.2).
import { type JSX, Text, View } from "nsh";
import { Dialog as BaseDialog } from "nsh/base";
import { controlChrome } from "../platform";

export function Dialog(props: {
  testID?: string;
  open: boolean;
  title: string;
  accessibilityLabel?: string;
  subtitle?: string;
  headerAction?: JSX.Element;
  footer?: JSX.Element;
  widthClass?: string;
  children?: JSX.Element;
  onOpenChange: (event: { open: boolean }) => void;
}) {
  const chrome = controlChrome();
  return (
    <BaseDialog
      testID={props.testID}
      open={props.open}
      animation="fade"
      accessibilityLabel={props.accessibilityLabel ?? props.title}
      onOpenChange={props.onOpenChange}
      backdropClass="bg-black/40"
      class={`m-auto ${props.widthClass ?? "w-[440px]"} max-w-[92%] gap-0 overflow-hidden rounded-(--radius-surface) border border-separator bg-popover ${chrome.popoverShadowClass}`}
    >
      <View class="flex-row items-center gap-3 border-b border-separator px-5 py-3.5">
        <View class="min-w-0 flex-1 gap-0.5">
          <Text class="text-base font-semibold text-popover-foreground" style={{ numberOfLines: 1 }}>
            {props.title}
          </Text>
          <If when={props.subtitle}>
            <Text class="text-xs text-muted-foreground" style={{ numberOfLines: 1 }}>
              {props.subtitle ?? ""}
            </Text>
          </If>
        </View>
        <If when={props.headerAction}>
          <View class="shrink-0 flex-row items-center gap-2">{props.headerAction}</View>
        </If>
      </View>
      <View class="gap-3 px-5 py-4">{props.children}</View>
      <If when={props.footer}>
        <View class="flex-row items-center justify-end gap-2 border-t border-separator px-5 py-3">
          {props.footer}
        </View>
      </If>
    </BaseDialog>
  );
}
