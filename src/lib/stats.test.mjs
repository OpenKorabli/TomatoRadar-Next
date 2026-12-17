import assert from 'node:assert/strict';
import test from 'node:test';

import { compileModule, loadModule } from './test-loader.mjs';

const matchUrl = compileModule('./match.ts');
const match = await import(matchUrl);
const messagesUrl = compileModule('./messages.ts');
const i18nUrl = compileModule('./i18n.ts', { './messages': messagesUrl });
const shipNamesUrl = compileModule('./ship-names.ts');
const gradeUrl = compileModule('./grade.ts');
const stats = await loadModule('./stats.ts', {
  './match': matchUrl,
  './i18n': i18nUrl,
  './ship-names': shipNamesUrl,
  './grade': gradeUrl,
});
const grade = await import(gradeUrl);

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

function done(overrides = {}) {
  return { state: 'done', stats: statsValue(overrides) };
}

function row(overrides = {}) {
  const name = overrides.name ?? 'Player';
  const accountId = overrides.accountId ?? '1001';
  return {
    player: {
      name,
      accountId,
      teamId: 0,
      relation: 'ally',
      shipId: '500',
    },
    index: overrides.index ?? 0,
    key: `${overrides.index ?? 0}-${name}`,
    lookup: overrides.lookup,
    ship: overrides.ship ?? null,
    self: overrides.self ?? false,
    bot: overrides.bot ?? false,
  };
}

function ship(name, className, tier) {
  return { name, class: className, tier };
}

test('only public human rates with usable battles are valid', () => {
  const account = (lookup) => stats.metricRate(row({ lookup }), 'account');
  assert.equal(account(done({ winRate: 0, battles: 20 })), 0, '0% stays valid');
  assert.equal(account(done({ winRate: 50 })), 50);
  assert.equal(account(done({ winRate: null })), null);
  assert.equal(account(done({ winRate: 120 })), null);
  assert.equal(account(done({ battles: 0, winRate: 0 })), null);
  assert.equal(account(done({ status: 'hidden' })), null);
  assert.equal(account(done({ status: 'unavailable' })), null);
  assert.equal(account({ state: 'loading' }), null);
  assert.equal(account({ state: 'error', message: 'offline' }), null);
  assert.equal(account(undefined), null);
  assert.equal(
    stats.metricRate(row({ lookup: done({ winRate: 90 }), bot: true }), 'account'),
    null,
    'AI players are excluded even when a lookup exists',
  );

  const ships = (lookup, bot = false) =>
    stats.metricRate(row({ lookup, bot }), 'ship');
  assert.equal(ships(done({ shipWinRate: 0, shipBattles: 5 })), 0);
  assert.equal(ships(done({ shipWinRate: null })), null);
  assert.equal(ships(done({ shipBattles: 0, shipWinRate: 0 })), null);
  assert.equal(ships(done({ shipBattles: null, shipWinRate: 50 })), null);
});

test('team means use one valid sample for rate and battles', () => {
  const rows = [
    row({ name: 'A', lookup: done({ winRate: 40, battles: 100 }), index: 0 }),
    row({ name: 'B', lookup: done({ winRate: 60, battles: 300 }), index: 1 }),
    row({ name: 'C', lookup: done({ winRate: 0, battles: 50 }), index: 2 }),
    row({ name: 'Hidden', lookup: done({ status: 'hidden', battles: 900 }), index: 3 }),
    row({ name: 'Bot', bot: true, lookup: done({ winRate: 80, battles: 500 }), index: 4 }),
    row({ name: 'Loading', lookup: { state: 'loading' }, index: 5 }),
  ];
  const metrics = stats.teamMetrics(rows, 'account');
  assert.equal(metrics.sample, 3);
  assert.ok(Math.abs(metrics.meanWinRate - 100 / 3) < 1e-9);
  assert.ok(Math.abs(metrics.meanBattles - 150) < 1e-9);
  assert.deepEqual(stats.teamMetrics([], 'account'), {
    sample: 0,
    meanWinRate: null,
    meanBattles: null,
  });
});

test('account/ship pivot swaps every metric', () => {
  const player = row({
    lookup: done({
      winRate: 52,
      battles: 1200,
      avgDamage: 41000,
      shipWinRate: 58,
      shipBattles: 88,
      shipAvgDamage: 72000,
    }),
  });
  assert.equal(stats.metricRate(player, 'account'), 52);
  assert.equal(stats.metricRate(player, 'ship'), 58);
  assert.equal(stats.metricBattles(player, 'account'), 1200);
  assert.equal(stats.metricBattles(player, 'ship'), 88);
  assert.equal(stats.metricDamage(player, 'account'), 41000);
  assert.equal(stats.metricDamage(player, 'ship'), 72000);
});

test('sorting covers both metric sets and keeps missing values last', () => {
  const players = [
    row({
      name: 'A',
      index: 0,
      lookup: done({ winRate: 40, battles: 900, shipWinRate: 70, shipBattles: 90 }),
    }),
    row({
      name: 'B',
      index: 1,
      lookup: done({ winRate: 60, battles: 300, shipWinRate: 30, shipBattles: 30 }),
    }),
    row({
      name: 'C',
      index: 2,
      lookup: done({ winRate: 50, battles: 50, shipWinRate: 50, shipBattles: 5 }),
    }),
  ];
  const names = (rows) => rows.map((entry) => entry.player.name);

  assert.deepEqual(
    names(stats.sortRows(players, { key: 'winRate', direction: 'desc' }, 'account')),
    ['B', 'C', 'A'],
  );
  assert.deepEqual(
    names(stats.sortRows(players, { key: 'winRate', direction: 'asc' }, 'ship')),
    ['B', 'C', 'A'],
  );
  assert.deepEqual(
    names(stats.sortRows(players, { key: 'battles', direction: 'asc' }, 'account')),
    ['C', 'B', 'A'],
  );
  assert.deepEqual(
    names(stats.sortRows(players, { key: 'battles', direction: 'asc' }, 'ship')),
    ['C', 'B', 'A'].reverse().reverse(),
  );

  const unknown = row({ name: 'Z', index: 3 });
  const withUnknown = [...players, unknown];
  for (const metric of ['account', 'ship']) {
    for (const direction of ['asc', 'desc']) {
      const sorted = stats.sortRows(
        withUnknown,
        { key: 'winRate', direction },
        metric,
      );
      assert.equal(sorted[sorted.length - 1].player.name, 'Z');
      assert.equal(sorted.length, 4, 'sorting never drops a row');
    }
  }
});

test('ship sorting uses class, tier and missing ships stay visible', () => {
  const rows = [
    row({ name: 'Battleship', ship: ship('A', '战列舰', 10), index: 0, lookup: done() }),
    row({ name: 'Destroyer', ship: ship('B', '驱逐舰', 8), index: 1, lookup: done() }),
    row({ name: 'Unknown', ship: null, index: 2, lookup: done() }),
  ];
  const sorted = stats.sortRows(
    rows,
    { key: 'ship', direction: 'asc' },
    'account',
  );
  assert.deepEqual(
    sorted.map((entry) => entry.player.name),
    ['Battleship', 'Destroyer', 'Unknown'],
  );
  const reversed = stats.sortRows(
    rows,
    { key: 'ship', direction: 'desc' },
    'account',
  );
  assert.equal(reversed[reversed.length - 1].player.name, 'Unknown');
});

test('ship sorting follows the active interface names', () => {
  const rows = [
    row({
      name: 'A',
      ship: {
        name: '阿尔法',
        class: '巡洋舰',
        tier: 10,
        names: { 'zh-CN': '阿尔法', 'zh-TW': '阿爾法', en: 'Zulu' },
      },
      index: 0,
      lookup: done(),
    }),
    row({
      name: 'B',
      ship: {
        name: '祖鲁',
        class: '巡洋舰',
        tier: 10,
        names: { 'zh-CN': '祖鲁', 'zh-TW': '祖魯', en: 'Alpha' },
      },
      index: 1,
      lookup: done(),
    }),
  ];
  const sorted = (locale) =>
    stats
      .sortRows(rows, { key: 'ship', direction: 'asc' }, 'account', locale)
      .map((entry) => entry.player.name);

  assert.deepEqual(sorted('en'), ['B', 'A'], 'English names decide the order');
  assert.deepEqual(sorted('de'), ['B', 'A'], 'German falls back to English');
  assert.deepEqual(sorted('zh-CN'), ['A', 'B']);
  assert.deepEqual(sorted('zh-TW'), ['A', 'B']);
  assert.deepEqual(sorted('ru'), ['B', 'A'], 'Russian falls back to English');
});

test('every column cycles through its initial direction, opposite and default', () => {
  const initial = {
    player: 'asc',
    ship: 'asc',
    battles: 'desc',
    winRate: 'desc',
    avgDamage: 'desc',
  };
  for (const [key, first] of Object.entries(initial)) {
    const start = { key: 'default', direction: 'desc' };
    const once = stats.nextSortState(start, key);
    assert.deepEqual(once, { key, direction: first }, `${key} first`);
    const twice = stats.nextSortState(once, key);
    assert.deepEqual(
      twice,
      { key, direction: first === 'asc' ? 'desc' : 'asc' },
      `${key} second`,
    );
    const three = stats.nextSortState(twice, key);
    assert.deepEqual(three, { key: 'default', direction: 'desc' }, `${key} reset`);
    assert.deepEqual(
      stats.nextSortState(three, key),
      { key, direction: first },
      `${key} restarts`,
    );
    assert.deepEqual(
      stats.nextSortState(twice, key === 'player' ? 'ship' : 'player'),
      {
        key: key === 'player' ? 'ship' : 'player',
        direction: 'asc',
      },
      `${key} switching column restarts`,
    );
    assert.deepEqual(
      stats.nextSortState(twice, key === 'battles' ? 'avgDamage' : 'battles'),
      {
        key: key === 'battles' ? 'avgDamage' : 'battles',
        direction: 'desc',
      },
      `${key} switching to a statistic restarts`,
    );
  }
});

test('all statistic, player and ship columns keep missing values last', () => {
  const names = (rows) => rows.map((entry) => entry.player.name);
  const rows = [
    row({
      name: 'Alpha',
      index: 0,
      lookup: done({ battles: 300, winRate: 60, avgDamage: 70000 }),
      ship: { name: 'Alpha', class: '巡洋舰', tier: 10 },
    }),
    row({
      name: 'Bravo',
      index: 1,
      lookup: done({ battles: 100, winRate: 40, avgDamage: 30000 }),
      ship: { name: 'Bravo', class: '驱逐舰', tier: 8 },
    }),
    row({
      name: 'Charlie',
      index: 2,
      lookup: done({ battles: 500, winRate: 50, avgDamage: 50000 }),
      ship: { name: 'Charlie', class: '战列舰', tier: 9 },
    }),
    row({ name: 'Missing', index: 3, lookup: done({ status: 'hidden' }) }),
    row({ name: 'Partial', index: 4, lookup: done({ avgDamage: null }) }),
  ];

  for (const metric of ['account', 'ship']) {
    for (const key of ['battles', 'winRate', 'avgDamage']) {
      for (const direction of ['asc', 'desc']) {
        const sorted = stats.sortRows(rows, { key, direction }, metric);
        assert.equal(sorted.length, rows.length, `${metric} ${key} keeps rows`);
        const valueOf = (entry) =>
          ({
            battles: stats.metricBattles(entry, metric),
            winRate: stats.metricRate(entry, metric),
            avgDamage: stats.metricDamage(entry, metric),
          })[key];
        const knownCount = sorted.filter((entry) => valueOf(entry) !== null).length;
        assert.ok(knownCount >= 3, `${metric} ${key} keeps known rows`);
        assert.ok(
          sorted
            .slice(0, knownCount)
            .every((entry) => valueOf(entry) !== null),
          `${metric} ${key} ${direction} puts known rows first`,
        );
        assert.ok(
          sorted
            .slice(knownCount)
            .every((entry) => valueOf(entry) === null),
          `${metric} ${key} ${direction} keeps missing values last`,
        );
      }
    }
  }

  assert.deepEqual(
    names(stats.sortRows(rows, { key: 'player', direction: 'asc' }, 'account')),
    ['Alpha', 'Bravo', 'Charlie', 'Missing', 'Partial'],
  );
  assert.deepEqual(
    names(stats.sortRows(rows, { key: 'player', direction: 'desc' }, 'account')),
    ['Partial', 'Missing', 'Charlie', 'Bravo', 'Alpha'],
  );
  for (const direction of ['asc', 'desc']) {
    const sorted = names(
      stats.sortRows(rows, { key: 'ship', direction }, 'account'),
    );
    assert.deepEqual(
      sorted.slice(3).sort(),
      ['Missing', 'Partial'],
      `missing ships stay after known ships (${direction})`,
    );
  }
});

test('Russian ship sorting follows the Russian names', () => {
  const rows = [
    row({
      name: 'A',
      index: 0,
      ship: {
        name: 'Альфа',
        class: '巡洋舰',
        tier: 10,
        names: { ru: 'Альфа', en: 'Zulu' },
      },
      lookup: done(),
    }),
    row({
      name: 'B',
      index: 1,
      ship: {
        name: 'Якорь',
        class: '巡洋舰',
        tier: 10,
        names: { ru: 'Якорь', en: 'Alpha' },
      },
      lookup: done(),
    }),
  ];
  const sorted = (locale) =>
    stats
      .sortRows(rows, { key: 'ship', direction: 'asc' }, 'account', locale)
      .map((entry) => entry.player.name);
  assert.deepEqual(sorted('ru'), ['A', 'B']);
  assert.deepEqual(sorted('en'), ['B', 'A']);
});

test('default sorting keeps humans stable before AI without mutating input', () => {
  const names = (rows) => rows.map((entry) => entry.player.name);
  const interleaved = [
    row({ name: 'Human One', index: 0 }),
    row({ name: 'AI One', index: 1, bot: true }),
    row({ name: 'Human Two', index: 2, lookup: done({ status: 'hidden' }) }),
    row({ name: 'AI Two', index: 3, bot: true }),
    row({ name: 'Human Three', index: 4, lookup: undefined }),
  ];
  const originalNames = names(interleaved);
  const originalRows = [...interleaved];

  for (const metric of ['account', 'ship']) {
    for (const direction of ['asc', 'desc']) {
      const sorted = stats.sortRows(
        interleaved,
        { key: 'default', direction },
        metric,
      );
      assert.deepEqual(names(sorted), [
        'Human One',
        'Human Two',
        'Human Three',
        'AI One',
        'AI Two',
      ]);
      assert.deepEqual(
        sorted.map((entry) => entry.key),
        ['0-Human One', '2-Human Two', '4-Human Three', '1-AI One', '3-AI Two'],
      );
      assert.deepEqual(names(interleaved), originalNames, 'input order is untouched');
      assert.deepEqual(interleaved, originalRows, 'rows are never rewritten');
    }
  }

  const allAi = [
    row({ name: 'AI First', index: 0, bot: true }),
    row({ name: 'AI Second', index: 1, bot: true }),
  ];
  assert.deepEqual(
    names(stats.sortRows(allAi, { key: 'default', direction: 'desc' }, 'account')),
    ['AI First', 'AI Second'],
  );

  const offline = [
    row({ name: 'Offline Human', index: 0, lookup: undefined }),
    row({ name: 'Offline AI', index: 1, bot: true }),
    row({ name: 'Second Human', index: 2, lookup: undefined }),
  ];
  assert.deepEqual(
    names(stats.sortRows(offline, { key: 'default', direction: 'desc' }, 'account')),
    ['Offline Human', 'Second Human', 'Offline AI'],
  );

  const grown = [
    ...interleaved,
    row({ name: 'Live Human', index: 5 }),
  ];
  assert.deepEqual(
    names(stats.sortRows(grown, { key: 'default', direction: 'desc' }, 'ship')),
    [
      'Human One',
      'Human Two',
      'Human Three',
      'Live Human',
      'AI One',
      'AI Two',
    ],
  );
});

test('default sorting follows in-game ship class order and descending tier within humans and AI', () => {
  const names = (rows) => rows.map((entry) => entry.player.name);
  const roster = [
    row({ name: 'UnknownShip', index: 0, ship: null }),
    row({ name: 'Aux9', index: 1, ship: ship('Aux', '辅助舰', 9) }),
    row({ name: 'BotCV', index: 2, bot: true, ship: ship('CV', '航空母舰', 10) }),
    row({ name: 'Sub8', index: 3, ship: ship('SS', '潜艇', 8) }),
    row({ name: 'DD9', index: 4, ship: ship('DD9', '驱逐舰', 9) }),
    row({ name: 'CA10b', index: 5, ship: ship('CA10b', '巡洋舰', 10) }),
    row({ name: 'BB9', index: 6, ship: ship('BB9', '战列舰', 9) }),
    row({ name: 'BotBB', index: 7, bot: true, ship: ship('BB', '战列舰', 10) }),
    row({ name: 'CA10a', index: 8, ship: ship('CA10a', '巡洋舰', 10) }),
    row({ name: 'BB10', index: 9, ship: ship('BB10', '战列舰', 10) }),
    row({ name: 'DD10', index: 10, ship: ship('DD10', '驱逐舰', 10) }),
    row({ name: 'CV10', index: 11, ship: ship('CV10', '航空母舰', 10) }),
    row({ name: 'UnknownClass', index: 12, ship: ship('Weird', 'Custom', 11) }),
  ];
  const snapshot = names(roster);

  const sorted = stats.sortRows(
    roster,
    { key: 'default', direction: 'desc' },
    'account',
  );
  assert.deepEqual(names(sorted), [
    'CV10',
    'BB10',
    'BB9',
    'CA10b',
    'CA10a',
    'DD10',
    'DD9',
    'Sub8',
    'Aux9',
    'UnknownClass',
    'UnknownShip',
    'BotCV',
    'BotBB',
  ]);
  assert.deepEqual(names(roster), snapshot, 'input order stays untouched');
});

test('explicit sorts keep their own ordering after the default AI rule', () => {
  const names = (rows) => rows.map((entry) => entry.player.name);
  const rows = [
    row({
      name: 'Charlie',
      index: 0,
      lookup: done({ winRate: 50, battles: 100 }),
    }),
    row({ name: 'Alpha', index: 1, bot: true }),
    row({
      name: 'Bravo',
      index: 2,
      lookup: done({ winRate: 70, battles: 300 }),
    }),
    row({
      name: 'Delta',
      index: 3,
      lookup: done({ winRate: 70, battles: 50 }),
    }),
    row({ name: 'Zulu', index: 4, bot: true }),
  ];
  const sort = (key, direction) =>
    names(stats.sortRows(rows, { key, direction }, 'account'));

  assert.deepEqual(sort('default', 'desc'), [
    'Charlie',
    'Bravo',
    'Delta',
    'Alpha',
    'Zulu',
  ]);
  assert.deepEqual(sort('player', 'asc'), [
    'Alpha',
    'Bravo',
    'Charlie',
    'Delta',
    'Zulu',
  ]);
  assert.deepEqual(sort('player', 'desc'), [
    'Zulu',
    'Delta',
    'Charlie',
    'Bravo',
    'Alpha',
  ]);
  assert.deepEqual(sort('winRate', 'desc'), [
    'Bravo',
    'Delta',
    'Charlie',
    'Alpha',
    'Zulu',
  ]);
  assert.deepEqual(sort('winRate', 'asc'), [
    'Charlie',
    'Bravo',
    'Delta',
    'Alpha',
    'Zulu',
  ]);
  assert.deepEqual(sort('battles', 'desc'), [
    'Bravo',
    'Charlie',
    'Delta',
    'Alpha',
    'Zulu',
  ]);
  assert.deepEqual(sort('battles', 'asc'), [
    'Delta',
    'Charlie',
    'Bravo',
    'Alpha',
    'Zulu',
  ]);
});

test('buildRows marks self, bots and catalog lookups', () => {
  const players = [
    {
      name: 'SelfPlayer',
      accountId: '1001',
      teamId: 0,
      relation: 'selfPlayer',
      shipId: '500',
    },
    {
      name: ':Bot',
      accountId: null,
      teamId: 0,
      relation: 'ally',
      shipId: null,
    },
  ];
  const roster = {
    client: 'wargaming',
    playerName: 'SelfPlayer',
    matchGroup: 'pvp',
    dateTime: null,
    mapName: null,
    players,
  };
  const context = {
    client: 'wargaming',
    region: 'asia',
    roster,
    lookups: {
      [match.lookupKey('wargaming', 'asia', players[0])]: done({ winRate: 44 }),
    },
    catalog: { '500': ship('测试舰', '巡洋舰', 7) },
  };
  const rows = stats.buildRows(players, context);
  assert.equal(rows[0].self, true);
  assert.equal(rows[0].ship.name, '测试舰');
  assert.equal(stats.metricRate(rows[0], 'account'), 44);
  assert.equal(rows[1].bot, true);
  assert.equal(rows[1].ship, null);
});

test('row status keeps offline, hidden, unavailable, error and bot apart', () => {
  assert.equal(stats.rowStatus(row({ lookup: done() }), false), 'offline');
  assert.equal(stats.rowStatus(row({ lookup: done() }), true), 'ok');
  assert.equal(stats.rowStatus(row({ bot: true }), true), 'bot');
  assert.equal(
    stats.rowStatus(row({ lookup: { state: 'error', message: 'x' } }), true),
    'error',
  );
  assert.equal(stats.rowStatus(row({ lookup: done({ status: 'hidden' }) }), true), 'hidden');
  assert.equal(
    stats.rowStatus(row({ lookup: done({ status: 'unavailable' }) }), true),
    'unavailable',
  );
  assert.equal(stats.rowStatus(row({ lookup: undefined }), true), 'loading');
  assert.equal(stats.statusNote('offline'), '离线');
  assert.equal(stats.statusNote('ok'), '');
});

test('row bars mirror the active win-rate tone and keep empty states honest', () => {
  const dark = { theme: 'dark', fade: true, stable: 2000 };
  const fullGreen = grade.gradePalette('dark').green;
  const fullRed = grade.gradePalette('dark').red;

  const good = row({ lookup: done({ winRate: 55, battles: 2000 }) });
  assert.equal(stats.rowBarColor(good, 'ok', 'account', dark), fullGreen);
  assert.equal(
    stats.rowBarColor(good, 'ok', 'account', { ...dark, fade: false }),
    fullGreen,
  );

  const zero = row({ lookup: done({ winRate: 0, battles: 2000 }) });
  assert.equal(stats.rowBarColor(zero, 'ok', 'account', dark), fullRed);
  const zeroSmall = row({ lookup: done({ winRate: 0, battles: 100 }) });
  assert.equal(
    stats.rowBarColor(zeroSmall, 'ok', 'account', dark),
    grade.winRateTone(0, 100, dark),
  );

  const small = row({ lookup: done({ winRate: 55, battles: 100 }) });
  assert.equal(
    stats.rowBarColor(small, 'ok', 'account', dark),
    grade.winRateTone(55, 100, dark),
  );
  assert.notEqual(stats.rowBarColor(small, 'ok', 'account', dark), fullGreen);

  const noAccountBattles = row({ lookup: done({ battles: 0, winRate: 0 }) });
  assert.equal(
    stats.rowBarColor(noAccountBattles, 'ok', 'account', dark),
    stats.NO_RECORD_BAR,
  );
  const noShipBattles = row({
    lookup: done({ shipBattles: 0, shipWinRate: 0 }),
  });
  assert.equal(
    stats.rowBarColor(noShipBattles, 'ok', 'ship', dark),
    stats.NO_RECORD_BAR,
  );
  const unavailable = row({ lookup: done({ status: 'unavailable' }) });
  assert.equal(
    stats.rowBarColor(unavailable, 'unavailable', 'account', dark),
    stats.NO_RECORD_BAR,
  );

  for (const status of ['bot', 'hidden', 'error', 'offline', 'loading']) {
    assert.equal(
      stats.rowBarColor(row({}), status, 'account', dark),
      stats.MUTED_BAR.dark,
      status,
    );
    assert.equal(
      stats.rowBarColor(row({}), status, 'account', { ...dark, theme: 'light' }),
      stats.MUTED_BAR.light,
      status,
    );
  }
  assert.equal(stats.NO_RECORD_BAR, 'rgb(255, 255, 255)');
  assert.notEqual(stats.MUTED_BAR.dark, stats.NO_RECORD_BAR);
  assert.notEqual(stats.MUTED_BAR.light, stats.NO_RECORD_BAR);
});
