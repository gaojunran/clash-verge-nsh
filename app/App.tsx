// The app shell: a window of the app's own title bar, the sidebar of the eight
// pages, and the page the sidebar selects.
import { mount } from "nsh";
import { Window } from "nsh/desktop";
import { setLanguage, startupLanguage } from "./src/i18n";
import { Shell } from "./src/Shell";

// The user's language, or the system's, before the first frame.
setLanguage(startupLanguage());

mount(() => (
  <Window id="main">
    <Shell />
  </Window>
));
