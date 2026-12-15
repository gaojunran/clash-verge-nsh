// Development-only showcase for the control layer (`docs/native-design-plan.md`
// §5.3 B2): every control family and state on one page, opened by setting
// `start_page: /__controls` in verge.yaml. It is not linked from the sidebar.
import { type JSX, signal, Text, View } from "nsh";
import { Checkbox } from "nsh/base";
import clearIcon from "../../assets/icons/ui/clear.svg";
import playIcon from "../../assets/icons/ui/play.svg";
import retry from "../../assets/icons/ui/retry.svg";
import { Button } from "../components/Button";
import { Chip } from "../components/Chip";
import { Dialog } from "../components/Dialog";
import { FieldSelect } from "../components/FieldSelect";
import { Icon } from "../components/Icon";
import { IconButton } from "../components/IconButton";
import { Input } from "../components/Input";
import { PageContent } from "../components/PageContent";
import { PageHeader } from "../components/PageHeader";
import { SegmentedControl } from "../components/SegmentedControl";
import { ToggleSwitch } from "../components/ToggleSwitch";
import { TypeBadge } from "../components/TypeBadge";
import { controlChrome } from "../platform";

function Section(props: { title: string; children: JSX.Element; class?: string }) {
  return (
    <View class={`min-w-0 flex-1 gap-2.5 rounded-(--radius-control) border border-separator bg-card p-3 ${props.class ?? ""}`}>
      <Text class="text-(length:--text-caption) font-semibold uppercase tracking-wider text-muted-foreground">
        {props.title}
      </Text>
      {props.children}
    </View>
  );
}

function StateLabel(props: { label: string; children: JSX.Element }) {
  return (
    <View class="items-center gap-1">
      {props.children}
      <Text class="text-(length:--text-caption) text-muted-foreground">{props.label}</Text>
    </View>
  );
}

export function ControlsPage() {
  const chrome = controlChrome();
  const toggleA = signal(true);
  const toggleB = signal(false);
  const segment = signal("rule");
  const field = signal("rule");
  const name = signal("Clash Verge");
  const check = signal(true);
  const dialogOpen = signal(false);

  return (
    <View testID="controls-page" class="flex-1 min-h-0">
      <PageHeader title="Controls (dev)" />
      <PageContent>
        <View class="flex-row gap-2.5">
          <Section title="Buttons">
            <View class="flex-row flex-wrap items-center gap-2">
              <StateLabel label="primary">
                <Button testID="controls-btn-primary" variant="primary" label="Primary" onPress={() => {}} />
              </StateLabel>
              <StateLabel label="secondary">
                <Button testID="controls-btn-secondary" variant="secondary" label="Secondary" onPress={() => {}} />
              </StateLabel>
              <StateLabel label="ghost">
                <Button testID="controls-btn-ghost" variant="ghost" label="Ghost" onPress={() => {}} />
              </StateLabel>
              <StateLabel label="danger">
                <Button testID="controls-btn-danger" variant="danger" label="Delete" onPress={() => {}} />
              </StateLabel>
              <StateLabel label="disabled">
                <Button testID="controls-btn-disabled" variant="primary" label="Disabled" disabled onPress={() => {}} />
              </StateLabel>
            </View>
            <View class="flex-row flex-wrap items-center gap-2">
              <StateLabel label="icon">
                <IconButton testID="controls-icon-play" icon={playIcon} label="Play" onPress={() => {}} />
              </StateLabel>
              <StateLabel label="icon selected">
                <IconButton testID="controls-icon-selected" icon={retry} label="Retry" selected onPress={() => {}} />
              </StateLabel>
              <StateLabel label="icon disabled">
                <IconButton testID="controls-icon-disabled" icon={clearIcon} label="Clear" disabled onPress={() => {}} />
              </StateLabel>
              <StateLabel label="icon small">
                <IconButton testID="controls-icon-small" icon={playIcon} label="Play small" size="small" onPress={() => {}} />
              </StateLabel>
            </View>
          </Section>

          <Section title="Input & select">
            <View class="flex-row items-center gap-2">
              <Text class="w-[64px] text-xs text-muted-foreground">Input</Text>
              <Input
                testID="controls-input"
                value={name()}
                onChange={({ value }) => name.set(value)}
                accessibilityLabel="Sample input"
                class="flex-1"
              />
            </View>
            <View class="flex-row items-center gap-2">
              <Text class="w-[64px] text-xs text-muted-foreground">Disabled</Text>
              <Input
                testID="controls-input-disabled"
                value="Read only"
                disabled
                accessibilityLabel="Disabled input"
                class="flex-1"
              />
            </View>
            <FieldSelect
              testID="controls-select"
              label="Mode"
              items={[
                { value: "rule", title: "Rule" },
                { value: "global", title: "Global" },
                { value: "direct", title: "Direct" },
              ]}
              value={field()}
              display={field() === "rule" ? "Rule" : field() === "global" ? "Global" : "Direct"}
              onChange={field.set}
            />
            <FieldSelect
              testID="controls-select-disabled"
              label="Disabled"
              items={[{ value: "rule", title: "Rule" }]}
              value="rule"
              display="Rule"
              disabled
              onChange={() => {}}
            />
          </Section>
        </View>

        <View class="flex-row gap-2.5">
          <Section title="Toggles, segmented & checkbox">
            <View class="flex-row flex-wrap items-center gap-3">
              <StateLabel label="off">
                <ToggleSwitch testID="controls-toggle-off" label="Off" checked={toggleB()} onChange={toggleB.set} />
              </StateLabel>
              <StateLabel label="checked">
                <ToggleSwitch testID="controls-toggle-on" label="On" checked={toggleA()} onChange={toggleA.set} />
              </StateLabel>
              <StateLabel label="disabled off">
                <ToggleSwitch testID="controls-toggle-disabled-off" label="Disabled off" checked={false} disabled onChange={() => {}} />
              </StateLabel>
              <StateLabel label="disabled checked">
                <ToggleSwitch testID="controls-toggle-disabled-on" label="Disabled on" checked disabled onChange={() => {}} />
              </StateLabel>
            </View>
            <SegmentedControl
              testID="controls-segmented"
              items={[
                { value: "rule", label: "Rule", icon: retry, testID: "controls-seg-rule" },
                { value: "global", label: "Global", icon: playIcon, testID: "controls-seg-global" },
                { value: "direct", label: "Direct", testID: "controls-seg-direct" },
              ]}
              value={segment()}
              onChange={segment.set}
            />
            <View class="flex-row flex-wrap items-center gap-3">
              <StateLabel label="checked">
                <Checkbox
                  testID="controls-checkbox-on"
                  checked={check()}
                  onChange={({ checked }) => check.set(checked)}
                  indicatorClass={`group size-[18px] shrink-0 items-center justify-center ${chrome.badgeRadiusClass} border border-input bg-surface checked:border-primary checked:bg-primary`}
                  indicator={<Text class="hidden text-(length:--text-caption) font-semibold text-primary-foreground group-checked:flex">✓</Text>}
                />
              </StateLabel>
              <StateLabel label="unchecked">
                <Checkbox
                  testID="controls-checkbox-off"
                  checked={false}
                  onChange={() => {}}
                  indicatorClass={`group size-[18px] shrink-0 items-center justify-center ${chrome.badgeRadiusClass} border border-input bg-surface`}
                  indicator={<Text class="hidden text-(length:--text-caption) font-semibold text-primary-foreground group-checked:flex">✓</Text>}
                />
              </StateLabel>
              <StateLabel label="disabled">
                <Checkbox
                  testID="controls-checkbox-disabled"
                  checked={false}
                  disabled
                  onChange={() => {}}
                  indicatorClass={`group size-[18px] shrink-0 items-center justify-center ${chrome.badgeRadiusClass} border border-input bg-surface opacity-45`}
                  indicator={<Text class="hidden" />}
                />
              </StateLabel>
            </View>
          </Section>

          <Section title="Chips, badges & dialog">
            <View class="flex-row flex-wrap items-center gap-1.5">
              <Chip label="Neutral" />
              <Chip label="Accent" tone="primary" />
              <Chip label="Success" tone="success" />
              <Chip label="Warning" tone="warning" />
              <Chip label="Error" tone="error" />
              <Chip label="Outlined" outlined />
            </View>
            <View class="flex-row flex-wrap items-center gap-1.5">
              <TypeBadge label="Shadowsocks" />
              <TypeBadge label="Vmess" />
              <TypeBadge label="Selector" />
              <Chip label="42 ms" tone="success" />
              <Chip label="248 ms" tone="warning" />
              <Chip label="Timeout" tone="error" />
            </View>
            <View class="flex-row items-center gap-2">
              <Button
                testID="controls-dialog-open"
                variant="secondary"
                label="Open dialog"
                onPress={() => dialogOpen.set(true)}
              />
              <Text class="text-xs text-muted-foreground">Surface, header, body and actions.</Text>
            </View>
          </Section>
        </View>
      </PageContent>

      <Dialog
        testID="controls-dialog"
        open={dialogOpen()}
        title="Sample dialog"
        subtitle="Unified header, body and actions"
        widthClass="w-[420px]"
        onOpenChange={(event) => {
          if (!event.open) dialogOpen.set(false);
        }}
        footer={
          <View class="flex-row items-center gap-2">
            <Button
              testID="controls-dialog-cancel"
              variant="secondary"
              label="Cancel"
              onPress={() => dialogOpen.set(false)}
            />
            <Button
              testID="controls-dialog-confirm"
              variant="primary"
              label="Confirm"
              onPress={() => dialogOpen.set(false)}
            />
          </View>
        }
      >
        <Input
          testID="controls-dialog-input"
          value={name()}
          onChange={({ value }) => name.set(value)}
          accessibilityLabel="Dialog name"
        />
        <View class="flex-row items-center gap-2">
          <Chip label="Primary" tone="primary" />
          <Chip label="Success" tone="success" />
          <Icon src={playIcon} size={16} class="tint-primary" />
        </View>
      </Dialog>
    </View>
  );
}
