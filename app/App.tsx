// The app shell: a window of the app's own title bar, the sidebar of the eight
// pages, and the page the sidebar selects.
import { mount } from "nsh";
import { Window } from "nsh/desktop";
import { Shell } from "./src/Shell";

mount(() => (
  <Window id="main">
    <Shell />
  </Window>
));
