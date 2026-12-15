// Shared page bodies (`docs/design-spec.md` §1.4): a 10px inset on every side and
// a 12px gap between cards or toolbar rows, inside the RoutePage background.
import { type JSX, Scroll, View } from "nsh";

/** A fixed-height body whose list fills the remaining space and scrolls itself. */
export function PageContent(props: { children: JSX.Element }) {
  return <View class="flex-1 min-h-0 gap-3 px-2.5 py-2.5">{props.children}</View>;
}

/** A scrolling body for card pages. */
export function PageScroll(props: { children: JSX.Element }) {
  return (
    <Scroll class="flex-1">
      <View class="gap-3 px-2.5 py-2.5">{props.children}</View>
    </Scroll>
  );
}
