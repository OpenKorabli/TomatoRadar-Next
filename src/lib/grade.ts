/**
 * Six-grade colour scale shared by the roster, the player detail panel and the
 * team summary.
 *
 * Win rate and average damage are graded independently, but both use the same
 * six colours in the same order. The module is pure on purpose: the same
 * functions feed the UI, the unit tests and the headless harness, so the
 * rendered colours always match one documented rule set.
 */

export type Grade = 'red' | 'orange' | 'yellow' | 'green' | 'cyan' | 'purple';

export type GradeTheme = 'dark' | 'light';

/** Rendering context shared by both scales. */
export interface GradeTone {
  theme: GradeTheme;
  /** Whether small battle counts mix the grade towards a neutral base. */
  fade: boolean;
  /** Battle count that reaches the full grade. */
  stable: number;
}

/**
 * Win-rate boundaries in percent.
 *
 * The five values are strict lower bounds, matching the merged green and
 * purple bands of the legacy ApeRadar Style 2 scale. A 0% win rate with real
 * battles therefore stays red.
 */
export const WIN_RATE_MINIMUMS = [47, 49, 52, 56, 60] as const;

/** Account average-damage boundaries, inclusive. */
export const ACCOUNT_DAMAGE_MINIMUMS = [30000, 40000, 50000, 60000, 80000] as const;

/** Ship average-damage ratios against the tier reference, inclusive. */
export const SHIP_DAMAGE_RATIOS = [0.8, 0.95, 1.0, 1.2, 1.4] as const;

/**
 * Reference average damage per ship tier.
 *
 * Index 0 is tier I and index 10 is tier XI. The values are the rounded
 * arithmetic mean of the positive `average_damage_dealt` entries that share a
 * tier in the public WoWs Numbers expected-statistics dump. They are a shared
 * reference for our own ratio scale, not a Lesta server mean.
 */
export const TIER_DAMAGE_BASELINES = [
  13811, 19231, 26354, 31579, 32000, 33589, 42129, 51326, 63344, 73121, 92614,
] as const;

const GRADES: readonly Grade[] = [
  'red',
  'orange',
  'yellow',
  'green',
  'cyan',
  'purple',
];

/**
 * Smallest share of a grade that a faded value keeps.
 *
 * A zero-battle sample still shows 22% of its hue and the rest is the readable
 * neutral of the active theme. Reaching the stable count restores the full
 * grade, so a value is never drawn as a different grade.
 */
export const MIN_GRADE_WEIGHT = 0.22;

/** Fixed multiplier of the normalized log curve, see {@link fadeFactor}. */
const FADE_CURVE = 5;

interface Rgb {
  red: number;
  green: number;
  blue: number;
}

const DARK_GRADES: Record<Grade, Rgb> = {
  red: { red: 255, green: 123, blue: 114 },
  orange: { red: 255, green: 166, blue: 87 },
  yellow: { red: 227, green: 192, blue: 75 },
  green: { red: 126, green: 231, blue: 135 },
  cyan: { red: 121, green: 192, blue: 255 },
  purple: { red: 210, green: 168, blue: 255 },
};

const LIGHT_GRADES: Record<Grade, Rgb> = {
  red: { red: 180, green: 35, blue: 24 },
  orange: { red: 163, green: 75, blue: 0 },
  yellow: { red: 122, green: 92, blue: 0 },
  green: { red: 23, green: 104, blue: 58 },
  cyan: { red: 11, green: 95, blue: 134 },
  purple: { red: 102, green: 51, blue: 168 },
};

/** Muted, readable body text used as the fade base in each theme. */
const DARK_NEUTRAL: Rgb = { red: 155, green: 155, blue: 150 };
const LIGHT_NEUTRAL: Rgb = { red: 100, green: 100, blue: 94 };

function levelGrade(level: number): Grade {
  const index = Math.max(0, Math.min(GRADES.length - 1, level));
  return GRADES[index];
}

function finite(value: number | null | undefined): value is number {
  return typeof value === 'number' && Number.isFinite(value);
}

/** Grade for a percentage win rate, or `null` when the value is not usable. */
export function winRateGrade(value: number | null | undefined): Grade | null {
  if (!finite(value) || value < 0 || value > 100) {
    return null;
  }
  let level = 0;
  for (const minimum of WIN_RATE_MINIMUMS) {
    if (value > minimum) {
      level += 1;
    } else {
      break;
    }
  }
  return levelGrade(level);
}

/** Grade for an account-wide average damage value. */
export function accountDamageGrade(
  value: number | null | undefined,
): Grade | null {
  if (!finite(value) || value < 0) {
    return null;
  }
  let level = 0;
  for (const minimum of ACCOUNT_DAMAGE_MINIMUMS) {
    if (value >= minimum) {
      level += 1;
    } else {
      break;
    }
  }
  return levelGrade(level);
}

/** Reference average damage for a numeric tier, or `null` when it is unknown. */
export function tierDamageBaseline(
  tier: number | null | undefined,
): number | null {
  if (!finite(tier) || !Number.isInteger(tier)) {
    return null;
  }
  if (tier < 1 || tier > TIER_DAMAGE_BASELINES.length) {
    return null;
  }
  return TIER_DAMAGE_BASELINES[tier - 1];
}

/**
 * Grade for a ship's average damage relative to its tier reference.
 *
 * An unknown or out-of-range tier stays neutral because there is no honest
 * reference to compare against.
 */
export function shipDamageGrade(
  value: number | null | undefined,
  tier: number | null | undefined,
): Grade | null {
  const baseline = tierDamageBaseline(tier);
  if (baseline === null || !finite(value) || value < 0) {
    return null;
  }
  const ratio = value / baseline;
  let level = 0;
  for (const minimum of SHIP_DAMAGE_RATIOS) {
    if (ratio >= minimum) {
      level += 1;
    } else {
      break;
    }
  }
  return levelGrade(level);
}

/** Chooses the scale that matches the active metric. */
export function damageGrade(
  metric: 'account' | 'ship',
  value: number | null | undefined,
  tier: number | null | undefined,
): Grade | null {
  return metric === 'account'
    ? accountDamageGrade(value)
    : shipDamageGrade(value, tier);
}

function clamp01(value: number): number {
  return value < 0 ? 0 : value > 1 ? 1 : value;
}

/**
 * Fade intensity in the range 0..1.
 *
 * The battle count is normalized against the stable count first, then passed
 * through `ln(1 + 5x) / ln(6)`. That keeps small samples readable while still
 * reaching full intensity exactly at the stable count. Turning the option off
 * and exceeding the stable count both return full intensity. A missing battle
 * count never fades a value that already passed validation.
 */
export function fadeFactor(
  battles: number | null | undefined,
  stable: number,
  fade: boolean,
): number {
  if (!fade || !finite(stable) || stable <= 1) {
    return 1;
  }
  if (!finite(battles) || battles <= 0) {
    return 0;
  }
  const progress = clamp01(battles / stable);
  return clamp01(Math.log1p(FADE_CURVE * progress) / Math.log1p(FADE_CURVE));
}

/** Grade share used by {@link gradeColor} for a fade intensity. */
export function gradeWeight(factor: number): number {
  return MIN_GRADE_WEIGHT + (1 - MIN_GRADE_WEIGHT) * clamp01(factor);
}

function mixChannel(from: number, to: number, weight: number): number {
  return Math.round(from * (1 - weight) + to * weight);
}

function rgbString(color: Rgb): string {
  return `rgb(${color.red}, ${color.green}, ${color.blue})`;
}

/**
 * CSS colour for a grade.
 *
 * `factor` is the fade intensity from {@link fadeFactor}. A factor of 1 renders
 * the full grade. Lower factors mix the hue with the theme's muted neutral
 * text, which keeps the number legible while signalling a small sample. The
 * blend always stays opaque; only the grade share changes.
 */
export function gradeColor(
  grade: Grade,
  theme: GradeTheme,
  factor = 1,
): string {
  const palette = theme === 'light' ? LIGHT_GRADES : DARK_GRADES;
  const neutral = theme === 'light' ? LIGHT_NEUTRAL : DARK_NEUTRAL;
  const base = palette[grade];
  const weight = gradeWeight(factor);
  return rgbString({
    red: mixChannel(neutral.red, base.red, weight),
    green: mixChannel(neutral.green, base.green, weight),
    blue: mixChannel(neutral.blue, base.blue, weight),
  });
}

/** Full-intensity CSS colour for a grade, used for tests and swatches. */
export function gradePalette(theme: GradeTheme): Record<Grade, string> {
  const palette = theme === 'light' ? LIGHT_GRADES : DARK_GRADES;
  return {
    red: rgbString(palette.red),
    orange: rgbString(palette.orange),
    yellow: rgbString(palette.yellow),
    green: rgbString(palette.green),
    cyan: rgbString(palette.cyan),
    purple: rgbString(palette.purple),
  };
}

/** CSS colour for a win rate, or `null` when it must stay untinted. */
export function winRateTone(
  value: number | null | undefined,
  battles: number | null | undefined,
  tone: GradeTone,
): string | null {
  const grade = winRateGrade(value);
  if (grade === null) {
    return null;
  }
  return gradeColor(grade, tone.theme, fadeFactor(battles, tone.stable, tone.fade));
}

/** CSS colour for an average damage value, or `null` when it must stay neutral. */
export function damageTone(
  metric: 'account' | 'ship',
  value: number | null | undefined,
  tier: number | null | undefined,
  battles: number | null | undefined,
  tone: GradeTone,
): string | null {
  const grade = damageGrade(metric, value, tier);
  if (grade === null) {
    return null;
  }
  return gradeColor(grade, tone.theme, fadeFactor(battles, tone.stable, tone.fade));
}
