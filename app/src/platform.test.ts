import { expect, test } from "nsh/test";
import { controlChrome, platform, platformTokens, shellChrome, themeForPlatform } from "./platform";
import {
  MOTION_HOVER_MS,
  MOTION_INTERACTIVE_CLASS,
  MOTION_PAGE_MS,
  MOTION_POPOVER_CLASS,
  MOTION_POPOVER_MS,
  MOTION_PRESS_MS,
  MOTION_SLIDE_CLASS,
} from "./motion";

test("platform maps the NSH OS names to the four design platforms", () => {
  expect(platform("macos")).toBe("macos");
  expect(platform("windows")).toBe("windows");
  expect(platform("linux")).toBe("linux");
  expect(platform("ios")).toBe("other");
  expect(platform("android")).toBe("other");
  expect(platform("web")).toBe("other");
  expect(platform(undefined)).toBe(platform());
});

test("platform tokens follow the plan's table", () => {
  expect(platformTokens.macos.titlebarHeight).toBe(40);
  expect(platformTokens.windows.titlebarHeight).toBe(40);
  expect(platformTokens.linux.titlebarHeight).toBe(46);
  expect(platformTokens.macos.sidebarWidth).toBe(208);
  expect(platformTokens.windows.sidebarWidth).toBe(212);
  expect(platformTokens.linux.sidebarWidth).toBe(208);
  expect(platformTokens.macos.rowHeight).toBe(30);
  expect(platformTokens.windows.rowHeight).toBe(32);
  expect(platformTokens.linux.rowHeight).toBe(36);
  expect(platformTokens.macos.radiusControl).toBe(6);
  expect(platformTokens.windows.radiusControl).toBe(4);
  expect(platformTokens.linux.radiusSurface).toBe(12);
});

test("the merged theme overrides numeric and font tokens while keeping the colors", () => {
  const mac = themeForPlatform("macos");
  expect(mac.cssVars.theme?.["titlebar-height"]).toBe("40px");
  expect(mac.cssVars.theme?.["radius-control"]).toBe("6px");
  expect(themeForPlatform("windows").cssVars.theme?.["radius-control"]).toBe("4px");
  expect(themeForPlatform("linux").cssVars.theme?.["sidebar-width"]).toBe("208px");
  expect(mac.cssVars.theme?.["font-sans"]).toBe("system-ui, sans-serif");
  expect(mac.cssVars.theme?.["text-body"]).toBe("13px");
  expect(mac.cssVars.theme?.["text-caption"]).toBe("11px");
  expect(themeForPlatform("linux").cssVars.theme?.["text-body"]).toBe("14px");
  expect(themeForPlatform("linux").cssVars.theme?.["text-caption"]).toBe("12px");
  expect(mac.cssVars.dark?.background).toBe("#111214");
  expect(mac.cssVars.light?.primary).toBe("#0759BD");
  expect(mac.cssVars.dark?.primary).toBe("#54A0FF");
  expect(mac.cssVars.light?.["sidebar-accent"]).toBeUndefined();
  expect(mac.cssVars.light?.["sidebar-primary"]).toBeUndefined();
  expect(themeForPlatform("other").cssVars.theme?.["titlebar-height"]).toBe("46px");
});

test("motion tokens carry one easing curve and zero every transition under reduced motion", () => {
  expect(MOTION_HOVER_MS).toBe(120);
  expect(MOTION_PRESS_MS).toBe(80);
  expect(MOTION_PAGE_MS).toBe(160);
  expect(MOTION_POPOVER_MS).toBe(160);
  for (const cls of [MOTION_INTERACTIVE_CLASS, MOTION_SLIDE_CLASS, MOTION_POPOVER_CLASS]) {
    expect(cls).toContain("ease-[cubic-bezier(0.2,0,0,1)]");
    expect(cls).toContain("motion-reduce:transition-none");
  }
  expect(MOTION_INTERACTIVE_CLASS).toContain("duration-[120ms]");
  expect(MOTION_INTERACTIVE_CLASS).toContain("active:duration-[80ms]");
  expect(MOTION_POPOVER_CLASS).toContain("duration-[160ms]");
  expect(MOTION_SLIDE_CLASS).toContain("duration-[160ms]");
});

test("control chrome carries platform heights, shadows and every control state", () => {
  const mac = controlChrome("macos");
  const win = controlChrome("windows");
  const linux = controlChrome("linux");
  expect(mac.toggleTrackClass).toContain("h-(--control-height)");
  expect(mac.toggleTrackClass).toContain("w-[46px]");
  expect(win.toggleTrackClass).toContain("w-[53px]");
  expect(linux.toggleTrackClass).toContain("w-[56px]");
  expect(linux.toggleTrackClass).toContain("checked:bg-primary");
  expect(linux.toggleTrackClass).toContain("hover:bg-foreground/30");
  expect(linux.toggleTrackClass).toContain("active:bg-foreground/35");
  expect(linux.toggleTrackClass).toContain("focus-visible:ring-2");
  expect(linux.toggleTrackClass).toContain("disabled:opacity-45");
  expect(linux.toggleTrackClass).toContain("motion-reduce:transition-none");
  expect(mac.toggleThumbClass).toContain("checked:translate-x-[18px]");
  expect(win.toggleThumbClass).toContain("checked:translate-x-[21px]");
  expect(linux.toggleThumbClass).toContain("checked:translate-x-[22px]");
  expect(mac.popoverShadow).not.toBe(win.popoverShadow);
  expect(win.popoverShadow).not.toBe(linux.popoverShadow);
  expect(linux.popoverShadowClass).toContain("shadow-[");
  expect(mac.badgeRadius).toBe(4);
  expect(win.badgeRadius).toBe(2);
  expect(linux.badgeRadius).toBe(4);
  expect(mac.badgeRadiusClass).toBe("rounded-[4px]");
  expect(win.badgeRadiusClass).toBe("rounded-[2px]");
  expect(linux.toggleThumbClass).toContain("bg-switch-thumb");
  expect(linux.toggleThumbClass).not.toContain("bg-white");
  expect(linux.toggleTrackClass).toContain("duration-[120ms]");
  expect(linux.toggleTrackClass).toContain("active:duration-[80ms]");
});

test("shell chrome uses a material only on macOS and Windows", () => {
  expect(shellChrome("macos").backdrop).toBe("sidebar");
  expect(shellChrome("windows").backdrop).toBe("window");
  expect(shellChrome("linux").backdrop).toBeUndefined();
  expect(shellChrome("other").backdrop).toBeUndefined();
  expect(shellChrome("linux").titleBar.height).toBe(46);
});
