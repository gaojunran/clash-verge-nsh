// TUN advanced fields (`docs/tun.md`): immutable defaults, parsing of the
// stored `config.yaml` tun section, and the whitelisted `patchClashConfig`
// payload with the same validation bounds as the Rust store.

export type TunStack = "system" | "gvisor" | "mixed";

export type TunAdvancedValues = {
  stack: TunStack;
  device: string;
  autoRoute: boolean;
  autoDetectInterface: boolean;
  dnsHijack: string;
  strictRoute: boolean;
  mtu: string;
};

export type TunAdvancedProblem = "device" | "dnsHijack" | "mtu";

export const DEFAULT_TUN_ADVANCED: TunAdvancedValues = {
  stack: "system",
  device: "Mihomo",
  autoRoute: true,
  autoDetectInterface: true,
  dnsHijack: "any:53",
  strictRoute: false,
  mtu: "1500",
};

function tunMapping(clash: Record<string, unknown>): Record<string, unknown> {
  const tun = clash.tun;
  return tun && typeof tun === "object" && !Array.isArray(tun)
    ? (tun as Record<string, unknown>)
    : {};
}

function parseStack(value: unknown): TunStack {
  return value === "system" || value === "gvisor" || value === "mixed" ? value : "system";
}

export function parseTunAdvanced(clash: Record<string, unknown>): TunAdvancedValues {
  const tun = tunMapping(clash);
  const hijack = Array.isArray(tun["dns-hijack"])
    ? tun["dns-hijack"].filter((item): item is string => typeof item === "string").join(",")
    : "";
  return {
    stack: parseStack(tun.stack),
    device:
      typeof tun.device === "string" && tun.device.trim() !== ""
        ? tun.device
        : DEFAULT_TUN_ADVANCED.device,
    autoRoute:
      typeof tun["auto-route"] === "boolean"
        ? tun["auto-route"]
        : DEFAULT_TUN_ADVANCED.autoRoute,
    autoDetectInterface:
      typeof tun["auto-detect-interface"] === "boolean"
        ? tun["auto-detect-interface"]
        : DEFAULT_TUN_ADVANCED.autoDetectInterface,
    dnsHijack:
      Array.isArray(tun["dns-hijack"]) ? hijack : DEFAULT_TUN_ADVANCED.dnsHijack,
    strictRoute:
      typeof tun["strict-route"] === "boolean"
        ? tun["strict-route"]
        : DEFAULT_TUN_ADVANCED.strictRoute,
    mtu:
      typeof tun.mtu === "number" && Number.isFinite(tun.mtu)
        ? String(tun.mtu)
        : DEFAULT_TUN_ADVANCED.mtu,
  };
}

export function buildTunAdvancedPatch(values: TunAdvancedValues): {
  patch: Record<string, unknown> | null;
  problem: TunAdvancedProblem | null;
} {
  const device = values.device.trim();
  if (
    device === "" ||
    new TextEncoder().encode(device).length > 15 ||
    [...device].some((char) => /\s/.test(char) || char.charCodeAt(0) < 0x20 || char.charCodeAt(0) === 0x7f)
  ) {
    return { patch: null, problem: "device" };
  }
  const items = values.dnsHijack
    .split(",")
    .map((item) => item.trim())
    .filter((item) => item !== "");
  if (
    items.some((item) =>
      [...item].some((char) => /\s/.test(char) || char.charCodeAt(0) < 0x20 || char.charCodeAt(0) === 0x7f),
    )
  ) {
    return { patch: null, problem: "dnsHijack" };
  }
  const mtuText = values.mtu.trim();
  const mtu = Number(mtuText);
  if (!/^\d+$/.test(mtuText) || !Number.isInteger(mtu) || mtu < 576 || mtu > 65535) {
    return { patch: null, problem: "mtu" };
  }
  return {
    patch: {
      tun: {
        stack: values.stack,
        device,
        "auto-route": values.autoRoute,
        "auto-detect-interface": values.autoDetectInterface,
        "dns-hijack": items,
        "strict-route": values.strictRoute,
        mtu,
      },
    },
    problem: null,
  };
}
