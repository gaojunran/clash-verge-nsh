// The app shell: a window of the app's own title bar, the sidebar of the eight
// pages, and the page the sidebar selects.
import { mount, setColorScheme } from "nsh";
import { Window } from "nsh/desktop";
import { applyLanguage, startupLanguage } from "./src/i18n";
import { Shell } from "./src/Shell";
import { themeMode } from "./src/theme";

// The user's language and appearance, or the system's, before the first frame.
applyLanguage(startupLanguage());
setColorScheme(themeMode());

mount(() => (
  <Window id="main">
    <Shell />
  </Window>
));
