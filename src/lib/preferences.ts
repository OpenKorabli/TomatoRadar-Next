/**
 * Frontend validation for the configurable fade thresholds.
 *
 * The values are stored as positive integers. Reading an older or manually
 * edited file keeps a sane default instead of resizing the whole scale, and the
 * settings inputs only persist values that pass the same checks.
 */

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
