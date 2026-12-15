import type { Client } from './api';
import type { Locale } from './i18n';

/** Transfer family that owns a progress bar. */
export type TransferKind = 'gameText' | 'catalog' | 'appUpdate';

/** Lifecycle of one scoped transfer. */
export type TransferState = 'running' | 'completed' | 'failed';

/**
 * One progress event sent from Rust through a Tauri channel.
 *
 * `received` and `total` are byte counts from real streamed chunks and
 * `Content-Length` (or the updater callback). `total` is `null` for opaque or
 * unknown-size transfers, which the interface shows as an indeterminate bar.
 */
export interface TransferProgress {
  scope: string;
  kind: TransferKind;
  client?: Client;
  language?: Locale;
  received: number;
  total: number | null;
  state: TransferState;
}

export type ProgressListener = (progress: TransferProgress) => void;

const CLIENTS: readonly Client[] = ['wargaming', 'lesta'];
const LOCALES: readonly Locale[] = [
  'zh-CN',
  'zh-TW',
  'en',
  'ru',
  'de',
  'ja',
  'es',
];
const KINDS: readonly TransferKind[] = ['gameText', 'catalog', 'appUpdate'];
const STATES: readonly TransferState[] = ['running', 'completed', 'failed'];

function nonNegativeNumber(value: unknown): number | null {
  return typeof value === 'number' && Number.isFinite(value) && value >= 0
    ? value
    : null;
}

/**
 * Validates a channel message before it can affect the interface.
 *
 * Malformed events are dropped instead of being shown as fake progress.
 */
export function normalizeTransferProgress(value: unknown): TransferProgress | null {
  if (typeof value !== 'object' || value === null) {
    return null;
  }
  const record = value as Record<string, unknown>;
  const scope =
    typeof record.scope === 'string' && record.scope.trim().length > 0
      ? record.scope
      : '';
  if (!scope || scope.length > 200) {
    return null;
  }
  const kind = record.kind as TransferKind;
  if (!KINDS.includes(kind)) {
    return null;
  }
  const state = record.state as TransferState;
  if (!STATES.includes(state)) {
    return null;
  }
  const received = nonNegativeNumber(record.received);
  if (received === null) {
    return null;
  }
  const total =
    record.total === null || record.total === undefined
      ? null
      : nonNegativeNumber(record.total);
  if (record.total !== null && record.total !== undefined && total === null) {
    return null;
  }
  const client = record.client as Client | undefined;
  if (client !== undefined && !CLIENTS.includes(client)) {
    return null;
  }
  const language = record.language as Locale | undefined;
  if (language !== undefined && !LOCALES.includes(language)) {
    return null;
  }
  return {
    scope,
    kind,
    ...(client !== undefined ? { client } : {}),
    ...(language !== undefined ? { language } : {}),
    received,
    total,
    state,
  };
}

/**
 * Whole-number percentage for a known total, or `null` when the total is
 * unknown and the bar must stay indeterminate.
 */
export function transferPercent(
  progress: TransferProgress | null | undefined,
): number | null {
  if (
    !progress ||
    progress.total === null ||
    !Number.isFinite(progress.total) ||
    progress.total <= 0
  ) {
    return null;
  }
  const ratio = progress.received / progress.total;
  if (!Number.isFinite(ratio)) {
    return null;
  }
  return Math.min(100, Math.max(0, Math.floor(ratio * 100)));
}

/**
 * Applies one event to a progress map keyed by scope. Terminal events remove
 * the bar so completion, failure and closed operations never leave one stuck.
 */
export function applyTransferProgress(
  current: Readonly<Record<string, TransferProgress>>,
  event: TransferProgress,
): Record<string, TransferProgress> {
  if (event.state === 'running') {
    return { ...current, [event.scope]: event };
  }
  if (!(event.scope in current)) {
    return current as Record<string, TransferProgress>;
  }
  const next = { ...current };
  delete next[event.scope];
  return next;
}

/** Removes one scope when an operation ends without a terminal event. */
export function clearTransferScope(
  current: Readonly<Record<string, TransferProgress>>,
  scope: string,
): Record<string, TransferProgress> {
  if (!(scope in current)) {
    return current as Record<string, TransferProgress>;
  }
  const next = { ...current };
  delete next[scope];
  return next;
}
