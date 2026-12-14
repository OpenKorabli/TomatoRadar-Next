import type { UpdateCheck } from './api';
import type { MessageKey } from './i18n';

/** Visual state of the native update channel. */
export type UpdatePhase =
  | 'idle'
  | 'unconfigured'
  | 'current'
  | 'available';

export interface UpdateErrorInfo {
  kind: 'check' | 'install';
  code: string;
}

export interface UpdateView {
  phase: UpdatePhase;
  version: string | null;
  notes: string | null;
  checking: boolean;
  installing: boolean;
  error: UpdateErrorInfo | null;
}

export const INITIAL_UPDATE_VIEW: UpdateView = {
  phase: 'idle',
  version: null,
  notes: null,
  checking: false,
  installing: false,
  error: null,
};

/**
 * Validates the narrow update check response before the interface shows it.
 *
 * An available offer must carry a version. Anything malformed is treated as a
 * failure rather than as an up-to-date result.
 */
export function normalizeUpdateCheck(value: unknown): UpdateCheck | null {
  if (typeof value !== 'object' || value === null) {
    return null;
  }
  const record = value as Record<string, unknown>;
  const status = record.status;
  if (
    status !== 'unconfigured' &&
    status !== 'current' &&
    status !== 'available'
  ) {
    return null;
  }
  const version =
    typeof record.version === 'string' && record.version.trim().length > 0
      ? record.version.trim()
      : null;
  if (status === 'available' && version === null) {
    return null;
  }
  const notes =
    status === 'available' &&
    typeof record.notes === 'string' &&
    record.notes.trim().length > 0
      ? record.notes
      : null;
  return { status, version, notes };
}

const UPDATE_ERROR_KEYS: Record<string, MessageKey> = {
  UPDATE_UNCONFIGURED: 'update.error.unconfigured',
  UPDATE_BUSY: 'update.error.busy',
  UPDATE_STALE: 'update.error.stale',
  UPDATE_CHECK_FAILED: 'update.error.check',
  UPDATE_INSTALL_FAILED: 'update.error.install',
};

/** Localizes one of the stable native update error codes. */
export function updateErrorKey(
  error: unknown,
  kind: 'check' | 'install' = 'check',
): MessageKey {
  const code =
    typeof error === 'string'
      ? error
      : error instanceof Error
        ? error.message
        : '';
  return (
    UPDATE_ERROR_KEYS[code] ??
    (kind === 'install' ? 'update.error.install' : 'update.error.check')
  );
}

export function canCheckUpdate(view: UpdateView): boolean {
  return !view.checking && !view.installing;
}

export function canInstallUpdate(view: UpdateView): boolean {
  return (
    view.phase === 'available' &&
    !view.checking &&
    !view.installing &&
    view.version !== null
  );
}
