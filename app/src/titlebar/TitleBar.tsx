// The bar the app draws in place of the system's, as upstream's `.the-bar`
// (`layout.scss:197-213`): a drag area that leaves the system's window controls
// their room, and the language menu as an icon until the settings page takes it.
import { View } from "nsh";
import { TitleBar as Bar } from "nsh/base";
import { Menu } from "nsh/desktop";
import { t } from "nsh/i18n";
import globe from "../../assets/icons/ui/globe.svg";
import { IconButton } from "../components/IconButton";
import { languages, setLanguage } from "../i18n";

export function TitleBar() {
  const pickLanguage = () =>
    Menu.popup(languages().map(({ tag, name }) => ({ label: name, onSelect: () => setLanguage(tag) })));

  return (
    <Bar class="h-9 bg-sidebar">
      <View class="flex-1" />
      <View class="pr-2.5">
        <IconButton testID="language" icon={globe} iconSize={16} label={t("shell.language")} onPress={pickLanguage} />
      </View>
    </Bar>
  );
}
