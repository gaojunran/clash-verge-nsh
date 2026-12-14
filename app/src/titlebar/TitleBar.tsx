// The bar the app draws in place of the system's, as upstream's `.the-bar`
// (`layout.scss:197-213`): a drag area that leaves the system's window controls
// their room. The language lives on the settings page.
import { View } from "nsh";
import { TitleBar as Bar } from "nsh/base";

export function TitleBar() {
  return (
    <Bar class="h-9 bg-sidebar">
      <View class="flex-1" />
    </Bar>
  );
}
