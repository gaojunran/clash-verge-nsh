// The current-proxy card as upstream draws it (`current-proxy-card.tsx:1004-1252`):
// the node in use on an inset panel with its capabilities and its delay, and the
// group and node it comes from as two outlined selects.
//
// Upstream's group select lists the groups the rules reach and follows a group into
// the groups it picks; here it lists the groups the config declares, in its order,
// and the node select lists the chosen group's members.
import { signal, Text, View } from "nsh";
import { t } from "nsh/i18n";
import delayTest from "../../assets/icons/ui/delay-test.svg";
import signal0 from "../../assets/icons/ui/signal-0.svg";
import signal1 from "../../assets/icons/ui/signal-1.svg";
import signal2 from "../../assets/icons/ui/signal-2.svg";
import signal3 from "../../assets/icons/ui/signal-3.svg";
import signal4 from "../../assets/icons/ui/signal-4.svg";
import signalOff from "../../assets/icons/ui/signal-off.svg";
import { Card } from "../components/Card";
import { Chip } from "../components/Chip";
import { FieldSelect } from "../components/FieldSelect";
import { IconButton } from "../components/IconButton";
import { delayOf, delayTone, formatDelay, latencyKey, nowOf, type ProxyGroup, type ProxyView } from "../proxy-view";

/** The header's signal bars and their color (`getSignalIcon`, `current-proxy-card.tsx:177-231`). */
function signalOf(delay: number) {
  if (delay < 0) return { icon: signal0, tone: "neutral" } as const;
  if (delay > 1e5 || delay === 0 || delay >= 10000) return { icon: signalOff, tone: "error" } as const;
  if (delay >= 500) return { icon: signal1, tone: "error" } as const;
  if (delay >= 300) return { icon: signal2, tone: "warning" } as const;
  if (delay >= 200) return { icon: signal3, tone: "info" } as const;
  return { icon: signal4, tone: "success" } as const;
}

const CAPABILITIES = ["udp", "tfo", "xudp", "mptcp", "smux"] as const;

export function CurrentProxyCard(props: {
  view: ProxyView | null;
  mode: string;
  busy: boolean;
  onSelect: (group: string, node: string) => void;
  onMeasure: (group: ProxyGroup) => void;
}) {
  // The group the user picked in the first select; the config's first one until then.
  const picked = signal<string | null>(null);

  const groups = () => (props.view?.groups ?? []).filter((group) => !group.hidden);
  const group = () => {
    if (!props.view || props.mode === "direct") return null;
    if (props.mode === "global") return props.view.global;
    return groups().find((candidate) => candidate.name === picked()) ?? groups()[0] ?? null;
  };
  const node = () => {
    const owner = group();
    return props.view && owner ? nowOf(props.view, owner) : null;
  };
  const delay = () => delayOf(node() ?? undefined);
  const memberDelay = (name: string) => {
    const member = group()?.members.find((candidate) => candidate.name === name);
    return member?.kind === "node" ? delayOf(props.view?.records[member.recordId]) : -1;
  };
  const bars = () => signalOf(delay());
  const status = () =>
    node() ? `${t(latencyKey(delay()))}: ${formatDelay(delay())}` : t("home.components.currentProxy.status.noProxyNode");

  return (
    <Card
      testID="current-proxy"
      title={t("home.components.currentProxy.title")}
      icon={node() ? bars().icon : signal0}
      iconTone={node() ? bars().tone : "neutral"}
      iconLabel={status()}
      action={
        <IconButton
          testID="delay"
          icon={delayTest}
          label={t("home.components.currentProxy.actions.refreshDelay")}
          disabled={props.busy || props.mode === "direct" || !group()?.members.length}
          onPress={() => {
            const owner = group();
            if (owner) props.onMeasure(owner);
          }}
        />
      }
    >
      <If
        when={node() !== null || group() !== null}
        else={
          <View class="items-center py-8">
            <Text class="text-base text-muted-foreground">{t("home.components.currentProxy.labels.noActiveNode")}</Text>
          </View>
        }
      >
        <View class="mb-4 flex-row items-center rounded-lg border border-primary/10 bg-primary/5 p-2">
          <View class="min-w-0 flex-1 gap-0.5">
            <Text class="text-base font-medium text-card-foreground" style={{ numberOfLines: 1 }}>
              {node()?.name ?? t("home.components.currentProxy.labels.noActiveNode")}
            </Text>
            <View class="flex-row flex-wrap items-center gap-1">
              <If when={node()}>
                <Text class="mr-1 text-xs text-muted-foreground">{node()?.type ?? ""}</Text>
              </If>
              <If when={props.mode === "global"}>
                <Chip label={t("home.components.currentProxy.labels.globalMode")} tone="primary" />
              </If>
              {CAPABILITIES.map((capability) => (
                <If when={node()?.[capability]}>
                  <Chip label={capability.toUpperCase()} outlined />
                </If>
              ))}
            </View>
          </View>
          <If when={node()}>
            <View class="ml-2">
              <Chip label={formatDelay(delay())} tone={delayTone(delay())} />
            </View>
          </If>
        </View>

        <View class="gap-3">
          <FieldSelect
            testID="current-group"
            label={t("home.components.currentProxy.labels.group")}
            items={groups().map((candidate) => ({ value: candidate.name, title: candidate.name }))}
            value={group()?.name ?? null}
            display={group()?.name ?? "—"}
            disabled={props.mode !== "rule"}
            onChange={(name) => picked.set(name)}
          />
          <FieldSelect
            testID="current-node"
            label={t("home.components.currentProxy.labels.proxy")}
            items={(group()?.members ?? []).map((member) => ({
              value: member.name,
              title: member.name,
              disabled: member.kind === "unresolved",
            }))}
            value={group()?.now ?? null}
            display={group()?.now ?? t("home.components.currentProxy.labels.noActiveNode")}
            disabled={props.busy || group() === null}
            renderItem={(entry) => (
              <View class="flex-row items-center gap-2">
                <Text class="flex-1 text-base text-popover-foreground" style={{ numberOfLines: 1 }}>
                  {entry.title}
                </Text>
                <Chip label={formatDelay(memberDelay(entry.value))} tone={delayTone(memberDelay(entry.value))} />
              </View>
            )}
            onChange={(name) => {
              const owner = group();
              if (owner) props.onSelect(owner.name, name);
            }}
          />
        </View>
      </If>
    </Card>
  );
}
