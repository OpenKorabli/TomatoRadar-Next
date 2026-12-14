import type { Client, Region } from './api';
import { t, type Locale, type MessageKey } from './i18n';
import { shipClassKey } from './stats';

const DEFAULT_LOCALE: Locale = 'zh-CN';

const formatters = new Map<string, Intl.NumberFormat>();

function numberFormatter(locale: Locale, digits: number): Intl.NumberFormat {
  const key = `${locale}:${digits}`;
  const cached = formatters.get(key);
  if (cached) {
    return cached;
  }
  const formatter = new Intl.NumberFormat(locale, {
    minimumFractionDigits: digits,
    maximumFractionDigits: digits,
  });
  formatters.set(key, formatter);
  return formatter;
}

const percentFormatters = new Map<string, Intl.NumberFormat>();

function percentFormatter(locale: Locale, digits: number): Intl.NumberFormat {
  const key = `${locale}:${digits}`;
  const cached = percentFormatters.get(key);
  if (cached) {
    return cached;
  }
  const formatter = new Intl.NumberFormat(locale, {
    style: 'percent',
    minimumFractionDigits: digits,
    maximumFractionDigits: digits,
  });
  percentFormatters.set(key, formatter);
  return formatter;
}

export function formatNumber(
  value: number | null | undefined,
  locale: Locale = DEFAULT_LOCALE,
): string {
  if (typeof value !== 'number' || !Number.isFinite(value)) {
    return '—';
  }
  return numberFormatter(locale, 0).format(value);
}

/** Localized one-decimal win rate, for example `54.3%` or `54,3 %`. */
export function formatRate(
  value: number | null | undefined,
  locale: Locale = DEFAULT_LOCALE,
): string {
  if (typeof value !== 'number' || !Number.isFinite(value)) {
    return '—';
  }
  return percentFormatter(locale, 1).format(value / 100);
}

/** Localized integer percentage used by chart axes. */
export function formatPercent(
  value: number | null | undefined,
  locale: Locale = DEFAULT_LOCALE,
  digits = 0,
): string {
  if (typeof value !== 'number' || !Number.isFinite(value)) {
    return '—';
  }
  return percentFormatter(locale, digits).format(value / 100);
}

export function formatDamage(
  value: number | null | undefined,
  locale: Locale = DEFAULT_LOCALE,
): string {
  if (typeof value !== 'number' || !Number.isFinite(value)) {
    return '—';
  }
  return numberFormatter(locale, 0).format(Math.round(value));
}

export function formatClock(
  value: Date | null,
  locale: Locale = DEFAULT_LOCALE,
): string {
  if (!value) {
    return '—';
  }
  return value.toLocaleTimeString(locale, {
    hour12: false,
    hour: '2-digit',
    minute: '2-digit',
    second: '2-digit',
  });
}

export function clientLabel(client: Client): string {
  return client === 'wargaming' ? 'World of Warships' : 'Мир кораблей';
}

export function clientBadge(client: Client): string {
  return client === 'wargaming' ? 'WoWs' : 'MK';
}

const REGION_KEYS: Record<Region, MessageKey> = {
  asia: 'region.asia',
  eu: 'region.eu',
  na: 'region.na',
  ru: 'region.ru',
};

export function regionLabel(
  region: Region,
  locale: Locale = DEFAULT_LOCALE,
): string {
  return t(locale, REGION_KEYS[region]);
}

export function regionHost(region: Region): string {
  switch (region) {
    case 'asia':
      return 'vortex.worldofwarships.asia';
    case 'eu':
      return 'vortex.worldofwarships.eu';
    case 'na':
      return 'vortex.worldofwarships.com';
    case 'ru':
      return 'vortex.korabli.su';
  }
}

/** Roman numerals for tiers 1..10; tier 11 is drawn as a star. */
const ROMAN_TIERS = [
  'I',
  'II',
  'III',
  'IV',
  'V',
  'VI',
  'VII',
  'VIII',
  'IX',
  'X',
] as const;

/**
 * Compact tier marker used by lists and charts.
 *
 * Only a real tier in 1..11 produces a numeral. Missing, fractional and
 * out-of-range values return `null` so no placeholder tier is invented.
 */
export function tierNumeral(
  tier: number | null | undefined,
): string | null {
  if (typeof tier !== 'number' || !Number.isInteger(tier)) {
    return null;
  }
  if (tier < 1 || tier > 11) {
    return null;
  }
  return tier === 11 ? '★' : ROMAN_TIERS[tier - 1];
}

const MAP_KEYS: Record<string, MessageKey> = {
  naval_defense: 'map.naval_defense',
  northeast_passage: 'map.northeast_passage',
  ne_passage: 'map.ne_passage',
  north: 'map.north',
  south: 'map.south',
  islands: 'map.islands',
  archipelago: 'map.archipelago',
  atlantic: 'map.atlantic',
  neighbors: 'map.neighbors',
  ocean: 'map.ocean',
  ring: 'map.ring',
  shards: 'map.shards',
  tears_of_the_desert: 'map.tears_of_the_desert',
  land_of_fire: 'map.land_of_fire',
  crash_zone: 'map.crash_zone',
  fault_line: 'map.fault_line',
  hotspot: 'map.hotspot',
  mountain_range: 'map.mountain_range',
  new_dawn: 'map.new_dawn',
  shatter: 'map.shatter',
  solomon_islands: 'map.solomon_islands',
  strait: 'map.strait',
  trap: 'map.trap',
  two_brothers: 'map.two_brothers',
  warriors_path: 'map.warriors_path',
  sleeping_giant: 'map.sleeping_giant',
  ice_islands: 'map.ice_islands',
  faroe: 'map.faroe',
  haven: 'map.haven',
  greece: 'map.greece',
  polar: 'map.polar',
  rifts: 'map.rifts',
  bay: 'map.bay',
};

function normalizeName(raw: string): string {
  const base = raw.split(/[\\/]/).pop() ?? raw;
  return base
    .replace(/\.[^.]+$/, '')
    .toLowerCase()
    .replace(/^[a-z]{0,3}\d+[_\-\s]+/, '')
    .replace(/^\d+[_\-\s]+/, '')
    .replace(/[^a-z0-9]+/g, '_')
    .replace(/^_+|_+$/g, '');
}

function tidyRaw(raw: string): string {
  const base = raw.split(/[\\/]/).pop() ?? raw;
  return (
    base
      .replace(/\.[^.]+$/, '')
      .replace(/^[a-z]{0,3}\d+[_\-\s]+/i, '')
      .replace(/^\d+[_\-\s]+/, '')
      .replace(/[_\-\s]+/g, ' ')
      .trim() || base
  );
}

/**
 * Map display name. Known ids use the active dictionary. Unknown ids keep a
 * tidied version of the source identifier instead of inventing a translation.
 */
export function mapTitle(
  raw: string | null | undefined,
  locale: Locale = DEFAULT_LOCALE,
): string {
  if (!raw) {
    return t(locale, 'map.unknown');
  }
  const key = normalizeName(raw);
  const messageKey = MAP_KEYS[key];
  return messageKey ? t(locale, messageKey) : tidyRaw(raw);
}

const MODE_KEYS: Record<string, MessageKey> = {
  random: 'mode.random',
  randombattle: 'mode.random',
  pvp: 'mode.pvp',
  standard: 'mode.pvp',
  classic: 'mode.pvp',
  battle: 'mode.pvp',
  ranked: 'mode.ranked',
  cooperative: 'mode.cooperative',
  coop: 'mode.cooperative',
  pve: 'mode.pve',
  clan: 'mode.clan',
  brawl: 'mode.brawl',
  event: 'mode.event',
};

export function modeLabel(
  raw: string | null | undefined,
  locale: Locale = DEFAULT_LOCALE,
): string {
  if (!raw) {
    return t(locale, 'mode.unknown');
  }
  const key = raw.toLowerCase().replace(/[^a-z0-9]+/g, '');
  const messageKey = MODE_KEYS[key];
  return messageKey ? t(locale, messageKey) : tidyRaw(raw);
}

/** Extracts the clock time from a replay timestamp when it has one. */
export function timeLabel(raw: string | null | undefined): string {
  if (!raw) {
    return '';
  }
  const match = raw.match(/(\d{1,2}:\d{2})(?::\d{2})?/);
  return match ? match[1] : tidyRaw(raw);
}

/** Last path segment, used for the monitored directory tile. */
export function directoryName(path: string | null | undefined): string {
  if (!path) {
    return '';
  }
  const parts = path.split(/[\\/]/).filter((part) => part.length > 0);
  return parts[parts.length - 1] ?? path;
}

/**
 * Middle-truncates a long folder path for the monitor tile.
 *
 * The root and the final folder stay visible while the middle is replaced by
 * an ellipsis. Short paths are returned unchanged so the full path still fits
 * without a marker.
 */
export function truncatePath(path: string, head = 24, tail = 20): string {
  const characters = Array.from(path);
  if (characters.length <= head + tail + 1) {
    return path;
  }
  return `${characters.slice(0, head).join('')}…${characters.slice(-tail).join('')}`;
}

/** Localized ship class for a catalog value or a raw class name. */
export function shipClassLabel(
  locale: Locale,
  className: string | null | undefined,
): string {
  const key = shipClassKey(className);
  if (key === null) {
    return t(locale, 'shipClass.unknown');
  }
  return t(locale, `shipClass.${key}` as MessageKey);
}

/** Localized tier label with a Roman numeral, or an unknown marker. */
export function tierLabel(
  locale: Locale,
  tier: number | null | undefined,
): string {
  const numeral = tierNumeral(tier);
  return numeral === null
    ? t(locale, 'chart.tierUnknown')
    : t(locale, 'chart.tierLabel', { tier: numeral });
}
