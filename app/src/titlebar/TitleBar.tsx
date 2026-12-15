// The bar the app draws in place of the system's, as upstream's `.the-bar`
// (`layout.scss:197-213`): a drag area that leaves the system's window controls
// their room. The language lives on the settings page.
import { View } from "nsh";
import { TitleBar as Bar } from "nsh/base";
import { platformName, platformTokens, shellChrome } from "../platform";

export function TitleBar() {
  return (
    <Bar
      testID="titlebar"
      class={`shrink-0 ${shellChrome().contentTitlebarClass}`}
      style={{ height: platformTokens[platformName].titlebarHeight }}
    >
      <View class="flex-1" />
    </Bar>
  );
}
