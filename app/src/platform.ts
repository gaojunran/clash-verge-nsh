// Platform tokens and shell chrome: one neutral design with platform numeric
// tokens, window materials and title bar heights (`docs/native-design-plan.md`).
import { platform as platformInfo, type Theme } from "nsh";
import type { Backdrop, TitleBarOptions } from "nsh/desktop";
import baseTheme from "../../theme.json";

export type PlatformName = "macos" | "windows" | "linux" | "other";

/** The normalized platform for an OS name (`platform.os`). */
export function platform(os: string | null | undefined = platformInfo.os): PlatformName {
  switch (os) {
    case "macos":
      return "macos";
    case "windows":
      return "windows";
    case "linux":
      return "linux";
    default:
      return "other";
  }
}

/** The platform this process runs on, resolved once at startup. */
export const platformName: PlatformName = platform();

export interface PlatformTokens {
  radiusControl: number;
  radiusSurface: number;
  controlHeight: number;
  rowHeight: number;
  pagePadding: number;
  groupGap: number;
  titlebarHeight: number;
  sidebarWidth: number;
  collapsedSidebarWidth: number;
  logoSize: number;
  wordmarkWidth: number;
  fontSans: string;
}

/** The platform token values (points for lengths); `other` follows Linux. */
export const platformTokens: Record<PlatformName, PlatformTokens> = {
  macos: {
    radiusControl: 6,
    radiusSurface: 10,
    controlHeight: 28,
    rowHeight: 30,
    pagePadding: 20,
    groupGap: 12,
    titlebarHeight: 40,
    sidebarWidth: 208,
    collapsedSidebarWidth: 120,
    logoSize: 24,
    wordmarkWidth: 72,
    fontSans: "system-ui, sans-serif",
  },
  windows: {
    radiusControl: 4,
    radiusSurface: 8,
    controlHeight: 32,
    rowHeight: 32,
    pagePadding: 24,
    groupGap: 12,
    titlebarHeight: 40,
    sidebarWidth: 212,
    collapsedSidebarWidth: 72,
    logoSize: 28,
    wordmarkWidth: 100,
    fontSans: "system-ui, sans-serif",
  },
  linux: {
    radiusControl: 6,
    radiusSurface: 12,
    controlHeight: 34,
    rowHeight: 36,
    pagePadding: 18,
    groupGap: 12,
    titlebarHeight: 46,
    sidebarWidth: 208,
    collapsedSidebarWidth: 72,
    logoSize: 32,
    wordmarkWidth: 112,
    fontSans: '"Cantarell", "Noto Sans", system-ui, sans-serif',
  },
  other: {
    radiusControl: 6,
    radiusSurface: 12,
    controlHeight: 34,
    rowHeight: 36,
    pagePadding: 18,
    groupGap: 12,
    titlebarHeight: 46,
    sidebarWidth: 208,
    collapsedSidebarWidth: 72,
    logoSize: 32,
    wordmarkWidth: 112,
    fontSans: '"Cantarell", "Noto Sans", system-ui, sans-serif',
  },
};

/** The theme file with the platform's numeric and font tokens merged in. */
export function themeForPlatform(name: PlatformName = platformName): Theme {
  const tokens = platformTokens[name];
  return {
    cssVars: {
      ...baseTheme.cssVars,
      theme: {
        ...baseTheme.cssVars.theme,
        "font-sans": tokens.fontSans,
        "radius-control": `${tokens.radiusControl}px`,
        "radius-surface": `${tokens.radiusSurface}px`,
        "control-height": `${tokens.controlHeight}px`,
        "row-height": `${tokens.rowHeight}px`,
        "page-padding": `${tokens.pagePadding}px`,
        "group-gap": `${tokens.groupGap}px`,
        "titlebar-height": `${tokens.titlebarHeight}px`,
        "sidebar-width": `${tokens.sidebarWidth}px`,
      },
    },
  };
}

export interface ShellChrome {
  titleBar: TitleBarOptions;
  backdrop?: Backdrop;
  rootClass: string;
  sidebarClass: string;
  sidebarTitlebarClass: string;
  contentTitlebarClass: string;
  pageClass: string;
}

/** Window material, full-height shell and title bar classes per platform. */
export function shellChrome(name: PlatformName = platformName): ShellChrome {
  const tokens = platformTokens[name];
  const titleBar: TitleBarOptions = { style: "hidden", height: tokens.titlebarHeight };
  switch (name) {
    case "macos":
      return {
        titleBar,
        backdrop: "sidebar",
        rootClass: "bg-transparent",
        sidebarClass: "bg-transparent",
        sidebarTitlebarClass: "bg-transparent",
        contentTitlebarClass: "bg-transparent",
        pageClass: "bg-background",
      };
    case "windows":
      return {
        titleBar,
        backdrop: "window",
        rootClass: "bg-transparent",
        sidebarClass: "bg-sidebar/70",
        sidebarTitlebarClass: "bg-transparent",
        contentTitlebarClass: "bg-transparent",
        pageClass: "bg-background/90",
      };
    default:
      return {
        titleBar,
        rootClass: "bg-background",
        sidebarClass: "bg-sidebar",
        sidebarTitlebarClass: "bg-sidebar",
        contentTitlebarClass: "bg-background",
        pageClass: "bg-background",
      };
  }
}
