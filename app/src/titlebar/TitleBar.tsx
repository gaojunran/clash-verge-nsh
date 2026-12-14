// The bar the app draws in place of the system's: it drags the window, leaves
// the system's window controls their room, and holds the language menu.
import { Text, View } from "nsh";
import { Menu, currentWindow, isAvailable, titleBar } from "nsh/desktop";
import { t } from "nsh/i18n";
import { languages, setLanguage } from "../i18n";

export function TitleBar(props: { collapsed: () => boolean; onToggleCollapsed: () => void }) {
  // The browser has no window of the app's (`isAvailable`): `titleBar()` reads
  // all zero there and the bar keeps the height nsh.json gives it.
  const win = isAvailable ? currentWindow() : null;
  const area = () => (win ? win.titleBar() : titleBar());

  const pickLanguage = (at: { x: number; y: number }) =>
    Menu.popup(
      languages().map(({ tag, name }) => ({ label: name, onSelect: () => setLanguage(tag) })),
      at,
    );

  return (
    <View
      desktop={{ windowDrag: true }}
      class="flex-row items-center border-b border-border bg-card"
      style={{
        height: area().height || 38,
        paddingLeft: area().left + 10,
        paddingRight: area().right + 10,
      }}
    >
      <View
        onPress={props.onToggleCollapsed}
        accessibilityLabel={props.collapsed() ? t("shell.sidebar.expand") : t("shell.sidebar.collapse")}
        class="size-6 items-center justify-center rounded-md hover:bg-muted active:bg-accent"
      >
        <Text class="text-sm text-muted-foreground">{props.collapsed() ? "»" : "«"}</Text>
      </View>
      <Text class="ml-2 text-sm font-semibold text-foreground">Clash Verge</Text>
      <View class="flex-1" />
      <View
        onPress={(e) => pickLanguage(e.pagePosition)}
        accessibilityLabel={t("shell.language")}
        class="rounded-md px-2 py-1 hover:bg-muted active:bg-accent"
      >
        <Text class="text-xs text-muted-foreground">{t("shell.language")}</Text>
      </View>
    </View>
  );
}
