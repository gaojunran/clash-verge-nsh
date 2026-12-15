// Upstream's `BasePage` header (`base-page.tsx:24-33`, `page.scss:6-17`): the page's
// title in 20/700 and its actions, on the window's own surface above the content.
import { type JSX, Text, View } from "nsh";

export function PageHeader(props: { title: string; children?: JSX.Element }) {
  return (
    <View testID="page-header" class="h-[58px] shrink-0 flex-row items-center justify-between border-b border-border px-5">
      <Text class="text-xl font-bold text-foreground" style={{ numberOfLines: 1 }}>
        {props.title}
      </Text>
      <View class="flex-row items-center gap-1">{props.children}</View>
    </View>
  );
}
