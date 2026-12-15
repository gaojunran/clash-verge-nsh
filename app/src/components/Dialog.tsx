// One dialog structure for every modal: title/header, body and actions, with
// radius-surface, the platform popover shadow and a 160ms fade + 4px entrance
// (`docs/native-design-plan.md` §5.1/§5.2).
import { createMotion, Easing, type JSX, reduceMotion, Text, View } from "nsh";
import { Dialog as BaseDialog } from "nsh/base";
import { controlChrome } from "../platform";
import { MOTION_POPOVER_MS } from "../motion";

function DialogBody(props: {
  title: string;
  subtitle?: string;
  headerAction?: JSX.Element;
  footer?: JSX.Element;
  children?: JSX.Element;
}) {
  const motion = createMotion(
    reduceMotion()
      ? {}
      : {
          enter: {
            duration: MOTION_POPOVER_MS,
            easing: Easing.bezier(0.2, 0, 0, 1),
            keyframes: { opacity: [0, 1], translateY: [4, 0] },
          },
        },
  );
  return (
    <View class="flex-col gap-0" style={motion.style}>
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
    </View>
  );
}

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
      animation="none"
      accessibilityLabel={props.accessibilityLabel ?? props.title}
      onOpenChange={props.onOpenChange}
      backdropClass="bg-overlay"
      class={`m-auto ${props.widthClass ?? "w-[440px]"} max-w-[92%] gap-0 overflow-hidden rounded-(--radius-surface) border border-separator bg-popover ${chrome.popoverShadowClass}`}
    >
      <If when={props.open}>
        <DialogBody
          title={props.title}
          subtitle={props.subtitle}
          headerAction={props.headerAction}
          footer={props.footer}
        >
          {props.children}
        </DialogBody>
      </If>
    </BaseDialog>
  );
}
