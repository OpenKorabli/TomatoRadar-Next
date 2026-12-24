/**
 * Frontend validation for the configurable fade thresholds.
 *
 * The values are stored as positive integers. Reading an older or manually
 * edited file keeps a sane default instead of resizing the whole scale, and the
 * settings inputs only persist values that pass the same checks.
 */

import type { CloseBehavior } from './api';

export const STABLE_MIN = 1;
export const STABLE_MAX = 1_000_000;

export const DEFAULT_ACCOUNT_STABLE = 2000;
export const DEFAULT_SHIP_STABLE = 60;

/** Returns a positive integer, or `fallback` for anything else. */
export function normalizeStableBattles(
  value: unknown,
  fallback: number,
): number {
  if (typeof value === 'number' && Number.isInteger(value)) {
    return value >= STABLE_MIN && value <= STABLE_MAX ? value : fallback;
  }
  if (typeof value === 'string' && /^\d{1,7}$/.test(value.trim())) {
    const parsed = Number.parseInt(value.trim(), 10);
    return parsed >= STABLE_MIN && parsed <= STABLE_MAX ? parsed : fallback;
  }
  return fallback;
}

/** Whether a candidate can be persisted as a fade threshold. */
export function isValidStableBattles(value: unknown): value is number {
  return (
    typeof value === 'number' &&
    Number.isInteger(value) &&
    value >= STABLE_MIN &&
    value <= STABLE_MAX
  );
}

/**
 * Normalizes the optional automatic update-check preference.
 *
 * Older preference payloads without the field keep the default on. An explicit
 * saved `false` is preserved, and a damaged value never loses other settings.
 */
export function normalizeAutoCheckPreference(value: unknown): boolean {
  return value !== false;
}

/**
 * Normalizes the optional automatic ship-name-list update preference.
 *
 * New installs and older files without the field update the ship name lists at
 * startup. An explicit saved `false` stays off, and a damaged value never
 * starts a network request.
 */
export function normalizeCatalogUpdatesPreference(value: unknown): boolean {
  return value === undefined ? true : value === true;
}

/**
 * Normalizes whether the saved WoWs region was chosen explicitly.
 *
 * Older files have no such marker. They keep the safe default of not treating
 * the initial fallback region as a confirmed choice.
 */
export function normalizeRegionSelectedPreference(value: unknown): boolean {
  return value === true;
}

/**
 * Normalizes the game-MO ship-name preference.
 *
 * The default is on so real MO ship names (imported, local, or downloaded)
 * take priority over the ship catalog. Only an explicit boolean `false`
 * disables it.
 */
export function normalizePreferGameShipNamesPreference(value: unknown): boolean {
  return value !== false;
}

/**
 * Normalizes the optional automatic game text update preference.
 *
 * New installs and older files without the field check installed downloaded
 * copies once a day. An explicit saved `false` stays off, and a damaged value
 * never starts a download.
 */
export function normalizeGameTextAutoUpdatePreference(value: unknown): boolean {
  return value === undefined ? true : value === true;
}

/**
 * Normalizes the optional permanent dismissal of the download suggestion.
 *
 * Only an explicit saved `true` suppresses the suggestion; missing and
 * damaged values keep asking after a directory selection while the language
 * has no local or managed text.
 */
export function normalizeGameTextPromptDismissedPreference(
  value: unknown,
): boolean {
  return value === true;
}

/**
 * Normalizes the persisted main-window close behavior.
 *
 * Missing, older and damaged values ask on every close, which keeps the
 * default safe and never hides a window without the user's explicit choice.
 */
export function normalizeCloseBehaviorPreference(
  value: unknown,
): CloseBehavior {
  return value === 'tray' || value === 'exit' ? value : 'ask';
}

export const STATS_RETRY_MIN = 0;
export const STATS_RETRY_MAX = 10;
export const DEFAULT_STATS_RETRY_COUNT = 2;

/** Returns a retry count in `0..=10`, or `fallback` for anything else. */
export function normalizeStatsRetryCount(
  value: unknown,
  fallback = DEFAULT_STATS_RETRY_COUNT,
): number {
  if (typeof value === 'number' && Number.isInteger(value)) {
    return value >= STATS_RETRY_MIN && value <= STATS_RETRY_MAX
      ? value
      : fallback;
  }
  if (typeof value === 'string' && /^\d{1,2}$/.test(value.trim())) {
    const parsed = Number.parseInt(value.trim(), 10);
    return parsed >= STATS_RETRY_MIN && parsed <= STATS_RETRY_MAX
      ? parsed
      : fallback;
  }
  return fallback;
}

/** Whether a candidate can be persisted as the automatic stats retry count. */
export function isValidStatsRetryCount(value: unknown): value is number {
  return (
    typeof value === 'number' &&
    Number.isInteger(value) &&
    value >= STATS_RETRY_MIN &&
    value <= STATS_RETRY_MAX
  );
}

export const LAN_SHARE_PORT_MIN = 1024;
export const LAN_SHARE_PORT_MAX = 65535;
export const DEFAULT_LAN_SHARE_PORT = 18642;

/** Normalizes the persisted LAN share flag; missing or damaged stays off. */
export function normalizeLanShareEnabled(value: unknown): boolean {
  return value === true;
}

/** Returns a TCP port in `1024..=65535`, or `fallback` for anything else. */
export function normalizeLanSharePort(
  value: unknown,
  fallback = DEFAULT_LAN_SHARE_PORT,
): number {
  if (typeof value === 'number' && Number.isInteger(value)) {
    return value >= LAN_SHARE_PORT_MIN && value <= LAN_SHARE_PORT_MAX
      ? value
      : fallback;
  }
  if (typeof value === 'string' && /^\d{4,5}$/.test(value.trim())) {
    const parsed = Number.parseInt(value.trim(), 10);
    return parsed >= LAN_SHARE_PORT_MIN && parsed <= LAN_SHARE_PORT_MAX
      ? parsed
      : fallback;
  }
  return fallback;
}

/** Whether a candidate can be persisted as a LAN share TCP port. */
export function isValidLanSharePort(value: unknown): value is number {
  return (
    typeof value === 'number' &&
    Number.isInteger(value) &&
    value >= LAN_SHARE_PORT_MIN &&
    value <= LAN_SHARE_PORT_MAX
  );
}

/** Normalizes the persisted LAN share access token (`6..=32` ASCII alphanumeric). */
export function normalizeLanShareToken(value: unknown): string | null {
  if (typeof value !== 'string') {
    return null;
  }
  const trimmed = value.trim();
  return /^[A-Za-z0-9]{6,32}$/.test(trimmed) ? trimmed : null;
}
