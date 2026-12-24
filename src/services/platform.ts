import { invoke } from "@tauri-apps/api/core";

export type PlatformKind = "desktop" | "web";

export type PlatformCapabilities = {
  platform: PlatformKind;
  localDatabase: boolean;
  managedLocalModel: boolean;
  nativeFileSystem: boolean;
  nativeDesktopAutomation: boolean;
  browserScreenCapture: boolean;
};

declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown;
  }
}

export function getPlatformKind(): PlatformKind {
  return typeof window !== "undefined" && window.__TAURI_INTERNALS__
    ? "desktop"
    : "web";
}

export function getPlatformCapabilities(): PlatformCapabilities {
  const platform = getPlatformKind();
  return {
    platform,
    localDatabase: platform === "desktop",
    managedLocalModel: false,
    nativeFileSystem: platform === "desktop",
    nativeDesktopAutomation: false,
    browserScreenCapture:
      typeof navigator !== "undefined" &&
      typeof navigator.mediaDevices?.getDisplayMedia === "function",
  };
}

/**
 * Typed boundary for native commands.
 * Web builds must use web-safe services instead of invoking Tauri IPC.
 */
export async function desktopInvoke<T>(
  command: string,
  args?: Record<string, unknown>,
): Promise<T> {
  if (getPlatformKind() !== "desktop") {
    throw new Error(
      "This capability is available in the VoicePilot Windows desktop app, not in the browser version.",
    );
  }
  return invoke<T>(command, args);
}
