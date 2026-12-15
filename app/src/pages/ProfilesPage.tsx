// The profiles page at design batch 3 (`docs/design-spec.md` §4.4) plus P3's
// subscription actions (`docs/p3-plan.md` §1): importing from a URL, updating a
// remote subscription, selecting a profile and deleting one. The selected card
// keeps the primary bar and the runtime-config actions and their result.
import { cleanup, effect, Scroll, signal, Text, View } from "nsh";
import { AlertDialog, Button, Dialog, Input } from "nsh/base";
import { t, type TranslationKey } from "nsh/i18n";
import { Native } from "clash-verge-native";
import checkCircle from "../../assets/icons/ui/check-circle.svg";
import clearIcon from "../../assets/icons/ui/clear.svg";
import cloudDownload from "../../assets/icons/ui/cloud-download.svg";
import cloudUpload from "../../assets/icons/ui/cloud-upload.svg";
import developerBoard from "../../assets/icons/ui/developer-board.svg";
import downIcon from "../../assets/icons/ui/down.svg";
import editIcon from "../../assets/icons/ui/edit.svg";
import generateIcon from "../../assets/icons/ui/generate.svg";
import restartIcon from "../../assets/icons/ui/restart.svg";
import retry from "../../assets/icons/ui/retry.svg";
import upIcon from "../../assets/icons/ui/up.svg";
import { Card } from "../components/Card";
import { Empty } from "../components/Empty";
import { ErrorState } from "../components/ErrorState";
import { Icon } from "../components/Icon";
import { IconButton } from "../components/IconButton";
import { ImportDialog } from "../components/ImportDialog";
import { Loading } from "../components/Loading";
import { PageHeader } from "../components/PageHeader";
import { ToggleSwitch } from "../components/ToggleSwitch";
import { notifyEvent } from "../notify";
import {
  readProfileAutoUpdateStatus,
  type AutoUpdateResult,
  type AutoUpdateStatus,
} from "../profile-auto-update";
import { profileSummaryVersion } from "../profile-summary";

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

function formatDate(unixSeconds: number): string {
  const date = new Date(unixSeconds * 1000);
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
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
  first: () => boolean;
  last: () => boolean;
  lastAutoUpdate: () => AutoUpdateResult | null;
  onSelect: () => void;
  onGenerate: () => void;
  onUpdate: () => void;
  onToggleAutoUpdate: (checked: boolean) => void;
  onMoveUp: () => void;
  onMoveDown: () => void;
  onDelete: () => void;
}) {
  const updated = () => {
    const value = props.entry().updated;
    return value && value > 0 ? formatTime(value) : "";
  };
  const usage = () => {
    const extra = props.entry().extra;
    if (!extra) return "";
    const used = extra.upload + extra.download;
    if (extra.total > 0) return `${formatBytes(used)} / ${formatBytes(extra.total)}`;
    return used > 0 ? formatBytes(used) : "";
  };
  const expires = () => {
    const expire = props.entry().extra?.expire ?? 0;
    return expire > 0 ? `${t("shell.profiles.expires")} ${formatDate(expire)}` : "";
  };
  const autoUpdateStatus = () => {
    const result = props.lastAutoUpdate();
    if (!result) return null;
    return {
      failed: !result.success,
      text: result.success
        ? t("shell.profiles.autoUpdate.updated")
        : `${t("shell.profiles.autoUpdate.failed")}: ${result.message}`,
    };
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
        <If when={usage() !== "" || expires() !== ""}>
          <View class="flex-row flex-wrap items-center gap-x-2 gap-y-0.5">
            <If when={usage() !== ""}>
              <Text testID={`profile-usage-${props.entry().uid}`} class="text-xs text-muted-foreground">
                {usage()}
              </Text>
            </If>
            <If when={expires() !== ""}>
              <Text testID={`profile-expire-${props.entry().uid}`} class="text-xs text-muted-foreground">
                {expires()}
              </Text>
            </If>
          </View>
        </If>
        <If when={autoUpdateStatus() !== null}>
          <Text
            testID={`profile-auto-status-${props.entry().uid}`}
            class="text-xs"
            classList={{
              "text-destructive": autoUpdateStatus()?.failed === true,
              "text-muted-foreground": autoUpdateStatus()?.failed !== true,
            }}
            style={{ numberOfLines: 2 }}
          >
            {autoUpdateStatus()?.text ?? ""}
          </Text>
        </If>
      </View>
      <IconButton
        testID={`profile-up-${props.entry().uid}`}
        icon={upIcon}
        label={t("shell.profiles.moveUp")}
        disabled={props.busy() || props.first()}
        onPress={props.onMoveUp}
      />
      <IconButton
        testID={`profile-down-${props.entry().uid}`}
        icon={downIcon}
        label={t("shell.profiles.moveDown")}
        disabled={props.busy() || props.last()}
        onPress={props.onMoveDown}
      />
      <If when={props.entry().type === "remote"}>
        <View class="flex-row items-center gap-1.5">
          <Text class="text-xs text-muted-foreground" style={{ numberOfLines: 1 }}>
            {t("profiles.modals.profileForm.fields.allowAutoUpdate")}
          </Text>
          <ToggleSwitch
            testID={`profile-auto-update-${props.entry().uid}`}
            label={t("profiles.modals.profileForm.fields.allowAutoUpdate")}
            checked={props.entry().autoUpdate !== false}
            disabled={props.busy()}
            onChange={props.onToggleAutoUpdate}
          />
        </View>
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

const CHAIN_KEYS: { key: "merge" | "script" | "rules" | "proxies" | "groups"; label: TranslationKey }[] = [
  { key: "merge", label: "shell.profiles.chain.merge" },
  { key: "script", label: "shell.profiles.chain.script" },
  { key: "rules", label: "shell.profiles.chain.rules" },
  { key: "proxies", label: "shell.profiles.chain.proxies" },
  { key: "groups", label: "shell.profiles.chain.groups" },
];

function ChainCard(props: {
  summary: () => Summary;
  busy: () => boolean;
  onEdit: (uid: string, label: string) => void;
}) {
  const items = () =>
    CHAIN_KEYS.map(({ key, label }) => ({ key, label, uid: props.summary().chain[key] }));
  return (
    <Card
      testID="profiles-chain"
      title={t("shell.profiles.chainTitle")}
      icon={developerBoard}
      tone="secondary"
      noPadding
      action={
        <Text class="text-xs text-muted-foreground">{t("shell.profiles.chainHint")}</Text>
      }
    >
      <View>
        <Each of={items()} key={(item) => item.key}>
          {(item) => (
            <View
              testID={`chain-item-${item().uid}`}
              class="flex-row items-center gap-3 border-b border-border px-4 py-2 last:border-b-0"
            >
              <Text class="w-[72px] shrink-0 text-sm font-medium text-card-foreground">
                {t(item().label)}
              </Text>
              <Text
                class="min-w-0 flex-1 text-xs text-muted-foreground"
                style={{ numberOfLines: 1 }}
              >
                {item().uid}
              </Text>
              <IconButton
                testID={`chain-edit-${item().uid}`}
                icon={editIcon}
                label={t("profiles.components.menu.editFile")}
                disabled={props.busy()}
                onPress={() => props.onEdit(item().uid, t(item().label))}
              />
            </View>
          )}
        </Each>
      </View>
    </Card>
  );
}

function LocalImportDialog(props: {
  open: () => boolean;
  path: () => string;
  busy: () => boolean;
  error: () => string | null;
  onOpenChange: (open: boolean) => void;
  onPathChange: (path: string) => void;
  onBrowse: () => void;
  onSubmit: () => void;
}) {
  return (
    <Dialog
      testID="profile-local-dialog"
      open={props.open()}
      animation="fade"
      accessibilityLabel={t("shell.profiles.importLocal")}
      onOpenChange={(event) => {
        if (!event.open) props.onOpenChange(false);
      }}
      backdropClass="bg-black/40"
      class="m-auto w-[460px] gap-3 rounded-2xl bg-card p-5"
    >
      <Text class="text-lg font-medium text-card-foreground">
        {t("shell.profiles.importLocal")}
      </Text>
      <View class="flex-row items-center gap-2">
        <Input
          testID="profile-local-path"
          value={props.path()}
          onChange={({ value }) => props.onPathChange(value)}
          placeholder={t("shell.profiles.localPath")}
          autoCorrect={false}
          autoCapitalize="none"
          onSubmit={() => props.onSubmit()}
          class="h-9 flex-1 rounded-lg border border-foreground/23 bg-background px-2.5 text-sm text-card-foreground placeholder:text-muted-foreground focus:border-primary"
        />
        <Button
          testID="profile-local-browse"
          disabled={props.busy()}
          onPress={props.onBrowse}
          class="h-9 shrink-0 flex-row items-center rounded-lg border border-border px-3 hover:bg-foreground/4 active:bg-foreground/8 disabled:opacity-50"
        >
          <Text class="text-sm text-card-foreground">
            {t("profiles.components.fileInput.chooseFile")}
          </Text>
        </Button>
      </View>
      <Text class="text-xs text-muted-foreground">{t("shell.profiles.dropHint")}</Text>
      <If when={props.error() !== null}>
        <Text testID="profile-local-error" class="text-sm text-destructive">
          {`${t("profiles.page.feedback.errors.importFailed")}: ${props.error() ?? ""}`}
        </Text>
      </If>
      <View class="flex-row justify-end gap-2">
        <Button
          testID="profile-local-cancel"
          disabled={props.busy()}
          onPress={() => props.onOpenChange(false)}
          class="h-8 flex-row items-center rounded-lg border border-border px-3 hover:bg-foreground/4 active:bg-foreground/8 disabled:opacity-50"
        >
          <Text class="text-sm text-card-foreground">{t("shared.actions.cancel")}</Text>
        </Button>
        <Button
          testID="profile-local-submit"
          disabled={props.busy() || props.path().trim() === ""}
          onPress={props.onSubmit}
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

function EditorDialog(props: {
  open: () => boolean;
  uid: () => string;
  label: () => string;
  content: () => string;
  loading: () => boolean;
  saving: () => boolean;
  dirty: () => boolean;
  error: () => string | null;
  onChange: (content: string) => void;
  onSave: () => void;
  onClose: () => void;
}) {
  const title = () => {
    const base = t("profiles.components.menu.editFile");
    return props.label() ? `${base} · ${props.label()}` : base;
  };
  return (
    <Dialog
      testID="chain-editor-dialog"
      open={props.open()}
      animation="fade"
      accessibilityLabel={title()}
      onOpenChange={(event) => {
        if (!event.open && !props.saving()) props.onClose();
      }}
      backdropClass="bg-black/40"
      class="m-auto w-[640px] max-w-[92%] gap-3 rounded-2xl bg-card p-5"
    >
      <View class="gap-0.5">
        <Text class="text-lg font-medium text-card-foreground">{title()}</Text>
        <Text class="text-xs text-muted-foreground">{props.uid()}</Text>
      </View>
      <View class="h-[340px] rounded-lg border border-foreground/23 bg-background">
        <If when={props.loading()} else={
          <Input
            testID="chain-editor-content"
            multiline
            value={props.content()}
            onChange={({ value }) => props.onChange(value)}
            autoCorrect={false}
            autoCapitalize="none"
            class="h-full w-full rounded-lg px-3 py-2 font-mono text-xs text-card-foreground focus:border-primary"
          />
        }>
          <Loading label={t("shared.statuses.loading")} />
        </If>
      </View>
      <If when={props.error() !== null}>
        <Text testID="chain-editor-error" class="text-sm text-destructive">
          {props.error() ?? ""}
        </Text>
      </If>
      <View class="flex-row justify-end gap-2">
        <Button
          testID="chain-editor-cancel"
          disabled={props.saving()}
          onPress={props.onClose}
          class="h-8 flex-row items-center rounded-lg border border-border px-3 hover:bg-foreground/4 active:bg-foreground/8 disabled:opacity-50"
        >
          <Text class="text-sm text-card-foreground">{t("shared.actions.cancel")}</Text>
        </Button>
        <Button
          testID="chain-editor-save"
          disabled={props.loading() || props.saving() || !props.dirty()}
          onPress={props.onSave}
          class="h-8 flex-row items-center rounded-lg border border-primary bg-primary px-3 hover:bg-primary/90 active:bg-primary/80 disabled:opacity-50"
        >
          <Text class="text-sm font-medium text-primary-foreground">
            {props.saving() ? t("shared.statuses.saving") : t("shared.actions.save")}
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
  const localOpen = signal(false);
  const localPath = signal("");
  const localError = signal<string | null>(null);
  const dragging = signal(false);
  const editorUid = signal<string | null>(null);
  const editorLabel = signal("");
  const editorContent = signal("");
  const editorOriginal = signal("");
  const editorLoading = signal(false);
  const editorSaving = signal(false);
  const editorError = signal<string | null>(null);
  const autoStatus = signal<AutoUpdateStatus | null>(null);
  const refreshAutoStatus = async () => {
    autoStatus.set(await readProfileAutoUpdateStatus());
  };
  void refreshAutoStatus();
  const autoStatusTick = setInterval(() => void refreshAutoStatus(), 1000);
  cleanup(() => clearInterval(autoStatusTick));

  const lastAutoUpdate = (uid: string): AutoUpdateResult | null => {
    const results = autoStatus()?.results ?? [];
    for (let index = results.length - 1; index >= 0; index -= 1) {
      if (results[index].uid === uid) return results[index];
    }
    return null;
  };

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

  const updateAll = async () => {
    if (anyBusy()) return;
    actionBusy.set("__update_all__");
    actionFailure.set(null);
    try {
      const result = await Native.updateAllProfiles();
      summary.set(result.summary);
      if (result.failures.length > 0) {
        const message = result.failures
          .map((failure) => `${failure.name || failure.uid}: ${failure.message}`)
          .join("; ");
        actionFailure.set({ title: t("shell.profiles.actionFailed"), message });
        notifyEvent(
          "clash-verge-profiles",
          t("shell.notify.profilesUpdateFailed", { message }),
        );
      } else {
        const count = result.summary.items.filter((item) => item.type === "remote").length;
        notifyEvent("clash-verge-profiles", t("shell.notify.profilesUpdated", { count }));
      }
    } catch (error) {
      const message = errorMessage(error);
      actionFailure.set({ title: t("shell.profiles.actionFailed"), message });
      notifyEvent(
        "clash-verge-profiles",
        t("shell.notify.profilesUpdateFailed", { message }),
      );
    } finally {
      actionBusy.set(null);
    }
  };

  const move = async (uid: string, overUid: string) => {
    if (anyBusy()) return;
    actionBusy.set(uid);
    actionFailure.set(null);
    try {
      summary.set(await Native.reorderProfile(uid, overUid));
    } catch (error) {
      actionFailure.set({ title: t("shell.profiles.actionFailed"), message: errorMessage(error) });
    } finally {
      actionBusy.set(null);
    }
  };

  const browseLocal = async () => {
    if (actionBusy() !== null) return;
    localError.set(null);
    try {
      const picked = await Native.pickProfileFile();
      if (picked !== null) localPath.set(picked);
    } catch (error) {
      localError.set(errorMessage(error));
    }
  };

  const submitLocal = async () => {
    const path = localPath().trim();
    if (!path || anyBusy()) return;
    actionBusy.set("local");
    localError.set(null);
    try {
      summary.set(await Native.importLocalProfile(path));
      localOpen.set(false);
      localPath.set("");
    } catch (error) {
      localError.set(errorMessage(error));
    } finally {
      actionBusy.set(null);
    }
  };

  const importDropped = async (uri: string) => {
    if (anyBusy()) return;
    actionBusy.set("local");
    actionFailure.set(null);
    try {
      summary.set(await Native.importLocalProfile(uri));
      localOpen.set(false);
      localPath.set("");
    } catch (error) {
      actionFailure.set({
        title: t("profiles.page.feedback.errors.importFailed"),
        message: errorMessage(error),
      });
    } finally {
      actionBusy.set(null);
    }
  };

  const openEditor = async (uid: string, label: string) => {
    if (anyBusy()) return;
    editorUid.set(uid);
    editorLabel.set(label);
    editorContent.set("");
    editorOriginal.set("");
    editorError.set(null);
    editorLoading.set(true);
    try {
      const text = await Native.readProfileFile(uid);
      if (editorUid() !== uid) return;
      editorContent.set(text);
      editorOriginal.set(text);
    } catch (error) {
      if (editorUid() === uid) editorError.set(errorMessage(error));
    } finally {
      if (editorUid() === uid) editorLoading.set(false);
    }
  };

  const closeEditor = () => {
    if (editorSaving()) return;
    editorUid.set(null);
    editorError.set(null);
  };

  const saveEditor = async () => {
    const uid = editorUid();
    if (!uid || editorSaving() || editorLoading() || editorContent() === editorOriginal()) return;
    editorSaving.set(true);
    editorError.set(null);
    try {
      const saved = await Native.saveProfileFile(uid, editorContent());
      summary.set(saved.summary);
      if (saved.generated) {
        generated.set(saved.generated);
        failure.set(null);
      }
      editorUid.set(null);
    } catch (error) {
      editorError.set(errorMessage(error));
    } finally {
      editorSaving.set(false);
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
    const name = summary().items.find((item) => item.uid === uid)?.name || uid;
    actionBusy.set(uid);
    actionFailure.set(null);
    try {
      summary.set(await Native.updateProfile(uid));
      notifyEvent("clash-verge-profiles", t("shell.notify.profileUpdated", { name }));
    } catch (error) {
      const message = errorMessage(error);
      actionFailure.set({ title: t("shell.profiles.actionFailed"), message });
      notifyEvent(
        "clash-verge-profiles",
        t("shell.notify.profileUpdateFailed", { name, message }),
      );
    } finally {
      actionBusy.set(null);
    }
  };

  const setAutoUpdate = async (uid: string, enabled: boolean) => {
    if (anyBusy()) return;
    actionBusy.set(uid);
    actionFailure.set(null);
    try {
      summary.set(await Native.setProfileAutoUpdate(uid, enabled));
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

  effect(() => {
    profileSummaryVersion();
    summary.set(Native.profileSummary());
  });

  return (
    <View
      testID="profiles-page"
      class="flex-1 bg-background"
      onFileDragEnter={() => dragging.set(true)}
      onFileDragLeave={() => dragging.set(false)}
      onFileDrop={(event) => {
        dragging.set(false);
        const uri =
          event.uris.find((value) => /\.ya?ml(?:$|[?#])/i.test(value)) ?? event.uris[0];
        if (uri) void importDropped(uri);
      }}
    >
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
          testID="profiles-import-local"
          icon={cloudUpload}
          label={t("shell.profiles.importLocal")}
          disabled={anyBusy()}
          onPress={() => {
            localError.set(null);
            localPath.set("");
            localOpen.set(true);
          }}
        />
        <IconButton
          testID="profiles-update-all"
          icon={retry}
          label={
            actionBusy() === "__update_all__"
              ? t("shell.profiles.updating")
              : t("profiles.page.actions.updateAll")
          }
          disabled={anyBusy() || profiles().every((item) => item.type !== "remote")}
          onPress={() => void updateAll()}
        />
        <IconButton
          testID="profiles-reload"
          icon={restartIcon}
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

      <If when={dragging()}>
        <View class="bg-primary/10 px-2.5 py-1.5">
          <Text class="text-sm text-primary">{t("shell.profiles.dropHint")}</Text>
        </View>
      </If>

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
                {(entry, index) => (
                  <ProfileCard
                    entry={entry}
                    selected={() => entry().uid === summary().current}
                    busy={anyBusy}
                    updating={() => actionBusy() === entry().uid}
                    lastAutoUpdate={() => lastAutoUpdate(entry().uid)}
                    first={() => index() === 0}
                    last={() => index() === profiles().length - 1}
                    onSelect={() => void select(entry().uid)}
                    onGenerate={() => void generate()}
                    onUpdate={() => void update(entry().uid)}
                    onToggleAutoUpdate={(checked) => void setAutoUpdate(entry().uid, checked)}
                    onMoveUp={() => {
                      const list = profiles();
                      const at = list.findIndex((item) => item.uid === entry().uid);
                      const target = at > 0 ? list[at - 1] : null;
                      if (target) void move(entry().uid, target.uid);
                    }}
                    onMoveDown={() => {
                      const list = profiles();
                      const at = list.findIndex((item) => item.uid === entry().uid);
                      const target = at >= 0 && at < list.length - 1 ? list[at + 1] : null;
                      if (target) void move(entry().uid, target.uid);
                    }}
                    onDelete={() => void remove(entry().uid)}
                  />
                )}
              </Each>
            </View>
          </If>

          <If when={summary().current !== null}>
            <ChainCard
              summary={summary}
              busy={anyBusy}
              onEdit={(uid, label) => void openEditor(uid, label)}
            />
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

      <LocalImportDialog
        open={localOpen}
        path={localPath}
        busy={() => actionBusy() === "local"}
        error={localError}
        onOpenChange={(open) => {
          localOpen.set(open);
          if (!open) {
            localError.set(null);
          }
        }}
        onPathChange={(path) => {
          localPath.set(path);
          localError.set(null);
        }}
        onBrowse={() => void browseLocal()}
        onSubmit={() => void submitLocal()}
      />

      <EditorDialog
        open={() => editorUid() !== null}
        uid={() => editorUid() ?? ""}
        label={editorLabel}
        content={editorContent}
        loading={editorLoading}
        saving={editorSaving}
        dirty={() => editorContent() !== editorOriginal()}
        error={editorError}
        onChange={(content) => {
          editorContent.set(content);
          editorError.set(null);
        }}
        onSave={() => void saveEditor()}
        onClose={closeEditor}
      />
    </View>
  );
}
