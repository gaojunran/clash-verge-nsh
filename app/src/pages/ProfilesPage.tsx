// The profiles page at design batch 3 (`docs/design-spec.md` §4.4) plus P3's
// subscription actions (`docs/p3-plan.md` §1): importing from a URL, updating a
// remote subscription, selecting a profile and deleting one. The selected card
// keeps the primary bar and the runtime-config actions and their result.
import { effect, Scroll, signal, Text, View } from "nsh";
import { AlertDialog, Button, Dialog, Input } from "nsh/base";
import { t, type TranslationKey } from "nsh/i18n";
import { Native } from "clash-verge-native";
import checkCircle from "../../assets/icons/ui/check-circle.svg";
import clearIcon from "../../assets/icons/ui/clear.svg";
import cloudDownload from "../../assets/icons/ui/cloud-download.svg";
import generateIcon from "../../assets/icons/ui/generate.svg";
import retry from "../../assets/icons/ui/retry.svg";
import { Empty } from "../components/Empty";
import { ErrorState } from "../components/ErrorState";
import { Icon } from "../components/Icon";
import { IconButton } from "../components/IconButton";
import { Loading } from "../components/Loading";
import { PageHeader } from "../components/PageHeader";

type Summary = ReturnType<typeof Native.profileSummary>;
type Entry = Summary["items"][number];
type Generated = Awaited<ReturnType<typeof Native.generateConfig>>;

const TYPE_LABEL: Record<string, TranslationKey> = {
  local: "profiles.modals.profileForm.types.local",
  remote: "profiles.modals.profileForm.types.remote",
};

function typeLabel(type: string) {
  const key = TYPE_LABEL[type];
  return key ? t(key) : type;
}

function formatTime(unixSeconds: number): string {
  const date = new Date(unixSeconds * 1000);
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`;
}

function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${value >= 100 || unit === 0 ? value.toFixed(0) : value.toFixed(2)} ${units[unit]}`;
}

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function ProfileCard(props: {
  entry: () => Entry;
  selected: () => boolean;
  busy: () => boolean;
  updating: () => boolean;
  onSelect: () => void;
  onGenerate: () => void;
  onUpdate: () => void;
  onDelete: () => void;
}) {
  const updated = () => {
    const value = props.entry().updated;
    return value && value > 0 ? formatTime(value) : "";
  };
  const usage = () => {
    const extra = props.entry().extra;
    if (!extra || extra.total <= 0) return "";
    return `${formatBytes(extra.upload + extra.download)} / ${formatBytes(extra.total)}`;
  };
  return (
    <View
      testID={`profile-${props.entry().uid}`}
      class="flex-row items-center gap-3 rounded-lg bg-card px-4 py-2"
      classList={{
        "-ml-[3px] border-l-[3px] border-primary": props.selected(),
        "hover:bg-foreground/4 active:bg-foreground/6": !props.selected(),
      }}
      onPress={() => {
        if (!props.selected() && !props.busy()) props.onSelect();
      }}
    >
      <View class="min-w-0 flex-1 gap-0.5">
        <Text
          class="text-lg font-medium"
          classList={{
            "text-primary": props.selected(),
            "text-card-foreground": !props.selected(),
          }}
          style={{ numberOfLines: 1 }}
        >
          {props.entry().name || props.entry().uid}
        </Text>
        <Text class="text-sm text-muted-foreground" style={{ numberOfLines: 1 }}>
          {[typeLabel(props.entry().type), updated()].filter(Boolean).join(" · ")}
        </Text>
        <If when={usage() !== ""}>
          <Text testID={`profile-usage-${props.entry().uid}`} class="text-xs text-muted-foreground">
            {usage()}
          </Text>
        </If>
      </View>
      <If when={props.entry().type === "remote"}>
        <IconButton
          testID={`profile-refresh-${props.entry().uid}`}
          icon={retry}
          label={props.updating() ? t("shell.profiles.updating") : t("profiles.components.menu.update")}
          disabled={props.busy()}
          onPress={props.onUpdate}
        />
      </If>
      <If when={props.selected()}>
        <IconButton
          testID="profile-generate"
          icon={generateIcon}
          label={props.busy() ? t("shell.profiles.generating") : t("shell.profiles.generate")}
          disabled={props.busy()}
          onPress={props.onGenerate}
        />
      </If>
      <IconButton
        testID={`profile-delete-${props.entry().uid}`}
        icon={clearIcon}
        label={t("shared.actions.delete")}
        disabled={props.busy()}
        onPress={props.onDelete}
      />
    </View>
  );
}

function RuntimeStatus(props: {
  busy: () => boolean;
  generated: () => Generated | null;
  failure: () => string | null;
  onRetry: () => void;
}) {
  return (
    <View testID="profiles-runtime" class="rounded-lg bg-card px-4 py-2">
      <If when={props.busy()}>
        <Loading label={t("shell.profiles.generating")} />
      </If>
      <If when={!props.busy() && props.failure() !== null}>
        <ErrorState
          title={t("shell.profiles.failed")}
          message={props.failure() ?? ""}
          onRetry={props.onRetry}
        />
      </If>
      <If when={!props.busy() && props.failure() === null && props.generated() !== null}>
        <View class="gap-1 py-1">
          <View class="flex-row items-center gap-2">
            <Icon src={checkCircle} size={16} class="tint-success" />
            <Text class="text-sm font-medium text-success">{t("shell.profiles.generated")}</Text>
          </View>
          <View class="flex-row items-center gap-2">
            <Text class="shrink-0 text-xs text-muted-foreground">{t("shell.profiles.path")}</Text>
            <View class="flex-1" selectable>
              <Text class="text-xs text-muted-foreground" style={{ numberOfLines: 1 }}>
                {props.generated()?.path ?? ""}
              </Text>
            </View>
          </View>
          <View class="flex-row items-center gap-2">
            <Text class="shrink-0 text-xs text-muted-foreground">{t("shell.profiles.keys")}</Text>
            <Text testID="profiles-keys" class="text-xs font-medium text-card-foreground">
              {String(props.generated()?.keys.length ?? 0)}
            </Text>
          </View>
          <Each of={logsOf(props.generated())}>
            {(line) => (
              <Text class="text-xs text-muted-foreground" style={{ numberOfLines: 2 }}>
                {line()}
              </Text>
            )}
          </Each>
        </View>
      </If>
    </View>
  );
}

// The chain logs as one list of readable lines: `Script warn: …` reads better in a
// card than a nested object, and the renderer's notes already carry their level.
function logsOf(generated: Generated | null) {
  const logs = (generated?.logs ?? {}) as Record<string, string[]>;
  return Object.entries(logs).flatMap(([uid, lines]) =>
    lines.map((line) => `${uid || "profile"} ${line}`),
  );
}

function ImportDialog(props: {
  open: () => boolean;
  url: () => string;
  busy: () => boolean;
  error: () => string | null;
  onOpenChange: (open: boolean) => void;
  onUrlChange: (url: string) => void;
  onSubmit: () => void;
}) {
  return (
    <Dialog
      testID="profile-import-dialog"
      open={props.open()}
      animation="fade"
      accessibilityLabel={t("shell.profiles.newSubscription")}
      onOpenChange={(event) => {
        if (!event.open) props.onOpenChange(false);
      }}
      backdropClass="bg-black/40"
      class="m-auto w-[420px] gap-3 rounded-2xl bg-card p-5"
    >
      <Text class="text-lg font-medium text-card-foreground">
        {t("shell.profiles.newSubscription")}
      </Text>
      <Input
        testID="profile-import-url"
        value={props.url()}
        onChange={({ value }) => props.onUrlChange(value)}
        placeholder={t("profiles.modals.profileForm.fields.subscriptionUrl")}
        autoCorrect={false}
        autoCapitalize="none"
        onSubmit={() => props.onSubmit()}
        class="h-9 rounded-lg border border-foreground/23 bg-background px-2.5 text-sm text-card-foreground placeholder:text-muted-foreground focus:border-primary"
      />
      <If when={props.error() !== null}>
        <Text testID="profile-import-error" class="text-sm text-destructive">
          {`${t("profiles.page.feedback.errors.importFailed")}: ${props.error() ?? ""}`}
        </Text>
      </If>
      <View class="flex-row justify-end gap-2">
        <Button
          testID="profile-import-cancel"
          disabled={props.busy()}
          onPress={() => props.onOpenChange(false)}
          class="h-8 flex-row items-center rounded-lg border border-border px-3 hover:bg-foreground/4 active:bg-foreground/8 disabled:opacity-50"
        >
          <Text class="text-sm text-card-foreground">{t("shared.actions.cancel")}</Text>
        </Button>
        <Button
          testID="profile-import-submit"
          disabled={props.busy() || props.url().trim() === ""}
          onPress={() => props.onSubmit()}
          class="h-8 flex-row items-center rounded-lg border border-primary bg-primary px-3 hover:bg-primary/90 active:bg-primary/80 disabled:opacity-50"
        >
          <Text class="text-sm font-medium text-primary-foreground">
            {props.busy() ? t("shell.profiles.importing") : t("profiles.page.actions.import")}
          </Text>
        </Button>
      </View>
    </Dialog>
  );
}

export function ProfilesPage() {
  const summary = signal<Summary>(Native.profileSummary());
  const generated = signal<Generated | null>(null);
  const failure = signal<string | null>(null);
  const busy = signal(false);
  const actionBusy = signal<string | null>(null);
  const actionFailure = signal<{ title: string; message: string } | null>(null);
  const importOpen = signal(false);
  const importUrl = signal("");
  const importError = signal<string | null>(null);

  const profiles = () =>
    summary().items.filter((item) => item.type === "local" || item.type === "remote");

  const anyBusy = () => busy() || actionBusy() !== null;

  const generate = async () => {
    busy.set(true);
    failure.set(null);
    generated.set(null);
    try {
      generated.set(await Native.generateConfig());
      summary.set(Native.profileSummary());
    } catch (error) {
      failure.set(errorMessage(error));
    } finally {
      busy.set(false);
    }
  };

  const reload = async () => {
    busy.set(true);
    failure.set(null);
    generated.set(null);
    try {
      await Native.reloadConfig();
      summary.set(Native.profileSummary());
    } catch (error) {
      failure.set(errorMessage(error));
      busy.set(false);
      return;
    }
    busy.set(false);
    if (summary().current) await generate();
  };

  const submitImport = async () => {
    const url = importUrl().trim();
    if (!url || anyBusy()) return;
    actionBusy.set("import");
    importError.set(null);
    try {
      const next = await Native.importProfile(url);
      summary.set(next);
      importOpen.set(false);
      importUrl.set("");
    } catch (error) {
      importError.set(errorMessage(error));
    } finally {
      actionBusy.set(null);
    }
  };

  const select = async (uid: string) => {
    if (uid === summary().current || anyBusy()) return;
    actionBusy.set(uid);
    actionFailure.set(null);
    try {
      generated.set(await Native.selectProfile(uid));
      failure.set(null);
      summary.set({ ...summary(), current: uid });
    } catch (error) {
      actionFailure.set({ title: t("shell.profiles.actionFailed"), message: errorMessage(error) });
    } finally {
      actionBusy.set(null);
    }
  };

  const update = async (uid: string) => {
    if (anyBusy()) return;
    actionBusy.set(uid);
    actionFailure.set(null);
    try {
      summary.set(await Native.updateProfile(uid));
    } catch (error) {
      actionFailure.set({ title: t("shell.profiles.actionFailed"), message: errorMessage(error) });
    } finally {
      actionBusy.set(null);
    }
  };

  const remove = async (uid: string) => {
    if (anyBusy()) return;
    const entry = summary().items.find((item) => item.uid === uid);
    const result = await AlertDialog.show({
      title: t("shell.profiles.deleteConfirm"),
      description: entry?.name || entry?.uid || uid,
      actions: [
        { id: "cancel", label: t("shared.actions.cancel"), role: "cancel" },
        { id: "delete", label: t("shared.actions.delete"), role: "destructive" },
      ],
    });
    if (result.action !== "delete") return;
    actionBusy.set(uid);
    actionFailure.set(null);
    try {
      const next = await Native.deleteProfile(uid);
      summary.set(next);
      generated.set(null);
      failure.set(null);
    } catch (error) {
      actionFailure.set({ title: t("shell.profiles.actionFailed"), message: errorMessage(error) });
    } finally {
      actionBusy.set(null);
    }
  };

  // Rendering on arrival is what this stage's page is for, and the numbers it
  // shows are the ones the core would read. With no current profile there is
  // nothing to render — and on the web target there are no files at all. An
  // import or selection already renders in the backend, so this runs only for
  // the profile the page opened with.
  let started = false;
  effect(() => {
    if (started) return;
    started = true;
    if (summary().current) void generate();
  });

  return (
    <View testID="profiles-page" class="flex-1 bg-background">
      <PageHeader title={t("layout.components.navigation.tabs.profiles")}>
        <IconButton
          testID="profiles-import"
          icon={cloudDownload}
          label={t("shell.profiles.newSubscription")}
          disabled={anyBusy()}
          onPress={() => {
            importError.set(null);
            importOpen.set(true);
          }}
        />
        <IconButton
          testID="profiles-reload"
          icon={retry}
          label={t("shared.actions.refresh")}
          disabled={busy()}
          onPress={() => void reload()}
        />
        <IconButton
          testID="profiles-generate"
          icon={generateIcon}
          label={busy() ? t("shell.profiles.generating") : t("shell.profiles.generate")}
          disabled={busy() || summary().current === null}
          onPress={() => void generate()}
        />
      </PageHeader>

      <Scroll class="flex-1">
        <View class="gap-3 px-2.5 py-2.5">
          <If when={actionFailure() !== null}>
            <ErrorState
              title={actionFailure()?.title ?? ""}
              message={actionFailure()?.message ?? ""}
            />
          </If>

          <If when={busy() || failure() !== null || generated() !== null}>
            <RuntimeStatus
              busy={busy}
              generated={generated}
              failure={failure}
              onRetry={() => void generate()}
            />
          </If>

          <If
            when={profiles().length > 0}
            else={
              <View class="py-6">
                <Empty
                  text={t("shell.profiles.empty")}
                  hint={t("shell.profiles.emptyHint")}
                />
              </View>
            }
          >
            <View class="gap-3">
              <Each of={profiles()} key={(item) => item.uid}>
                {(entry) => (
                  <ProfileCard
                    entry={entry}
                    selected={() => entry().uid === summary().current}
                    busy={anyBusy}
                    updating={() => actionBusy() === entry().uid}
                    onSelect={() => void select(entry().uid)}
                    onGenerate={() => void generate()}
                    onUpdate={() => void update(entry().uid)}
                    onDelete={() => void remove(entry().uid)}
                  />
                )}
              </Each>
            </View>
          </If>
        </View>
      </Scroll>

      <ImportDialog
        open={importOpen}
        url={importUrl}
        busy={() => actionBusy() === "import"}
        error={importError}
        onOpenChange={(open) => {
          importOpen.set(open);
          if (!open) {
            importError.set(null);
          }
        }}
        onUrlChange={(url) => {
          importUrl.set(url);
          importError.set(null);
        }}
        onSubmit={() => void submitImport()}
      />
    </View>
  );
}
