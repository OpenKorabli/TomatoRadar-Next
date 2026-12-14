import assert from 'node:assert/strict';
import test from 'node:test';

import { compileModule, loadModule } from './test-loader.mjs';

const gradeUrl = compileModule('./grade.ts');
const prefsUrl = compileModule('./preferences.ts');
const grade = await import(gradeUrl);
const prefs = await import(prefsUrl);

const GRADES = ['red', 'orange', 'yellow', 'green', 'cyan', 'purple'];

function channels(color) {
  const match = color.match(/rgb\((\d+), (\d+), (\d+)\)/);
  assert.ok(match, `unexpected colour ${color}`);
  return [Number(match[1]), Number(match[2]), Number(match[3])];
}

function luminance(color) {
  const [red, green, blue] = channels(color).map((channel) => {
    const value = channel / 255;
    return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * red + 0.7152 * green + 0.0722 * blue;
}

function contrast(left, right) {
  const first = luminance(left);
  const second = luminance(right);
  return (Math.max(first, second) + 0.05) / (Math.min(first, second) + 0.05);
}

test('win-rate grading uses strict merged Style 2 boundaries', () => {
  const cases = [
    [0, 'red'],
    [46.9, 'red'],
    [47, 'red'],
    [47.0001, 'orange'],
    [48.9, 'orange'],
    [49, 'orange'],
    [49.0001, 'yellow'],
    [52, 'yellow'],
    [52.0001, 'green'],
    [56, 'green'],
    [56.0001, 'cyan'],
    [60, 'cyan'],
    [60.0001, 'purple'],
    [100, 'purple'],
  ];
  for (const [value, expected] of cases) {
    assert.equal(grade.winRateGrade(value), expected, String(value));
  }
  assert.equal(grade.winRateGrade(0), 'red', 'a real 0% stays red');
  assert.equal(grade.winRateGrade(null), null);
  assert.equal(grade.winRateGrade(undefined), null);
  assert.equal(grade.winRateGrade(Number.NaN), null);
  assert.equal(grade.winRateGrade(-0.1), null);
  assert.equal(grade.winRateGrade(100.1), null);
});

test('account damage grading uses inclusive boundaries', () => {
  const cases = [
    [0, 'red'],
    [29999, 'red'],
    [30000, 'orange'],
    [39999, 'orange'],
    [40000, 'yellow'],
    [49999, 'yellow'],
    [50000, 'green'],
    [59999, 'green'],
    [60000, 'cyan'],
    [79999, 'cyan'],
    [80000, 'purple'],
    [250000, 'purple'],
  ];
  for (const [value, expected] of cases) {
    assert.equal(grade.accountDamageGrade(value), expected, String(value));
  }
  assert.equal(grade.accountDamageGrade(null), null);
  assert.equal(grade.accountDamageGrade(Number.NaN), null);
  assert.equal(grade.accountDamageGrade(-1), null);
});

test('ship damage grading matches the tier reference ratio', () => {
  assert.deepEqual(grade.TIER_DAMAGE_BASELINES, [
    13811, 19231, 26354, 31579, 32000, 33589, 42129, 51326, 63344, 73121, 92614,
  ]);
  const baseline = grade.TIER_DAMAGE_BASELINES[9];
  assert.equal(grade.tierDamageBaseline(10), baseline);
  assert.equal(grade.tierDamageBaseline(11), 92614);
  assert.equal(grade.tierDamageBaseline(0), null);
  assert.equal(grade.tierDamageBaseline(12), null);
  assert.equal(grade.tierDamageBaseline(null), null);

  const at = (ratio) => grade.shipDamageGrade(baseline * ratio, 10);
  assert.equal(at(0), 'red');
  assert.equal(at(0.7999), 'red');
  assert.equal(at(0.8), 'orange');
  assert.equal(at(0.9499), 'orange');
  assert.equal(at(0.95), 'yellow');
  assert.equal(at(0.9999), 'yellow');
  assert.equal(at(1), 'green');
  assert.equal(at(1.1999), 'green');
  assert.equal(at(1.2), 'cyan');
  assert.equal(at(1.3999), 'cyan');
  assert.equal(at(1.4), 'purple');
  assert.equal(at(2), 'purple');
});

test('unknown tiers and invalid damage stay neutral', () => {
  for (const tier of [null, undefined, 0, 12, 3.5, Number.NaN]) {
    assert.equal(grade.shipDamageGrade(90000, tier), null, String(tier));
    assert.equal(grade.damageGrade('ship', 90000, tier), null, String(tier));
  }
  assert.equal(grade.shipDamageGrade(null, 10), null);
  assert.equal(grade.shipDamageGrade(-1, 10), null);
  assert.equal(grade.damageGrade('account', null, 10), null);
  assert.equal(grade.damageGrade('account', 50000, null), 'green');
});

test('fade follows the normalized log curve and turns off cleanly', () => {
  const curve = (battles, stable) =>
    Math.log1p(5 * Math.min(battles / stable, 1)) / Math.log1p(5);
  assert.equal(grade.fadeFactor(60, 60, true), 1);
  assert.equal(grade.fadeFactor(600, 60, true), 1, 'clamped at stable');
  assert.ok(Math.abs(grade.fadeFactor(1, 60, true) - curve(1, 60)) < 1e-12);
  assert.ok(Math.abs(grade.fadeFactor(30, 60, true) - curve(30, 60)) < 1e-12);
  assert.ok(Math.abs(grade.fadeFactor(100, 2000, true) - curve(100, 2000)) < 1e-12);
  assert.equal(grade.fadeFactor(5, 2000, false), 1, 'off is full intensity');
  assert.equal(grade.fadeFactor(0, 2000, true), 0);
  assert.equal(grade.fadeFactor(null, 2000, true), 0);
  assert.equal(grade.fadeFactor(5, 1, true), 1);
});

test('grade weight starts at 22%, reaches 32% early and 76% at half', () => {
  assert.equal(grade.MIN_GRADE_WEIGHT, 0.22);
  assert.ok(Math.abs(grade.gradeWeight(0) - 0.22) < 1e-12);
  assert.ok(Math.abs(grade.gradeWeight(1) - 1) < 1e-12);
  assert.ok(Math.abs(grade.gradeWeight(0.5) - 0.61) < 1e-12);

  // 100 of 2000 account battles and 3 of 60 ship battles share x = 0.05.
  const account = grade.gradeWeight(grade.fadeFactor(100, 2000, true));
  const ship = grade.gradeWeight(grade.fadeFactor(3, 60, true));
  assert.ok(Math.abs(account - 0.3171) < 0.0002, String(account));
  assert.ok(Math.abs(ship - account) < 1e-12);
  assert.ok(Math.abs(account - 0.32) < 0.01, 'about 32% grade share');

  const half = grade.gradeWeight(grade.fadeFactor(1000, 2000, true));
  assert.ok(Math.abs(half - 0.7652) < 0.0002, String(half));
  assert.ok(Math.abs(half - 0.76) < 0.01, 'about 76% grade share');

  assert.equal(grade.fadeFactor(2000, 2000, true), 1);
  assert.equal(grade.fadeFactor(4000, 2000, true), 1);
  assert.equal(grade.fadeFactor(10, 2000, false), 1);
});

test('faded colours stay opaque and mix exactly towards the readable neutral', () => {
  const neutral = { dark: [155, 155, 150], light: [100, 100, 94] };
  for (const theme of ['dark', 'light']) {
    const palette = grade.gradePalette(theme);
    for (const name of GRADES) {
      const gradeRgb = channels(palette[name]);
      const full = grade.gradeColor(name, theme, 1);
      assert.equal(full, palette[name], 'full factor keeps the exact grade');
      for (const factor of [0, 0.25, 0.5, 0.75]) {
        const weight = 0.22 + 0.78 * factor;
        const expected = gradeRgb.map((channel, index) =>
          Math.round(neutral[theme][index] * (1 - weight) + channel * weight),
        );
        const actual = channels(grade.gradeColor(name, theme, factor));
        assert.deepEqual(actual, expected, `${theme} ${name} ${factor}`);
        assert.equal(grade.gradeColor(name, theme, factor).includes('rgba'), false);
      }
    }
  }
});

test('faded and full win/damage tones keep the same grade and only change weight', () => {
  const dark = grade.gradePalette('dark');
  const account = { theme: 'dark', fade: true, stable: 2000 };
  const ship = { theme: 'dark', fade: true, stable: 60 };
  assert.equal(grade.winRateTone(55, 2000, account), dark.green);
  assert.equal(grade.winRateTone(55, 0, account), grade.gradeColor('green', 'dark', 0));
  assert.equal(grade.winRateTone(55, 100, account), grade.winRateTone(55, 3, ship));
  assert.equal(
    grade.damageTone('account', 50000, null, 2000, account),
    grade.gradePalette('dark').green,
  );
  assert.equal(
    grade.damageTone('account', 50000, null, 0, account),
    grade.gradeColor('green', 'dark', 0),
  );
});

test('fade and stable counts are applied independently per metric', () => {
  const account = { theme: 'dark', fade: true, stable: 2000 };
  const ship = { theme: 'dark', fade: true, stable: 60 };
  const full = grade.gradePalette('dark').green;

  assert.equal(grade.winRateTone(55, 60, ship), full);
  assert.notEqual(grade.winRateTone(55, 60, account), full);
  assert.equal(grade.winRateTone(55, 2000, account), full);
  assert.notEqual(grade.winRateTone(55, 30, account), full);
  assert.equal(grade.winRateTone(55, 30, { ...account, fade: false }), full);
  assert.equal(grade.winRateTone(null, 2000, account), null);
  assert.equal(grade.winRateTone(101, 2000, account), null);
});

test('damage tones use the matching scale and stay neutral for bad data', () => {
  const account = { theme: 'light', fade: false, stable: 2000 };
  const ship = { theme: 'light', fade: false, stable: 60 };
  const palette = grade.gradePalette('light');
  assert.equal(
    grade.damageTone('account', 81000, null, 2000, account),
    palette.purple,
  );
  assert.equal(
    grade.damageTone('ship', 90000, 10, 60, ship),
    palette.cyan,
  );
  assert.equal(grade.damageTone('ship', 90000, null, 60, ship), null);
  assert.equal(grade.damageTone('account', null, null, 2000, account), null);
});

test('every full grade stays readable on both theme surfaces', () => {
  const surfaces = {
    dark: 'rgb(32, 36, 39)',
    light: 'rgb(248, 247, 243)',
  };
  for (const theme of ['dark', 'light']) {
    const palette = grade.gradePalette(theme);
    for (const name of GRADES) {
      assert.ok(
        contrast(palette[name], surfaces[theme]) >= 4.5,
        `${theme} ${name} ${palette[name]}`,
      );
      for (const factor of [0, 0.25, 0.75]) {
        const softened = grade.gradeColor(name, theme, factor);
        assert.ok(
          contrast(softened, surfaces[theme]) >= 4.5,
          `${theme} ${name} softened ${factor} ${softened}`,
        );
        assert.notEqual(softened, palette[name]);
      }
    }
  }
});

test('fade thresholds normalize invalid values without changing valid ones', () => {
  assert.equal(prefs.DEFAULT_ACCOUNT_STABLE, 2000);
  assert.equal(prefs.DEFAULT_SHIP_STABLE, 60);
  assert.equal(prefs.normalizeStableBattles(2000, 2000), 2000);
  assert.equal(prefs.normalizeStableBattles(1, 2000), 1);
  assert.equal(prefs.normalizeStableBattles(1_000_000, 2000), 1_000_000);
  for (const value of [0, -1, 1_000_001, 3.5, Number.NaN, null, '', '2.5', 'x']) {
    assert.equal(
      prefs.normalizeStableBattles(value, 2000),
      2000,
      String(value),
    );
  }
  assert.equal(prefs.normalizeStableBattles('60', 2000), 60);
  assert.equal(prefs.isValidStableBattles(60), true);
  assert.equal(prefs.isValidStableBattles(0), false);
  assert.equal(prefs.isValidStableBattles(1_000_001), false);
});
