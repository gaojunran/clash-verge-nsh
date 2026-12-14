// The connections page (docs/p3-plan.md §3): every live connection the core
// pushes once a second as a compact table — host (with inbound type and
// process), rule, chains, upload/download totals with rates, and start time.
// The stream and the per-connection rates live in Rust (`api/streams.rs`); this
// page only draws the snapshot, filters it and sends the two DELETE calls.
import { cleanup, List, signal, Text, View } from "nsh";
import { Input } from "nsh/base";
import { t } from "nsh/i18n";
import { Native } from "clash-verge-native";
import clearIcon from "../../assets/icons/ui/clear.svg";
import closeIcon from "../../assets/icons/ui/close.svg";
import { Empty } from "../components/Empty";
import { ErrorState } from "../components/ErrorState";
import { IconButton } from "../components/IconButton";
import { PageHeader } from "../components/PageHeader";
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

const EMPTY: ConnectionsSnapshot = { uploadTotal: 0, downloadTotal: 0, active: [] };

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

function ConnectionRowItem(props: {
  row: () => ConnectionRow;
  busy: boolean;
  onClose: (id: string) => void;
}) {
  const row = () => props.row();
  return (
    <View
      testID={`connection-${row().id}`}
      class="flex-row items-center gap-2 border-b border-border px-3 py-2"
      style={{ minHeight: 56 }}
    >
      <View class="min-w-0 flex-1 gap-0.5">
        <Text
          class="text-sm font-medium text-card-foreground"
          style={{ numberOfLines: 1 }}
        >
          {row().host}
        </Text>
        <View class="flex-row items-center gap-1.5">
          <View class="shrink-0 rounded border border-foreground/20 px-1">
            <Text class="text-[10px] text-muted-foreground">
              {`${row().kind}(${row().network})`}
            </Text>
          </View>
          <If when={row().process}>
            <Text
              class="min-w-0 flex-1 text-xs text-muted-foreground"
              style={{ numberOfLines: 1 }}
            >
              {row().process}
            </Text>
          </If>
        </View>
      </View>

      <View class="w-[140px] shrink-0">
        <Text class="text-xs text-card-foreground" style={{ numberOfLines: 1 }}>
          {row().rule || "—"}
        </Text>
      </View>
      <View class="w-[140px] shrink-0">
        <Text class="text-xs text-muted-foreground" style={{ numberOfLines: 1 }}>
          {row().chains || "—"}
        </Text>
      </View>
      <View class="w-[148px] shrink-0 gap-0.5">
        <Text class="text-xs text-secondary" style={{ numberOfLines: 1 }}>
          {`↑ ${bytes(row().upload)} · ${byteRate(row().uploadSpeed)}`}
        </Text>
        <Text class="text-xs text-primary" style={{ numberOfLines: 1 }}>
          {`↓ ${bytes(row().download)} · ${byteRate(row().downloadSpeed)}`}
        </Text>
      </View>
      <View class="w-[100px] shrink-0">
        <Text class="text-xs text-muted-foreground" style={{ numberOfLines: 1 }}>
          {formatTime(row().start)}
        </Text>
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

function ColumnHeader() {
  return (
    <View class="flex-row items-center gap-2 border-b border-border px-3 py-1.5">
      <Text class="min-w-0 flex-1 text-xs text-muted-foreground" style={{ numberOfLines: 1 }}>
        {t("connections.components.fields.host")}
      </Text>
      <Text class="w-[140px] shrink-0 text-xs text-muted-foreground" style={{ numberOfLines: 1 }}>
        {t("connections.components.fields.rule")}
      </Text>
      <Text class="w-[140px] shrink-0 text-xs text-muted-foreground" style={{ numberOfLines: 1 }}>
        {t("connections.components.fields.chains")}
      </Text>
      <Text class="w-[148px] shrink-0 text-xs text-muted-foreground" style={{ numberOfLines: 1 }}>
        {t("shell.connections.traffic")}
      </Text>
      <Text class="w-[100px] shrink-0 text-xs text-muted-foreground" style={{ numberOfLines: 1 }}>
        {t("connections.components.fields.time")}
      </Text>
      <View class="size-6 shrink-0" />
    </View>
  );
}

export function ConnectionsPage() {
  const query = signal("");
  const failure = signal("");
  const busy = signal("");
  const status = signal(Native.coreStatus());
  const revision = signal(0);
  // `revision` redraws once the resolved accessor arrives; after that the
  // accessor itself tracks every frame.
  let live: Accessor<ConnectionsSnapshot> | null = null;
  const snapshot = (): ConnectionsSnapshot => {
    revision();
    return live ? live() : EMPTY;
  };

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
  const visible = () => {
    const search = query().trim().toLowerCase();
    const rows = active().filter(
      (row) =>
        !search ||
        [row.host, row.rule, row.chains].some((field) =>
          field.toLowerCase().includes(search),
        ),
    );
    return [...rows].sort(
      (a, b) => (Date.parse(b.start) || 0) - (Date.parse(a.start) || 0),
    );
  };

  const closeOne = async (id: string) => {
    if (busy()) return;
    busy.set(id);
    try {
      await Native.closeConnection(id);
      failure.set("");
    } catch (error) {
      failure.set(errorMessage(error));
    } finally {
      busy.set("");
    }
  };

  const closeAll = async () => {
    if (busy()) return;
    busy.set("all");
    try {
      await Native.closeAllConnections();
      failure.set("");
    } catch (error) {
      failure.set(errorMessage(error));
    } finally {
      busy.set("");
    }
  };

  return (
    <View testID="connections-page" class="flex-1 bg-background">
      <PageHeader title={t("connections.page.title")}>
        <IconButton
          testID="connections-close-all"
          icon={clearIcon}
          label={t("shared.actions.closeAll")}
          disabled={busy() !== "" || !running() || active().length === 0}
          onPress={() => void closeAll()}
        />
      </PageHeader>

      <View class="px-2.5 pb-2 pt-2.5">
        <Input
          testID="connections-search"
          value={query()}
          onChange={({ value }) => query.set(value)}
          placeholder={t("shell.connections.search")}
          autoCorrect={false}
          class="h-8 rounded-lg border border-foreground/23 bg-card px-2.5 text-sm text-card-foreground placeholder:text-muted-foreground focus:border-primary"
        />
      </View>

      <View class="flex-1 px-2.5 pb-2.5">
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
          <View class="flex-1">
            <ColumnHeader />
            <List
              each={visible()}
              keyExtractor={(row) => row.id}
              estimatedItemSize={56}
              style={{ flex: 1 }}
            >
              {(row) => (
                <ConnectionRowItem
                  row={row}
                  busy={busy() !== ""}
                  onClose={(id) => void closeOne(id)}
                />
              )}
            </List>
          </View>
        </If>
      </View>
    </View>
  );
}
