// A compact page header: the title at 20/600 and optional actions, using the
// platform page padding instead of a fixed bar with a title divider.
import { type JSX, Text, View } from "nsh";

export function PageHeader(props: { title: string; children?: JSX.Element }) {
  return (
    <View
      testID="page-header"
      class="h-12 shrink-0 flex-row items-center justify-between gap-4 px-(--page-padding)"
    >
      <Text class="text-xl font-semibold text-foreground" style={{ numberOfLines: 1 }}>
        {props.title}
      </Text>
      <View class="flex-row items-center gap-1">{props.children}</View>
    </View>
  );
}
