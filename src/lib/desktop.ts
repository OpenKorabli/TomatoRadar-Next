import { getVersion } from '@tauri-apps/api/app';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';

/** Payload of one native ordinary-close request. */
export interface ClosePromptPayload {
  trayAvailable: boolean;
}

/**
 * True only inside the Tauri webview, where the window API and the native
 * drag-region handler exist. A plain browser preview stays inert.
 */
export function inDesktopRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

/** Minimizes the main window. Failures in a browser preview are ignored. */
export async function minimizeWindow(): Promise<void> {
  try {
    await getCurrentWindow().minimize();
  } catch {
    // The window API is unavailable outside the desktop runtime.
  }
}

/** Toggles maximize and reports the resulting state, or null if unavailable. */
export async function toggleMaximizeWindow(): Promise<boolean | null> {
  try {
    const current = getCurrentWindow();
    await current.toggleMaximize();
    return await current.isMaximized();
  } catch {
    return null;
  }
}

/** Reads the current maximized state, or null if unavailable. */
export async function isWindowMaximized(): Promise<boolean | null> {
  try {
    return await getCurrentWindow().isMaximized();
  } catch {
    return null;
  }
}

/** Closes the main window. Failures in a browser preview are ignored. */
export async function closeWindow(): Promise<void> {
  try {
    await getCurrentWindow().close();
  } catch {
    // The window API is unavailable outside the desktop runtime.
  }
}

/** Starts a window drag from a preview click. */
export async function startWindowDrag(): Promise<void> {
  try {
    await getCurrentWindow().startDragging();
  } catch {
    // The window API is unavailable outside the desktop runtime.
  }
}

/** Applies the localized window title. Failures are ignored. */
export async function setWindowTitle(title: string): Promise<void> {
  try {
    await getCurrentWindow().setTitle(title);
  } catch {
    // The window API is unavailable outside the desktop runtime.
  }
}

/** Reads the build version from the Tauri bundle without inventing a value. */
export async function applicationVersion(): Promise<string | null> {
  try {
    const version = await getVersion();
    return typeof version === 'string' && version.length > 0 ? version : null;
  } catch {
    return null;
  }
}

/**
 * Subscribes to one native event and returns its teardown.
 *
 * Outside the desktop runtime, or when Tauri rejects the registration, the
 * returned function is a harmless no-op so browser previews keep working.
 */
export async function listenDesktop<T>(
  event: string,
  handler: (payload: T) => void,
): Promise<() => void> {
  try {
    return await listen<T>(event, (message) => handler(message.payload));
  } catch {
    return () => {};
  }
}
