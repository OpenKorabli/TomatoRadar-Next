import type {
  Client,
  Player,
  Region,
  Roster,
  ShipInfo,
  Stats,
} from './api';
import { t, type Locale, type MessageKey } from './i18n';
import {
  winRateTone,
  type GradeTheme,
  type GradeTone,
} from './grade';
import { isBotPlayer, isSelf, lookupKey } from './match';
import { shipNameFor } from './ship-names';

/**
 * Which statistics set the roster and the chart are currently showing.
 *
 * `account` uses the whole-account PvP totals; `ship` uses the same player's
 * totals in the ship they are sailing in this battle. The pivot swaps both the
 * table columns and every chart series so they never disagree.
 */
export type MetricSet = 'account' | 'ship';

export type SortKey =
  | 'default'
  | 'player'
  | 'ship'
  | 'battles'
  | 'winRate'
  | 'avgDamage';

export interface SortState {
  key: SortKey;
  direction: 'asc' | 'desc';
}

/** First direction used when a column becomes the active sort. */
export function sortInitialDirection(key: SortKey): 'asc' | 'desc' {
  return key === 'player' || key === 'ship' ? 'asc' : 'desc';
}

/**
 * Advances a column through its three-click cycle.
 *
 * A new column starts with its own initial direction. Clicking the active
 * column again flips the direction, and the third click returns to the default
 * order with the original humans-then-AI grouping.
 */
export function nextSortState(current: SortState, key: SortKey): SortState {
  if (key === 'default') {
    return { key: 'default', direction: 'desc' };
  }
  const initial = sortInitialDirection(key);
  if (current.key !== key) {
    return { key, direction: initial };
  }
  if (current.direction === initial) {
    return { key, direction: initial === 'asc' ? 'desc' : 'asc' };
  }
  return { key: 'default', direction: 'desc' };
}

export type Lookup =
  | { state: 'loading' }
  | { state: 'done'; stats: Stats }
  | { state: 'error'; message: string };

export interface Row {
  player: Player;
  index: number;
  key: string;
  lookup: Lookup | undefined;
  ship: ShipInfo | null;
  self: boolean;
  bot: boolean;
}

export interface RowContext {
  client: Client;
  region: Region;
  roster: Roster;
  lookups: Record<string, Lookup>;
  catalog: Record<string, ShipInfo>;
}

export interface TeamMetrics {
  /** Number of human players with a usable rate for the active metric. */
  sample: number;
  /** Arithmetic mean of the usable rates, in percent. */
  meanWinRate: number | null;
  /** Mean battles over exactly the same sample. */
  meanBattles: number | null;
}

export type RowStatus =
  | 'offline'
  | 'bot'
  | 'loading'
  | 'error'
  | 'hidden'
  | 'unavailable'
  | 'ok';

/** Stable ship-class identifiers shared by sorting, grouping and labels. */
export type ShipClassKey =
  | 'destroyer'
  | 'cruiser'
  | 'battleship'
  | 'carrier'
  | 'submarine'
  | 'auxiliary';

/** Builds display rows for one team without changing roster order. */
export function buildRows(players: Player[], context: RowContext): Row[] {
  return players.map((player, index) => ({
    player,
    index,
    key: `${index}-${player.name}`,
    lookup: context.lookups[lookupKey(context.client, context.region, player)],
    ship:
      player.shipId === null ? null : (context.catalog[player.shipId] ?? null),
    self: isSelf(player, context.roster),
    bot: isBotPlayer(player),
  }));
}

/** Returns readable statistics only for a normal, public profile. */
export function statsOf(row: Row): Stats | null {
  if (!row.lookup || row.lookup.state !== 'done') {
    return null;
  }
  return row.lookup.stats.status === 'ok' ? row.lookup.stats : null;
}

function validPercent(value: number | null): value is number {
  return (
    value !== null &&
    Number.isFinite(value) &&
    value >= 0 &&
    value <= 100
  );
}

function validNumber(value: number | null): value is number {
  return value !== null && Number.isFinite(value);
}

/**
 * Returns the win rate in percent for the active metric.
 *
 * Only public human profiles with a positive battle count and a finite
 * percentage are usable. A real 0% is kept; missing battles, hidden profiles,
 * failed lookups and AI players are excluded.
 */
export function metricRate(row: Row, metric: MetricSet): number | null {
  if (row.bot) {
    return null;
  }
  const stats = statsOf(row);
  if (!stats) {
    return null;
  }
  if (metric === 'account') {
    return stats.battles > 0 && validPercent(stats.winRate)
      ? stats.winRate
      : null;
  }
  return stats.shipBattles !== null &&
    stats.shipBattles > 0 &&
    validPercent(stats.shipWinRate)
    ? stats.shipWinRate
    : null;
}

/** Returns the battle count that belongs to the active metric. */
export function metricBattles(row: Row, metric: MetricSet): number | null {
  if (row.bot) {
    return null;
  }
  const stats = statsOf(row);
  if (!stats) {
    return null;
  }
  if (metric === 'account') {
    return stats.battles > 0 ? stats.battles : null;
  }
  return stats.shipBattles !== null && stats.shipBattles > 0
    ? stats.shipBattles
    : null;
}

/** Returns the average damage that belongs to the active metric. */
export function metricDamage(row: Row, metric: MetricSet): number | null {
  if (row.bot) {
    return null;
  }
  const stats = statsOf(row);
  if (!stats) {
    return null;
  }
  if (metric === 'account') {
    return stats.battles > 0 && validNumber(stats.avgDamage)
      ? stats.avgDamage
      : null;
  }
  return metricBattles(row, 'ship') !== null && validNumber(stats.shipAvgDamage)
    ? stats.shipAvgDamage
    : null;
}

/** Rows with a usable win rate for the active metric, in roster order. */
export function usableRows(rows: Row[], metric: MetricSet): Row[] {
  return rows.filter((row) => metricRate(row, metric) !== null);
}

/**
 * Arithmetic team means over the same valid sample.
 *
 * The battle mean is divided by the number of players that supplied a usable
 * rate, matching the legacy team summary. With no usable sample both means
 * are `null` rather than a fabricated zero.
 */
export function teamMetrics(rows: Row[], metric: MetricSet): TeamMetrics {
  let sample = 0;
  let winRateSum = 0;
  let battlesSum = 0;
  for (const row of rows) {
    const rate = metricRate(row, metric);
    const battles = metricBattles(row, metric);
    if (rate === null || battles === null) {
      continue;
    }
    sample += 1;
    winRateSum += rate;
    battlesSum += battles;
  }
  if (sample === 0) {
    return { sample: 0, meanWinRate: null, meanBattles: null };
  }
  return {
    sample,
    meanWinRate: winRateSum / sample,
    meanBattles: battlesSum / sample,
  };
}

export function rowStatus(row: Row, networkEnabled: boolean): RowStatus {
  if (row.bot) {
    return 'bot';
  }
  if (!networkEnabled) {
    return 'offline';
  }
  if (!row.lookup || row.lookup.state === 'loading') {
    return 'loading';
  }
  if (row.lookup.state === 'error') {
    return 'error';
  }
  if (row.lookup.stats.status === 'hidden') {
    return 'hidden';
  }
  if (row.lookup.stats.status === 'unavailable') {
    return 'unavailable';
  }
  return 'ok';
}

/** Solid white used by a row that has no usable record for the metric. */
export const NO_RECORD_BAR = 'rgb(255, 255, 255)';

/**
 * Neutral bar colours for rows that must not imply a grade.
 *
 * The values mirror the muted text colour of each theme, so an AI player, a
 * hidden profile, a failed lookup, a loading row and the offline mode all stay
 * visibly grey next to a coloured win-rate bar.
 */
export const MUTED_BAR: Record<GradeTheme, string> = {
  dark: 'rgb(155, 155, 150)',
  light: 'rgb(100, 100, 94)',
};

/**
 * Colour of the vertical win-rate bar that starts every roster row.
 *
 * The bar deliberately reuses {@link winRateTone} so it always matches the
 * active metric's number, including the fade weight and both themes. Rows with
 * no usable record render white, while unavailable profiles and every grey
 * state keep their documented distinction.
 */
export function rowBarColor(
  row: Row,
  status: RowStatus,
  metric: MetricSet,
  tone: GradeTone,
): string {
  if (status === 'ok') {
    const rate = metricRate(row, metric);
    if (rate === null) {
      return NO_RECORD_BAR;
    }
    return winRateTone(rate, metricBattles(row, metric), tone) ?? NO_RECORD_BAR;
  }
  if (status === 'unavailable') {
    return NO_RECORD_BAR;
  }
  return MUTED_BAR[tone.theme];
}

const STATUS_KEYS: Record<Exclude<RowStatus, 'ok'>, MessageKey> = {
  offline: 'status.offline',
  bot: 'status.bot',
  loading: 'status.loading',
  error: 'status.error',
  hidden: 'status.hidden',
  unavailable: 'status.unavailable',
};

/** Short, localized detail used when a row has no statistics. */
export function statusNote(
  status: RowStatus,
  locale: Locale = 'zh-CN',
): string {
  if (status === 'ok') {
    return '';
  }
  return t(locale, STATUS_KEYS[status]);
}

const CLASS_ORDER: readonly ShipClassKey[] = [
  'carrier',
  'battleship',
  'cruiser',
  'destroyer',
  'submarine',
  'auxiliary',
];

/**
 * Maps catalog class names to language-independent keys.
 *
 * The bundled catalog currently supplies Simplified Chinese class names, but
 * accepting localized spellings keeps sorting stable if a catalog or a test
 * supplies another display language.
 */
const CLASS_ALIASES: Record<string, ShipClassKey> = {
  '驱逐舰': 'destroyer',
  destroyer: 'destroyer',
  '驅逐艦': 'destroyer',
  '駆逐艦': 'destroyer',
  zerstörer: 'destroyer',
  destructor: 'destroyer',
  '巡洋舰': 'cruiser',
  cruiser: 'cruiser',
  '巡洋艦': 'cruiser',
  kreuzer: 'cruiser',
  crucero: 'cruiser',
  '战列舰': 'battleship',
  battleship: 'battleship',
  '戰列艦': 'battleship',
  '戦艦': 'battleship',
  schlachtschiff: 'battleship',
  acorazado: 'battleship',
  '航空母舰': 'carrier',
  carrier: 'carrier',
  'aircraft carrier': 'carrier',
  '航空母艦': 'carrier',
  flugzeugträger: 'carrier',
  portaaviones: 'carrier',
  '潜艇': 'submarine',
  submarine: 'submarine',
  '潛艦': 'submarine',
  '潜水艦': 'submarine',
  'u-boot': 'submarine',
  submarino: 'submarine',
  '辅助舰': 'auxiliary',
  auxiliary: 'auxiliary',
  '輔助艦': 'auxiliary',
  '補助艦': 'auxiliary',
  hilfsschiff: 'auxiliary',
  auxiliar: 'auxiliary',
};

export function shipClassKey(
  className: string | null | undefined,
): ShipClassKey | null {
  if (!className) {
    return null;
  }
  const normalized = className.trim().toLowerCase();
  return CLASS_ALIASES[normalized] ?? null;
}

/** Numeric rank for a class. Unknown names sort after every known class. */
export function classRank(className: string | null | undefined): number {
  if (!className) {
    return CLASS_ORDER.length + 1;
  }
  const key = shipClassKey(className);
  return key === null ? CLASS_ORDER.length : CLASS_ORDER.indexOf(key);
}

/** Stable player-name comparison that never changes with the UI language. */
function compareText(left: string, right: string): number {
  return left.localeCompare(right, 'zh-CN');
}

/** Ship-name comparison uses the active language for readable order. */
function compareShipName(
  left: string,
  right: string,
  locale: Locale,
): number {
  return left.localeCompare(right, locale);
}

function sortValue(
  row: Row,
  key: SortKey,
  metric: MetricSet,
): number | null {
  switch (key) {
    case 'battles':
      return metricBattles(row, metric);
    case 'winRate':
      return metricRate(row, metric);
    case 'avgDamage':
      return metricDamage(row, metric);
    default:
      return null;
  }
}

/** Optional display-name overrides supplied by game text resolution. */
export interface SortText {
  playerName?: (raw: string, row: Row) => string;
  shipName?: (ship: ShipInfo, row: Row) => string | null;
}

/**
 * Sorts a team without ever hiding rows.
 *
 * Missing metric values always stay after known values, in both directions.
 * The default order keeps human players before AI players, then sorts within
 * each group like the in-game team roster (carrier, battleship, cruiser,
 * destroyer, submarine, auxiliary, unknown), higher tiers before lower tiers,
 * and original roster index as a stable tie-break. Every metric sort is
 * stable via a player-name tie-break.
 */
export function sortRows(
  rows: Row[],
  state: SortState,
  metric: MetricSet,
  locale: Locale = 'zh-CN',
  text?: SortText,
): Row[] {
  const result = [...rows];
  const playerName = (row: Row): string =>
    text?.playerName?.(row.player.name, row) ?? row.player.name;
  if (state.key === 'default') {
    return result.sort((left, right) => {
      if (left.bot !== right.bot) {
        return left.bot ? 1 : -1;
      }
      const classDiff =
        classRank(left.ship?.class) - classRank(right.ship?.class);
      if (classDiff !== 0) {
        return classDiff;
      }
      const tierDiff = (right.ship?.tier ?? -1) - (left.ship?.tier ?? -1);
      if (tierDiff !== 0) {
        return tierDiff;
      }
      return left.index - right.index;
    });
  }
  const direction = state.direction === 'asc' ? 1 : -1;
  if (state.key === 'player') {
    return result.sort(
      (left, right) => direction * compareText(playerName(left), playerName(right)),
    );
  }
  if (state.key === 'ship') {
    return result.sort((left, right) => {
      if (!left.ship || !right.ship) {
        if (left.ship === right.ship) {
          return direction * compareText(playerName(left), playerName(right));
        }
        return left.ship ? -1 : 1;
      }
      const leftRank = classRank(left.ship.class);
      const rightRank = classRank(right.ship.class);
      if (leftRank !== rightRank) {
        return direction * (leftRank - rightRank);
      }
      if (left.ship.tier !== right.ship.tier) {
        return direction * (left.ship.tier - right.ship.tier);
      }
      const leftName =
        text?.shipName?.(left.ship, left) ??
        shipNameFor(left.ship, locale) ??
        left.ship.name;
      const rightName =
        text?.shipName?.(right.ship, right) ??
        shipNameFor(right.ship, locale) ??
        right.ship.name;
      if (leftName !== rightName) {
        return direction * compareShipName(leftName, rightName, locale);
      }
      return direction * compareText(playerName(left), playerName(right));
    });
  }
  return result.sort((left, right) => {
    const leftValue = sortValue(left, state.key, metric);
    const rightValue = sortValue(right, state.key, metric);
    if (leftValue === null || rightValue === null) {
      if (leftValue === rightValue) {
        return compareText(playerName(left), playerName(right));
      }
      return leftValue === null ? 1 : -1;
    }
    if (leftValue !== rightValue) {
      return direction * (leftValue < rightValue ? -1 : 1);
    }
    return compareText(playerName(left), playerName(right));
  });
}
