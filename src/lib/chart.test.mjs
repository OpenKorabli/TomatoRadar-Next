import assert from 'node:assert/strict';
import test from 'node:test';

import { compileModule, loadModule } from './test-loader.mjs';

const matchUrl = compileModule('./match.ts');
const messagesUrl = compileModule('./messages.ts');
const i18nUrl = compileModule('./i18n.ts', { './messages': messagesUrl });
const shipNamesUrl = compileModule('./ship-names.ts');
const gradeUrl = compileModule('./grade.ts');
const statsUrl = compileModule('./stats.ts', {
  './match': matchUrl,
  './i18n': i18nUrl,
  './ship-names': shipNamesUrl,
  './grade': gradeUrl,
});
const formatUrl = compileModule('./format.ts', {
  './stats': statsUrl,
  './i18n': i18nUrl,
});
const chart = await loadModule('./chart.ts', {
  './stats': statsUrl,
  './i18n': i18nUrl,
  './format': formatUrl,
});

function statsValue(overrides = {}) {
  return {
    battles: 1000,
    winRate: 50,
    avgDamage: 50000,
    shipBattles: 100,
    shipWinRate: 55,
    shipAvgDamage: 60000,
    status: 'ok',
    ...overrides,
  };
}

function row(name, rate, options = {}) {
  const ship = options.ship ?? { name: '测试舰', class: '巡洋舰', tier: 9 };
  return {
    player: {
      name,
      accountId: options.accountId ?? name,
      teamId: 0,
      relation: 'ally',
      shipId: '500',
    },
    index: options.index ?? 0,
    key: `${options.index ?? 0}-${name}`,
    lookup:
      options.lookup === undefined
        ? { state: 'done', stats: statsValue({ winRate: rate }) }
        : options.lookup,
    ship: options.ship === null ? null : ship,
    self: false,
    bot: options.bot ?? false,
  };
}

function names(points) {
  return points.map((point) => point.row.player.name);
}

test('both teams sort independently with a shared normalized rank axis', () => {
  const allies = [
    row('A', 45, { index: 0 }),
    row('B', 60, { index: 1 }),
    row('C', 50, { index: 2 }),
  ];
  const enemies = [row('D', 40), row('E', 55)];

  const descending = chart.linePlot(allies, 'account', 'desc');
  assert.deepEqual(names(descending), ['B', 'C', 'A']);
  assert.deepEqual(descending.map((point) => point.x), [0, 0.5, 1]);
  assert.deepEqual(descending.map((point) => point.y), [60, 50, 45]);

  const ascending = chart.linePlot(allies, 'account', 'asc');
  assert.deepEqual(names(ascending), ['A', 'C', 'B']);
  assert.deepEqual(ascending.map((point) => point.y), [45, 50, 60]);

  const enemyLine = chart.linePlot(enemies, 'account', 'desc');
  assert.deepEqual(names(enemyLine), ['E', 'D']);
  assert.deepEqual(enemyLine.map((point) => point.x), [0, 1]);
});

test('a singleton line is centered and invalid rates never plot', () => {
  const single = chart.linePlot([row('Solo', 57)], 'account', 'desc');
  assert.deepEqual(single.map((point) => point.x), [0.5]);
  assert.deepEqual(single.map((point) => point.y), [57]);

  const filtered = chart.linePlot(
    [
      row('Good', 50),
      row('Hidden', 0, { lookup: { state: 'done', stats: statsValue({ status: 'hidden' }) } }),
      row('Error', 0, { lookup: { state: 'error', message: 'x' } }),
      row('Bot', 90, { bot: true }),
    ],
    'account',
    'desc',
  );
  assert.deepEqual(names(filtered), ['Good']);
  assert.deepEqual(chart.linePlot([], 'account', 'desc'), []);
});

test('grouped bars follow all four legacy orderings', () => {
  const rows = [
    row('D8', 50, { ship: { name: 'D', class: '驱逐舰', tier: 8 } }),
    row('C9', 45, { ship: { name: 'C', class: '巡洋舰', tier: 9 } }),
    row('B10', 60, { ship: { name: 'B', class: '战列舰', tier: 10 } }),
    row('B9', 52, { ship: { name: 'B', class: '战列舰', tier: 9 } }),
    row('B9-high', 55, { ship: { name: 'B', class: '战列舰', tier: 9 } }),
  ];

  assert.deepEqual(names(chart.barPlot(rows, 'account', 'classTier').points), [
    'D8',
    'C9',
    'B10',
    'B9-high',
    'B9',
  ]);
  assert.deepEqual(names(chart.barPlot(rows, 'account', 'tierClass').points), [
    'B10',
    'C9',
    'B9-high',
    'B9',
    'D8',
  ]);
  assert.deepEqual(names(chart.barPlot(rows, 'account', 'class').points), [
    'D8',
    'C9',
    'B10',
    'B9-high',
    'B9',
  ]);
  assert.deepEqual(names(chart.barPlot(rows, 'account', 'tier').points), [
    'B10',
    'B9-high',
    'B9',
    'C9',
    'D8',
  ]);

  const groupPlot = chart.barPlot(rows, 'account', 'classTier');
  assert.equal(groupPlot.slots, 5);
  assert.deepEqual(
    groupPlot.points.map((point) => point.x),
    [0, 1, 2, 3, 4],
  );
  assert.deepEqual(
    groupPlot.groups.map((group) => group.label),
    ['驱逐舰 VIII', '巡洋舰 IX', '战列舰 X', '战列舰 IX'],
  );
  assert.deepEqual(
    groupPlot.groups.map((group) => [group.start, group.end]),
    [
      [0, 0],
      [1, 1],
      [2, 2],
      [3, 4],
    ],
  );
});

test('localized bar labels never change grouping or ordering', () => {
  const rows = [
    row('D8', 50, { ship: { name: 'D', class: '驱逐舰', tier: 8 } }),
    row('C9', 45, { ship: { name: 'C', class: '巡洋舰', tier: 9 } }),
    row('B10', 60, { ship: { name: 'B', class: '战列舰', tier: 10 } }),
  ];
  const english = chart.barPlot(rows, 'account', 'classTier', 'en');
  const german = chart.barPlot(rows, 'account', 'classTier', 'de');
  assert.deepEqual(names(english.points), ['D8', 'C9', 'B10']);
  assert.deepEqual(names(german.points), ['D8', 'C9', 'B10']);
  assert.deepEqual(english.groups.map((group) => group.label), [
    'Destroyer VIII',
    'Cruiser IX',
    'Battleship X',
  ]);
  assert.deepEqual(german.groups.map((group) => group.label), [
    'Zerstörer VIII',
    'Kreuzer IX',
    'Schlachtschiff X',
  ]);
  assert.deepEqual(
    english.groups.map((group) => group.key),
    german.groups.map((group) => group.key),
  );
  assert.equal(
    chart.barPlot(rows, 'account', 'tier', 'ja').groups[0].label,
    'Tier X',
  );
  assert.deepEqual(
    chart
      .barPlot(rows, 'account', 'classTier', 'ru', 'en')
      .groups.map((group) => group.label),
    ['Эсминец VIII', 'Крейсер IX', 'Линкор X'],
    'class terms follow the game language',
  );
  assert.equal(
    chart.barPlot(rows, 'account', 'tier', 'ru', 'en').groups[0].label,
    'Tier X',
    'tier wording stays in the interface language',
  );
});

test('distribution domain pads by 30 percent and clamps to percentages', () => {
  assert.deepEqual(chart.kdeDomain([row('A', 40)], [row('B', 60)], 'account'), [
    34, 66,
  ]);
  assert.deepEqual(chart.kdeDomain([row('A', 2)], [row('B', 98)], 'account'), [
    0, 100,
  ]);
  assert.deepEqual(chart.kdeDomain([row('A', 50)], [], 'account'), [45, 55]);
  assert.deepEqual(chart.kdeDomain([], [], 'account'), [0, 100]);
});

test('Gaussian density uses a 2.5 point bandwidth and stays finite', () => {
  const curve = chart.gaussianKde([50], [0, 100], 2.5, 100);
  assert.equal(curve.length, 100);
  assert.equal(curve[0].x, 0);
  assert.equal(curve[curve.length - 1].x, 100);
  for (const point of curve) {
    assert.ok(Number.isFinite(point.x));
    assert.ok(Number.isFinite(point.y));
    assert.ok(point.y >= 0);
  }
  const peak = curve.reduce((best, point) => (point.y > best.y ? point : best));
  assert.ok(Math.abs(peak.x - 50) < 1.01);
  assert.ok(Math.abs(peak.y - 1 / (Math.sqrt(2 * Math.PI) * 2.5)) < 5e-3);

  const narrow = chart.gaussianKde([50], [0, 100], 1, 100);
  const wide = chart.gaussianKde([50], [0, 100], 5, 100);
  const maxY = (points) => Math.max(...points.map((point) => point.y));
  assert.ok(maxY(narrow) > maxY(wide));
});

test('unequal and empty distributions produce no NaNs', () => {
  const plot = chart.kdePlot(
    [row('A', 0)],
    [row('B', 50), row('C', 51), row('D', 52)],
    'account',
  );
  assert.deepEqual(plot.domain, [0, 67.6]);
  assert.equal(plot.allies.length, 100);
  assert.equal(plot.enemies.length, 100);
  assert.ok(plot.maxY > 0);
  for (const point of [...plot.allies, ...plot.enemies]) {
    assert.ok(Number.isFinite(point.y));
  }

  const empty = chart.kdePlot([], [], 'account');
  assert.deepEqual(empty.allies, []);
  assert.deepEqual(empty.enemies, []);
  assert.equal(empty.maxY, 0);
  assert.deepEqual(empty.domain, [0, 100]);
});

test('axis ticks are percentage based', () => {
  assert.deepEqual(chart.percentTicks(), [0, 25, 50, 75, 100]);
  assert.deepEqual(chart.linearTicks([34, 66], 4).map((tick) => Number(tick.toFixed(2))), [
    34, 44.67, 55.33, 66,
 ]);
});

test('line axes use clean rounded percentage ticks', () => {
  const domain = chart.nicePercentDomain([41.3, 64.7]);
  assert.deepEqual(domain, [30, 70]);
  assert.deepEqual(chart.percentAxisTicks(domain), [30, 40, 50, 60, 70]);

  const narrow = chart.nicePercentDomain([55]);
  assert.deepEqual(narrow, [53, 57]);
  const ticks = chart.percentAxisTicks(narrow);
  assert.deepEqual(ticks, [53, 54, 55, 56, 57]);
  for (const tick of ticks) {
    assert.ok(Number.isInteger(tick));
    assert.ok(tick >= 0 && tick <= 100);
  }
});
