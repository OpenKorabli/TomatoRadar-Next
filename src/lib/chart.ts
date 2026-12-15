import {
  classRank,
  metricRate,
  shipClassKey,
  usableRows,
  type MetricSet,
  type Row,
} from './stats';
import {
  shipClassLabel,
  tierLabel,
  tierNumeral,
} from './format';
import { t, type Locale } from './i18n';

/** How the two per-player win-rate lines are ranked on the X axis. */
export type LineDirection = 'desc' | 'asc';

/** Legacy grouped-bar ordering variants. */
export type BarOrder = 'classTier' | 'tierClass' | 'class' | 'tier';

/** The compact chart selector's modes. */
export type ChartMode =
  | 'lineDesc'
  | 'lineAsc'
  | 'barsClassTier'
  | 'barsTierClass'
  | 'barsClass'
  | 'barsTier'
  | 'kde';

export interface PlotPoint {
  row: Row;
  /** Normalized or slot rank on the chart's X axis. */
  x: number;
  /** Win rate in percent, 0..100. */
  y: number;
}

export interface BarPoint extends PlotPoint {
  group: string;
  groupLabel: string;
}

export interface BarGroup {
  key: string;
  label: string;
  start: number;
  end: number;
}

export interface BarPlot {
  points: BarPoint[];
  groups: BarGroup[];
  /** Number of bar slots used by this team. */
  slots: number;
}

export interface KdePoint {
  x: number;
  y: number;
}

export interface KdePlot {
  domain: [number, number];
  allies: KdePoint[];
  enemies: KdePoint[];
  maxY: number;
}

/** Bandwidth in percentage points, matching the legacy 0.025 fraction. */
export const KDE_BANDWIDTH = 2.5;

function compareName(left: Row, right: Row): number {
  return left.player.name.localeCompare(right.player.name, 'zh-CN');
}

function rankedRows(rows: Row[], metric: MetricSet): { row: Row; y: number }[] {
  return usableRows(rows, metric).map((row) => ({
    row,
    y: metricRate(row, metric) as number,
  }));
}

/**
 * One team's line, sorted independently by win rate.
 *
 * X is a normalized rank so teams of different sizes share the same width.
 * A single player is centered instead of pinned to the left edge.
 */
export function linePlot(
  rows: Row[],
  metric: MetricSet,
  direction: LineDirection,
): PlotPoint[] {
  const sorted = rankedRows(rows, metric).sort((left, right) => {
    const difference = left.y - right.y;
    if (difference !== 0) {
      return direction === 'desc' ? -difference : difference;
    }
    return compareName(left.row, right.row);
  });
  const count = sorted.length;
  return sorted.map((entry, index) => ({
    row: entry.row,
    y: entry.y,
    x: count <= 1 ? 0.5 : index / (count - 1),
  }));
}

function tierNumber(row: Row): number {
  return row.ship?.tier ?? 0;
}

function categoryKey(row: Row, order: BarOrder): string {
  const classKey = shipClassKey(row.ship?.class) ?? 'unknown';
  const tier = tierNumber(row);
  switch (order) {
    case 'classTier':
    case 'tierClass':
      return `${classKey}|${tier}`;
    case 'class':
      return classKey;
    case 'tier':
      return `tier:${tier}`;
  }
}

function categoryLabel(
  row: Row,
  order: BarOrder,
  locale: Locale,
  uiLocale: Locale,
  classLabel?: (className: string | null | undefined) => string,
): string {
  const className = classLabel
    ? classLabel(row.ship?.class)
    : shipClassLabel(locale, row.ship?.class);
  const tier = tierNumber(row);
  const numeral = tierNumeral(tier);
  switch (order) {
    case 'classTier':
    case 'tierClass':
      return numeral === null
        ? `${className} ${t(uiLocale, 'chart.tierUnknown')}`
        : `${className} ${numeral}`;
    case 'class':
      return className;
    case 'tier': {
      return tierLabel(uiLocale, tier);
    }
  }
}

function compareRows(
  left: Row,
  right: Row,
  order: BarOrder,
  metric: MetricSet,
): number {
  const leftClass = classRank(left.ship?.class);
  const rightClass = classRank(right.ship?.class);
  const leftTier = left.ship?.tier ?? 0;
  const rightTier = right.ship?.tier ?? 0;
  const byRate = (): number =>
    (metricRate(right, metric) as number) - (metricRate(left, metric) as number);
  switch (order) {
    case 'classTier':
      if (leftClass !== rightClass) {
        return leftClass - rightClass;
      }
      if (leftTier !== rightTier) {
        return rightTier - leftTier;
      }
      return byRate();
    case 'tierClass':
      if (leftTier !== rightTier) {
        return rightTier - leftTier;
      }
      if (leftClass !== rightClass) {
        return leftClass - rightClass;
      }
      return byRate();
    case 'class':
      if (leftClass !== rightClass) {
        return leftClass - rightClass;
      }
      return byRate();
    case 'tier':
      if (leftTier !== rightTier) {
        return rightTier - leftTier;
      }
      return byRate();
  }
}

/**
 * Grouped bars ordered like the legacy four variants: class then tier, tier
 * then class, class only, or tier only. Win rate breaks every tie.
 */
export function barPlot(
  rows: Row[],
  metric: MetricSet,
  order: BarOrder,
  locale: Locale = 'zh-CN',
  uiLocale: Locale = locale,
  classLabel?: (className: string | null | undefined) => string,
): BarPlot {
  const valid = rankedRows(rows, metric);
  valid.sort((left, right) => {
    const category = compareRows(left.row, right.row, order, metric);
    if (category !== 0) {
      return category;
    }
    const difference = right.y - left.y;
    return difference !== 0 ? difference : compareName(left.row, right.row);
  });
  const points: BarPoint[] = [];
  const groups: BarGroup[] = [];
  for (let index = 0; index < valid.length; index += 1) {
    const entry = valid[index];
    const key = categoryKey(entry.row, order);
    const label = categoryLabel(entry.row, order, locale, uiLocale, classLabel);
    points.push({ row: entry.row, x: index, y: entry.y, group: key, groupLabel: label });
    const last = groups[groups.length - 1];
    if (last && last.key === key) {
      last.end = index;
    } else {
      groups.push({ key, label, start: index, end: index });
    }
  }
  return { points, groups, slots: points.length };
}

function rates(rows: Row[], metric: MetricSet): number[] {
  return usableRows(rows, metric).map((row) => metricRate(row, metric) as number);
}

/**
 * Percentage domain for the distribution view.
 *
 * The legacy view padded the observed range by 30% on both sides and clamped
 * it to 0..100. A flat sample gets a small symmetric window instead of a
 * collapsed axis.
 */
export function kdeDomain(
  allies: Row[],
  enemies: Row[],
  metric: MetricSet,
): [number, number] {
  const values = [...rates(allies, metric), ...rates(enemies, metric)];
  if (values.length === 0) {
    return [0, 100];
  }
  let low = Math.min(...values);
  let high = Math.max(...values);
  const span = high - low;
  const pad = span === 0 ? 5 : span * 0.3;
  low = Math.max(0, low - pad);
  high = Math.min(100, high + pad);
  if (high - low < 0.5) {
    low = Math.max(0, low - 1);
    high = Math.min(100, high + 1);
  }
  return [low, high];
}

/**
 * Gaussian kernel density estimate with a 2.5 percentage point bandwidth.
 *
 * The returned curve is normalized per team, so unequal samples stay
 * comparable. Empty input yields an empty curve and never a NaN.
 */
export function gaussianKde(
  values: number[],
  domain: readonly [number, number],
  bandwidth = KDE_BANDWIDTH,
  steps = 100,
): KdePoint[] {
  if (values.length === 0) {
    return [];
  }
  const sigma =
    Number.isFinite(bandwidth) && bandwidth > 0 ? bandwidth : KDE_BANDWIDTH;
  const count = Math.max(2, Math.floor(steps));
  const low = Math.min(domain[0], domain[1]);
  const high = Math.max(domain[0], domain[1]);
  const span = high - low;
  const factor = 1 / (Math.sqrt(2 * Math.PI) * sigma);
  const points: KdePoint[] = [];
  for (let index = 0; index < count; index += 1) {
    const x = count === 1 ? low : low + (span * index) / (count - 1);
    let density = 0;
    for (const value of values) {
      const distance = value - x;
      density +=
        (factor * Math.exp(-(distance * distance) / (2 * sigma * sigma))) /
        values.length;
    }
    points.push({ x, y: density });
  }
  return points;
}

/** Both teams' distributions on one shared percentage domain. */
export function kdePlot(
  allies: Row[],
  enemies: Row[],
  metric: MetricSet,
  options: { bandwidth?: number; steps?: number } = {},
): KdePlot {
  const domain = kdeDomain(allies, enemies, metric);
  const allyCurve = gaussianKde(
    rates(allies, metric),
    domain,
    options.bandwidth,
    options.steps,
  );
  const enemyCurve = gaussianKde(
    rates(enemies, metric),
    domain,
    options.bandwidth,
    options.steps,
  );
  let maxY = 0;
  for (const point of [...allyCurve, ...enemyCurve]) {
    if (point.y > maxY) {
      maxY = point.y;
    }
  }
  return { domain, allies: allyCurve, enemies: enemyCurve, maxY };
}

/** Five evenly spaced percentage ticks for the Y axis. */
export function percentTicks(): number[] {
  return [0, 25, 50, 75, 100];
}

/**
 * A rounded percentage domain for the line view.
 *
 * The padded data range is expanded to whole one/two/five/ten point steps so
 * every axis label is a clean integer percentage.
 */
export function nicePercentDomain(values: number[]): [number, number] {
  const usable = values.filter(
    (value) => Number.isFinite(value) && value >= 0 && value <= 100,
  );
  if (usable.length === 0) {
    return [0, 100];
  }
  const low = Math.min(...usable);
  const high = Math.max(...usable);
  const span = high - low;
  const pad = Math.max(2, span * 0.12);
  const paddedLow = Math.max(0, low - pad);
  const paddedHigh = Math.min(100, high + pad);
  const rawStep = (paddedHigh - paddedLow) / 4;
  const step = [1, 2, 5, 10, 20, 25, 50].find((value) => value >= rawStep) ?? 50;
  const roundedLow = Math.max(0, Math.floor(paddedLow / step) * step);
  const roundedHigh = Math.min(100, Math.ceil(paddedHigh / step) * step);
  if (roundedHigh - roundedLow < step) {
    return [
      Math.max(0, Math.min(100 - step, roundedLow)),
      Math.min(100, Math.max(step, roundedLow + step)),
    ];
  }
  return [roundedLow, roundedHigh];
}

/** Integer percentage ticks across a clean line-chart domain. */
export function percentAxisTicks(
  domain: readonly [number, number],
): number[] {
  const [low, high] = domain;
  const span = high - low;
  if (!(span > 0)) {
    return [low];
  }
  const rawStep = span / 4;
  const step = [1, 2, 5, 10, 20, 25, 50].find((value) => value >= rawStep) ?? 50;
  const ticks: number[] = [];
  for (let value = low; value <= high + 1e-9; value += step) {
    ticks.push(Math.round(value));
  }
  if (ticks[ticks.length - 1] !== Math.round(high)) {
    ticks.push(Math.round(high));
  }
  return [...new Set(ticks)];
}

/** Tick values for the distribution's percentage X axis. */
export function linearTicks(
  domain: readonly [number, number],
  count = 4,
): number[] {
  const steps = Math.max(2, Math.floor(count));
  const [low, high] = domain;
  const ticks: number[] = [];
  for (let index = 0; index < steps; index += 1) {
    ticks.push(low + ((high - low) * index) / (steps - 1));
  }
  return ticks;
}
