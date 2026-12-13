// What a route shows in P1: its title, what the page will hold, and (on the
// settings page) what the Rust extension reports, so the shell alone proves the
// native side is linked and answering.
import { Scroll, Text, View } from "nsh";
import { t } from "nsh/i18n";
import { Native } from "clash-verge-native";
import type { Route } from "../routes";

function Field(props: { label: string; value: string }) {
  return (
    <View class="flex-row items-center gap-4">
      <Text class="shrink-0 text-sm text-muted-foreground">{props.label}</Text>
      <Text class="flex-1 text-right text-sm text-card-foreground" style={{ numberOfLines: 1 }}>
        {props.value}
      </Text>
    </View>
  );
}

export function RoutePage(props: { route: () => Route }) {
  return (
    <Scroll class="flex-1">
      <View class="gap-4 p-6">
        <View class="gap-1">
          <Text class="text-xl font-semibold text-foreground">{t(props.route().label)}</Text>
          <Text class="text-sm text-muted-foreground">{t("shell.placeholder.title")}</Text>
        </View>

        <View class="gap-2 rounded-(--radius) border border-border bg-card p-4">
          <Text class="text-sm text-card-foreground">{t(props.route().planned)}</Text>
          <Text class="text-xs text-muted-foreground">{t("shell.placeholder.body")}</Text>
        </View>

        <If when={props.route().id === "settings"}>
          <View class="gap-2 rounded-(--radius) border border-border bg-card p-4">
            <Text class="text-sm font-medium text-card-foreground">{t("shell.native.title")}</Text>
            <Field label={t("shell.native.version")} value={Native.version()} />
            <Field label={t("shell.native.systemLanguage")} value={Native.systemLanguage()} />
            <Field label={t("shell.native.dataDir")} value={Native.dataDir()} />
            <Field label={t("shell.native.upstream")} value={Native.upstream()} />
          </View>
        </If>
      </View>
    </Scroll>
  );
}
