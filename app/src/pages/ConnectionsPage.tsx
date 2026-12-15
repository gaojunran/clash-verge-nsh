// The connections page (docs/p3-plan.md §3): every live connection the core
// pushes once a second as a compact table — host (with inbound type and
// process), rule, chains, upload/download totals with rates, and start time.
// The stream and the per-connection rates live in Rust (`api/streams.rs`); this
// page draws the snapshot, filters it, sorts it, hides columns, freezes the view
// on pause and sends the two DELETE calls. Row clicks open a detail dialog.
import { cleanup, List, signal, Storage, Text, View } from "nsh";
import { Button, Dialog, Input } from "nsh/base";
import { t, type TranslationKey } from "nsh/i18n";
import { Native } from "clash-verge-native";
import clearIcon from "../../assets/icons/ui/clear.svg";
import closeIcon from "../../assets/icons/ui/close.svg";
import eyeIcon from "../../assets/icons/ui/eye.svg";
import pauseIcon from "../../assets/icons/ui/pause.svg";
import playIcon from "../../assets/icons/ui/play.svg";
import { Chip } from "../components/Chip";
import { Empty } from "../components/Empty";
import { ErrorState } from "../components/ErrorState";
import { IconButton } from "../components/IconButton";
import { PageContent } from "../components/PageContent";
import { PageHeader } from "../components/PageHeader";
import { ToggleSwitch } from "../components/ToggleSwitch";
import { byteRate, bytes } from "../proxy-view";

interface ConnectionRow {
  id: string;
  host: string;
  process: string;
  network: string;
  kind: string;
  source: string;
  destination: string;
  chains: string;
  rule: string;
  start: string;
  upload: number;
  download: number;
  uploadSpeed: number;
  downloadSpeed: number;
}

interface ConnectionsSnapshot {
  uploadTotal: number;
  downloadTotal: number;
  active: ConnectionRow[];
}

type Accessor<T> = () => T;
type ColumnKey = "host" | "download" | "upload" | "dlSpeed" | "ulSpeed" | "chains" | "rule" | "time";

interface ColumnDef {
  key: ColumnKey;
  label: TranslationKey;
}

interface SortState {
  field: ColumnKey;
  desc: boolean;
}

const EMPTY: ConnectionsSnapshot = { uploadTotal: 0, downloadTotal: 0, active: [] };
const EMPTY_ROW: ConnectionRow = {
  id: "",
  host: "",
  process: "",
  network: "",
  kind: "",
  source: "",
  destination: "",
  chains: "",
  rule: "",
  start: "",
  upload: 0,
  download: 0,
  uploadSpeed: 0,
  downloadSpeed: 0,
};

// Upstream's column fields that fit this compact table (the host cell keeps its
// type/network badge and process line); the column manager toggles them and the
// visibility map persists under upstream's key through NSH Storage.
const COLUMNS: ColumnDef[] = [
  { key: "host", label: "connections.components.fields.host" },
  { key: "download", label: "shared.labels.downloaded" },
  { key: "upload", label: "shared.labels.uploaded" },
  { key: "dlSpeed", label: "connections.components.fields.dlSpeed" },
  { key: "ulSpeed", label: "connections.components.fields.ulSpeed" },
  { key: "chains", label: "connections.components.fields.chains" },
  { key: "rule", label: "connections.components.fields.rule" },
  { key: "time", label: "connections.components.fields.time" },
];

const COLUMN_WIDTHS: Record<ColumnKey, string> = {
  host: "min-w-0 flex-1",
  download: "w-[76px] shrink-0",
  upload: "w-[76px] shrink-0",
  dlSpeed: "w-[84px] shrink-0",
  ulSpeed: "w-[84px] shrink-0",
  chains: "w-[100px] shrink-0",
  rule: "w-[100px] shrink-0",
  time: "w-[108px] shrink-0",
};

const VISIBILITY_KEY = "connection-table-visibility";

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function formatTime(start: string): string {
  const ms = Date.parse(start);
  if (!Number.isFinite(ms)) return start || "—";
  const date = new Date(ms);
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`;
}

function sortValue(row: ConnectionRow, field: ColumnKey): number | string {
  switch (field) {
    case "host":
      return row.host;
    case "download":
      return row.download;
    case "upload":
      return row.upload;
    case "dlSpeed":
      return row.downloadSpeed;
    case "ulSpeed":
      return row.uploadSpeed;
    case "chains":
      return row.chains;
    case "rule":
      return row.rule;
    case "time":
      return Date.parse(row.start) || 0;
  }
}

function compareRows(left: ConnectionRow, right: ConnectionRow, sort: SortState): number {
  const a = sortValue(left, sort.field);
  const b = sortValue(right, sort.field);
  const order =
    typeof a === "number" && typeof b === "number"
      ? a - b
      : String(a).localeCompare(String(b));
  return sort.desc ? -order : order;
}

function ConnectionCell(props: { column: () => ColumnDef; row: () => ConnectionRow }) {
  const column = () => props.column();
  const row = () => props.row();
  if (column().key === "host") {
    return (
      <View class={`${COLUMN_WIDTHS.host} gap-0.5`}>
        <Text class="text-sm font-medium text-card-foreground" style={{ numberOfLines: 1 }}>
          {row().host}
        </Text>
        <View class="flex-row items-center gap-1.5">
          <View class="shrink-0 rounded border border-foreground/20 px-1">
            <Text class="text-[10px] text-muted-foreground">
              {`${row().kind}(${row().network})`}
            </Text>
          </View>
          <If when={row().process}>
            <Text class="min-w-0 flex-1 text-xs text-muted-foreground" style={{ numberOfLines: 1 }}>
              {row().process}
            </Text>
          </If>
        </View>
      </View>
    );
  }
  const width = COLUMN_WIDTHS[column().key];
  return (
    <View class={width}>
      <If when={column().key === "download"} else={
        <If when={column().key === "upload"} else={
          <If when={column().key === "dlSpeed"} else={
            <If when={column().key === "ulSpeed"} else={
              <If when={column().key === "chains"} else={
                <If when={column().key === "rule"} else={
                  <Text class="text-xs text-muted-foreground" style={{ numberOfLines: 1 }}>
                    {formatTime(row().start)}
                  </Text>
                }>
                  <Text class="text-xs text-card-foreground" style={{ numberOfLines: 1 }}>
                    {row().rule || "—"}
                  </Text>
                </If>
              }>
                <Text class="text-xs text-muted-foreground" style={{ numberOfLines: 1 }}>
                  {row().chains || "—"}
                </Text>
              </If>
            }>
              <Text class="text-xs text-secondary" style={{ numberOfLines: 1 }}>
                {byteRate(row().uploadSpeed)}
              </Text>
            </If>
          }>
            <Text class="text-xs text-primary" style={{ numberOfLines: 1 }}>
              {byteRate(row().downloadSpeed)}
            </Text>
          </If>
        }>
          <Text class="text-xs text-secondary" style={{ numberOfLines: 1 }}>
            {`↑ ${bytes(row().upload)}`}
          </Text>
        </If>
      }>
        <Text class="text-xs text-primary" style={{ numberOfLines: 1 }}>
          {`↓ ${bytes(row().download)}`}
        </Text>
      </If>
    </View>
  );
}

function ColumnHeaderCell(props: {
  column: () => ColumnDef;
  sort: () => SortState | null;
  onSort: (field: ColumnKey) => void;
}) {
  const column = () => props.column();
  const active = () => props.sort()?.field === column().key;
  return (
    <Button
      testID={`connections-header-${column().key}`}
      accessibilityLabel={t(column().label)}
      onPress={() => props.onSort(column().key)}
      class={`${COLUMN_WIDTHS[column().key]} flex-row items-center gap-1 rounded px-1 py-0.5 hover:bg-foreground/4`}
    >
      <View class="min-w-0 flex-row items-center gap-1">
        <Text class="text-xs text-muted-foreground" style={{ numberOfLines: 1 }}>
          {t(column().label)}
        </Text>
        <If when={active()}>
          <Text class="text-[10px] text-primary">{props.sort()?.desc ? "▼" : "▲"}</Text>
        </If>
      </View>
    </Button>
  );
}

function ConnectionRowItem(props: {
  row: () => ConnectionRow;
  columns: () => ColumnDef[];
  busy: boolean;
  onOpen: (row: ConnectionRow) => void;
  onClose: (id: string) => void;
}) {
  const row = () => props.row();
  return (
    <View
      testID={`connection-${row().id}`}
      class="flex-row items-center gap-2 border-b border-border px-3 py-2"
      style={{ minHeight: 56 }}
    >
      <View
        testID={`connection-open-${row().id}`}
        class="min-w-0 flex-1 flex-row items-center gap-2 rounded px-1 hover:bg-foreground/4"
        onPress={() => props.onOpen(row())}
      >
        <Each of={props.columns()} key={(column) => column.key}>
          {(column) => <ConnectionCell column={column} row={row} />}
        </Each>
      </View>
      <IconButton
        testID={`connection-close-${row().id}`}
        size="small"
        icon={closeIcon}
        label={t("connections.components.actions.closeConnection")}
        disabled={props.busy}
        onPress={() => props.onClose(row().id)}
      />
    </View>
  );
}

function DetailRow(props: { label: string; value: string }) {
  return (
    <View class="flex-row items-start justify-between gap-3 border-b border-border py-1.5">
      <Text class="w-[96px] shrink-0 text-xs text-muted-foreground">{props.label}</Text>
      <Text class="min-w-0 flex-1 text-right text-xs text-card-foreground">{props.value || "—"}</Text>
    </View>
  );
}

export function ConnectionsPage() {
  const query = signal("");
  const failure = signal("");
  const busy = signal("");
  const status = signal(Native.coreStatus());
  const revision = signal(0);
  const paused = signal(false);
  const frozen = signal<ConnectionsSnapshot | null>(null);
  const sorting = signal<SortState | null>(null);
  const visibility = signal<Record<string, boolean>>({});
  const columnsOpen = signal(false);
  const detail = signal<ConnectionRow | null>(null);
  // `revision` redraws once the resolved accessor arrives; after that the
  // accessor itself tracks every frame.
  let live: Accessor<ConnectionsSnapshot> | null = null;
  const liveSnapshot = (): ConnectionsSnapshot => {
    revision();
    return live ? live() : EMPTY;
  };
  const snapshot = (): ConnectionsSnapshot => {
    revision();
    if (paused()) return frozen() ?? EMPTY;
    return live ? live() : EMPTY;
  };

  const restoreColumns = async () => {
    try {
      const raw = await Storage.getItem(VISIBILITY_KEY);
      if (!raw) return;
      const parsed = JSON.parse(raw) as Record<string, unknown>;
      if (!parsed || typeof parsed !== "object") return;
      const next: Record<string, boolean> = {};
      for (const column of COLUMNS) {
        if (parsed[column.key] === false) next[column.key] = false;
      }
      if (COLUMNS.some((column) => next[column.key] !== false)) visibility.set(next);
    } catch {
      // A damaged entry falls back to every column visible.
    }
  };
  void restoreColumns();

  const open = async () => {
    try {
      const value = (await Native.connections()) as unknown;
      live =
        typeof value === "function"
          ? (value as Accessor<ConnectionsSnapshot>)
          : () => value as ConnectionsSnapshot;
      revision.update((count) => count + 1);
      failure.set("");
    } catch (error) {
      failure.set(errorMessage(error));
    }
  };
  void open();

  const tick = setInterval(() => status.set(Native.coreStatus()), 1000);
  cleanup(() => clearInterval(tick));

  const running = () => status().mode !== "notRunning";
  const active = () => snapshot().active;
  const visibleColumns = () =>
    COLUMNS.filter((column) => visibility()[column.key] !== false);

  const visible = () => {
    const search = query().trim().toLowerCase();
    const rows = active().filter(
      (row) =>
        !search ||
        [row.host, row.rule, row.chains].some((field) =>
          field.toLowerCase().includes(search),
        ),
    );
    const order = sorting();
    if (!order) {
      return [...rows].sort(
        (a, b) => (Date.parse(b.start) || 0) - (Date.parse(a.start) || 0),
      );
    }
    return [...rows].sort((a, b) => compareRows(a, b, order));
  };

  const toggleSort = (field: ColumnKey) => {
    const current = sorting();
    if (!current || current.field !== field) {
      sorting.set({ field, desc: false });
    } else if (!current.desc) {
      sorting.set({ field, desc: true });
    } else {
      sorting.set(null);
    }
  };

  const toggleColumn = (key: ColumnKey, shown: boolean) => {
    const next = { ...visibility() };
    if (shown) delete next[key];
    else next[key] = false;
    if (COLUMNS.every((column) => next[column.key] === false)) return;
    visibility.set(next);
    void Storage.setItem(VISIBILITY_KEY, JSON.stringify(next));
  };

  const resetColumns = () => {
    visibility.set({});
    sorting.set(null);
    void Storage.setItem(VISIBILITY_KEY, "{}");
  };

  const togglePause = () => {
    if (paused()) {
      frozen.set(null);
      paused.set(false);
    } else {
      const current = liveSnapshot();
      frozen.set({
        uploadTotal: current.uploadTotal,
        downloadTotal: current.downloadTotal,
        active: current.active.map((row) => ({ ...row })),
      });
      paused.set(true);
    }
  };

  const closeOne = async (id: string): Promise<boolean> => {
    if (busy()) return false;
    busy.set(id);
    try {
      await Native.closeConnection(id);
      failure.set("");
      return true;
    } catch (error) {
      failure.set(errorMessage(error));
      return false;
    } finally {
      busy.set("");
    }
  };

  const closeFromDetail = async () => {
    const row = detail();
    if (!row) return;
    const closed = await closeOne(row.id);
    if (closed) detail.set(null);
  };

  const closeAll = async () => {
    if (busy()) return;
    busy.set("all");
    try {
      await Native.closeAllConnections();
      detail.set(null);
      failure.set("");
    } catch (error) {
      failure.set(errorMessage(error));
    } finally {
      busy.set("");
    }
  };

  const detailRow = () => detail() ?? EMPTY_ROW;

  return (
    <View testID="connections-page" class="flex-1 min-h-0">
      <PageHeader title={t("connections.page.title")}>
        <IconButton
          testID="connections-columns"
          icon={eyeIcon}
          label={t("connections.components.columnManager.title")}
          onPress={() => columnsOpen.set(true)}
        />
        <IconButton
          testID="connections-pause"
          icon={paused() ? playIcon : pauseIcon}
          label={paused() ? t("shared.actions.resume") : t("shared.actions.pause")}
          selected={paused()}
          onPress={togglePause}
        />
        <IconButton
          testID="connections-close-all"
          icon={clearIcon}
          label={t("shared.actions.closeAll")}
          disabled={busy() !== "" || !running() || active().length === 0}
          onPress={() => void closeAll()}
        />
      </PageHeader>

      <PageContent>
      <View class="flex-row items-center gap-2">
        <Input
          testID="connections-search"
          value={query()}
          onChange={({ value }) => query.set(value)}
          placeholder={t("shell.connections.search")}
          autoCorrect={false}
          class="h-8 flex-1 rounded-lg border border-foreground/23 bg-card px-2.5 text-sm text-card-foreground placeholder:text-muted-foreground focus:border-primary"
        />
        <If when={paused()}>
          <Chip label={t("shell.connections.paused")} tone="warning" soft />
        </If>
      </View>

      <View class="min-h-0 flex-1">
        <If when={failure() !== ""}>
          <ErrorState
            title={t("shared.feedback.errors.operationFailed")}
            message={failure()}
            onRetry={() => void open()}
          />
        </If>
        <If when={failure() === "" && !running()}>
          <View class="flex-1 justify-center">
            <Empty
              text={t("shell.connections.coreNotRunning")}
              hint={t("shell.connections.coreNotRunningHint")}
            />
          </View>
        </If>
        <If when={failure() === "" && running() && visible().length === 0}>
          <View class="flex-1 justify-center">
            <Empty
              text={
                query().trim()
                  ? t("shared.statuses.empty")
                  : t("shell.connections.empty")
              }
            />
          </View>
        </If>
        <If when={failure() === "" && running() && visible().length > 0}>
          <View class="min-h-0 flex-1">
            <View class="flex-row items-center gap-2 border-b border-border px-3 py-1.5">
              <Each of={visibleColumns()} key={(column) => column.key}>
                {(column) => (
                  <ColumnHeaderCell column={column} sort={sorting} onSort={toggleSort} />
                )}
              </Each>
              <View class="size-6 shrink-0" />
            </View>
            <List
              each={visible()}
              keyExtractor={(row) => row.id}
              estimatedItemSize={56}
              style={{ flex: 1 }}
            >
              {(row) => (
                <ConnectionRowItem
                  row={row}
                  columns={visibleColumns}
                  busy={busy() !== ""}
                  onOpen={(value) => detail.set(value)}
                  onClose={(id) => void closeOne(id)}
                />
              )}
            </List>
          </View>
        </If>
      </View>
      </PageContent>

      <Dialog
        testID="connections-columns-dialog"
        open={columnsOpen()}
        animation="fade"
        accessibilityLabel={t("connections.components.columnManager.title")}
        onOpenChange={(event) => {
          if (!event.open) columnsOpen.set(false);
        }}
        backdropClass="bg-black/40"
        class="m-auto w-[380px] gap-3 rounded-2xl bg-card p-5"
      >
        <Text class="text-lg font-medium text-card-foreground">
          {t("connections.components.columnManager.title")}
        </Text>
        <View class="gap-2">
          <Each of={COLUMNS} key={(column) => column.key}>
            {(column) => (
              <View class="flex-row items-center justify-between gap-3 border-b border-border pb-2">
                <Text class="text-sm text-card-foreground">{t(column().label)}</Text>
                <ToggleSwitch
                  testID={`connections-column-${column().key}`}
                  label={t(column().label)}
                  checked={visibility()[column().key] !== false}
                  disabled={
                    visibility()[column().key] !== false &&
                    visibleColumns().length <= 1
                  }
                  onChange={(checked) => toggleColumn(column().key, checked)}
                />
              </View>
            )}
          </Each>
        </View>
        <View class="flex-row justify-end gap-2">
          <Button
            testID="connections-columns-reset"
            onPress={resetColumns}
            class="h-8 flex-row items-center rounded-lg border border-border px-3 hover:bg-foreground/4 active:bg-foreground/8"
          >
            <Text class="text-sm text-card-foreground">{t("shared.actions.resetToDefault")}</Text>
          </Button>
          <Button
            testID="connections-columns-close"
            onPress={() => columnsOpen.set(false)}
            class="h-8 flex-row items-center rounded-lg border border-primary bg-primary px-3 hover:bg-primary/90 active:bg-primary/80"
          >
            <Text class="text-sm font-medium text-primary-foreground">
              {t("shared.actions.close")}
            </Text>
          </Button>
        </View>
      </Dialog>

      <Dialog
        testID="connection-detail-dialog"
        open={detail() !== null}
        animation="fade"
        accessibilityLabel={t("shell.connections.detailTitle")}
        onOpenChange={(event) => {
          if (!event.open) detail.set(null);
        }}
        backdropClass="bg-black/40"
        class="m-auto w-[460px] gap-3 rounded-2xl bg-card p-5"
      >
        <Text class="text-lg font-medium text-card-foreground">
          {t("shell.connections.detailTitle")}
        </Text>
        <DetailRow label={t("connections.components.fields.host")} value={detailRow().host} />
        <DetailRow
          label={t("connections.components.fields.type")}
          value={`${detailRow().kind}(${detailRow().network})`}
        />
        <DetailRow label={t("connections.components.fields.process")} value={detailRow().process} />
        <DetailRow label={t("connections.components.fields.source")} value={detailRow().source} />
        <DetailRow
          label={t("connections.components.fields.destination")}
          value={detailRow().destination}
        />
        <DetailRow label={t("connections.components.fields.rule")} value={detailRow().rule} />
        <DetailRow label={t("connections.components.fields.chains")} value={detailRow().chains} />
        <DetailRow
          label={t("shared.labels.uploaded")}
          value={`${bytes(detailRow().upload)} · ${byteRate(detailRow().uploadSpeed)}`}
        />
        <DetailRow
          label={t("shared.labels.downloaded")}
          value={`${bytes(detailRow().download)} · ${byteRate(detailRow().downloadSpeed)}`}
        />
        <DetailRow label={t("connections.components.fields.time")} value={formatTime(detailRow().start)} />
        <View class="flex-row justify-end gap-2">
          <Button
            testID="connection-detail-cancel"
            onPress={() => detail.set(null)}
            class="h-8 flex-row items-center rounded-lg border border-border px-3 hover:bg-foreground/4 active:bg-foreground/8"
          >
            <Text class="text-sm text-card-foreground">{t("shared.actions.close")}</Text>
          </Button>
          <Button
            testID="connection-detail-close-connection"
            disabled={busy() !== ""}
            onPress={() => void closeFromDetail()}
            class="h-8 flex-row items-center rounded-lg border border-destructive bg-destructive px-3 hover:bg-destructive/90 active:bg-destructive/80 disabled:opacity-50"
          >
            <Text class="text-sm font-medium text-destructive-foreground">
              {t("connections.components.actions.closeConnection")}
            </Text>
          </Button>
        </View>
      </Dialog>
    </View>
  );
}
