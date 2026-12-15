import type { ShipInfo } from './api';
import type { Locale } from './i18n';

/**
 * Per-ship localization with the fallback rules the catalog data follows.
 *
 * The catalog stores the Simplified Chinese name in `name` for compatibility
 * with older records. `names` adds the interface locales when the source has
 * them. Missing or blank values fall through to the documented chain and the
 * legacy name stays the last resort.
 */
const PRIMARY_FALLBACKS: Readonly<Record<Locale, readonly string[]>> = {
  'zh-CN': ['zh-CN'],
  'zh-TW': ['zh-TW', 'zh-CN'],
  en: ['en'],
  ja: ['ja', 'en'],
  de: ['de', 'en'],
  // Spanish clients always use the English ship names. The Spanish catalog
  // field is intentionally ignored even when it is present. Russian uses its
  // own names and falls back to English only when they are missing.
  es: ['en'],
  ru: ['ru', 'en'],
};

function cleanName(value: unknown): string | null {
  if (typeof value !== 'string') {
    return null;
  }
  const trimmed = value.trim();
  return trimmed.length > 0 ? trimmed : null;
}

function namesOf(ship: ShipInfo): Record<string, unknown> | null {
  const names: unknown = ship.names;
  return names !== null && typeof names === 'object'
    ? (names as Record<string, unknown>)
    : null;
}

/**
 * Chooses a ship name for the active interface locale.
 *
 * Returns `null` when the catalog has neither a localized nor a legacy name,
 * which lets the caller show a raw ship id instead of inventing one.
 */
export function shipNameFor(
  ship: ShipInfo | null | undefined,
  locale: Locale = 'zh-CN',
): string | null {
  if (!ship) {
    return null;
  }
  const names = namesOf(ship);
  if (names !== null) {
    for (const key of PRIMARY_FALLBACKS[locale] ?? PRIMARY_FALLBACKS['zh-CN']) {
      const value = cleanName(names[key]);
      if (value !== null) {
        return value;
      }
    }
  }
  const legacy = cleanName(ship.name);
  if (legacy !== null) {
    return legacy;
  }
  if (names !== null) {
    for (const value of Object.values(names)) {
      const available = cleanName(value);
      if (available !== null) {
        return available;
      }
    }
  }
  return null;
}

/**
 * Returns a copy of the catalog entry whose `name` is resolved for the active
 * locale. Row rendering can consume the localized `ShipInfo.name` directly
 * while the original catalog entry keeps its legacy Chinese default.
 */
export function localizedShip(
  ship: ShipInfo | null | undefined,
  locale: Locale = 'zh-CN',
): ShipInfo | null {
  if (!ship) {
    return null;
  }
  const name = shipNameFor(ship, locale);
  return name === null ? ship : { ...ship, name };
}
