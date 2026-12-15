// Shared page bodies (`docs/design-spec.md` §1.4): the platform page padding on
// every side and the group gap between cards or toolbar rows.
import { type JSX, Scroll, View } from "nsh";

/** A fixed-height body whose list fills the remaining space and scrolls itself. */
export function PageContent(props: { children: JSX.Element }) {
  return (
    <View class="flex-1 min-h-0 gap-(--group-gap) px-(--page-padding) pt-2 pb-(--page-padding)">
      {props.children}
    </View>
  );
}

/** A scrolling body for card pages. */
export function PageScroll(props: { children: JSX.Element }) {
  return (
    <Scroll class="flex-1">
      <View class="gap-(--group-gap) px-(--page-padding) pt-2 pb-(--page-padding)">
        {props.children}
      </View>
    </Scroll>
  );
}
