import { expect, test } from "nsh/test";
import { platform, platformTokens, shellChrome, themeForPlatform } from "./platform";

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
  expect(mac.cssVars.dark?.background).toBe("#111214");
  expect(themeForPlatform("other").cssVars.theme?.["titlebar-height"]).toBe("46px");
});

test("shell chrome uses a material only on macOS and Windows", () => {
  expect(shellChrome("macos").backdrop).toBe("sidebar");
  expect(shellChrome("windows").backdrop).toBe("window");
  expect(shellChrome("linux").backdrop).toBeUndefined();
  expect(shellChrome("other").backdrop).toBeUndefined();
  expect(shellChrome("linux").titleBar.height).toBe(46);
});
