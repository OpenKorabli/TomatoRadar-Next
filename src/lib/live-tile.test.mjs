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
const chartUrl = compileModule('./chart.ts', {
  './stats': statsUrl,
  './i18n': i18nUrl,
  './format': formatUrl,
});

const match = await loadModule('./match.ts');
const liveTile = await loadModule('./live-tile.ts', {
  './match': matchUrl,
  './stats': statsUrl,
  './chart': chartUrl,
});

const REGION = 'asia';

function player(
  name,
  accountId,
  teamId,
  relation = 'ally',
  shipId = '500',
) {
  return { name, accountId, teamId, relation, shipId };
}

function roster(players, overrides = {}) {
  return {
    client: 'wargaming',
    playerName: 'Alpha',
    matchGroup: 'random',
    dateTime: '14.12.2026 21:00:00',
    mapName: 'spaces/s02_Naval_Defense',
    players,
    ...overrides,
  };
}

function done(winRate, overrides = {}) {
  return {
    state: 'done',
    stats: {
      battles: 1000,
      winRate,
      avgDamage: 50000,
      shipBattles: 100,
      shipWinRate: winRate,
      shipAvgDamage: 60000,
      accountId: 'id',
      status: 'ok',
      ...overrides,
    },
  };
}

function errorLookup() {
  return { state: 'error', message: 'timeout' };
}

function lookupsFor(rosterValue, lookupsByAccount, region = REGION) {
  const result = {};
  for (const entry of rosterValue.players) {
    const value = lookupsByAccount[entry.accountId];
    if (value !== undefined) {
      result[match.lookupKey('wargaming', region, entry)] = value;
    }
  }
  return result;
}

function basePlayers() {
  return [
    player('Alpha', '1', 0, 'selfPlayer'),
    player('Bravo', '2', 0, 'ally'),
    player('Charlie', '3', 1, 'enemy'),
  ];
}

test('readiness requires every current human lookup to be terminal', () => {
  const value = roster(basePlayers());
  const all = {
    1: done(55),
    2: errorLookup(),
    3: done(45),
  };

  assert.equal(
    liveTile.liveLookupsSettled(value, lookupsFor(value, all), REGION),
    true,
  );

  const missing = lookupsFor(value, { 1: done(55), 3: done(45) });
  assert.equal(liveTile.liveLookupsSettled(value, missing, REGION), false);

  const loading = lookupsFor(value, {
    ...all,
    2: { state: 'loading' },
  });
  assert.equal(liveTile.liveLookupsSettled(value, loading, REGION), false);
});

test('hidden, unavailable and failed lookups settle without becoming usable data', () => {
  const value = roster([
    player('Alpha', '1', 0, 'selfPlayer'),
    player('Bravo', '2', 0, 'ally'),
    player('Charlie', '3', 0, 'ally'),
    player('Delta', '4', 1, 'enemy'),
  ]);
  const lookups = lookupsFor(value, {
    1: done(60),
    2: done(null, { status: 'hidden', battles: 0, avgDamage: null }),
    3: done(50, { status: 'unavailable', battles: 0 }),
    4: errorLookup(),
  });

  const data = liveTile.liveChartData(
    value,
    lookups,
    {},
    REGION,
    true,
  );
  assert.equal(data.ready, true);
  assert.equal(data.allyMetrics.sample, 1);
  assert.equal(data.allyMetrics.meanWinRate, 60);
  assert.deepEqual(
    data.allies.map((point) => point.row.player.name),
    ['Alpha'],
  );
  assert.equal(data.enemyMetrics.sample, 0);
  assert.equal(data.enemyMetrics.meanWinRate, null);
  assert.deepEqual(data.enemies, []);
});

test('offline, all-unavailable and still-loading sessions never open the chart page', () => {
  const value = roster(basePlayers());
  const usable = lookupsFor(value, {
    1: done(55),
    2: done(50),
    3: done(45),
  });

  assert.equal(
    liveTile.liveChartData(value, usable, {}, REGION, false).ready,
    false,
  );

  const unavailable = lookupsFor(value, {
    1: done(null, { status: 'hidden', battles: 0 }),
    2: done(null, { status: 'unavailable', battles: 0 }),
    3: errorLookup(),
  });
  const missingData = liveTile.liveChartData(
    value,
    unavailable,
    {},
    REGION,
    true,
  );
  assert.equal(missingData.ready, false);
  assert.deepEqual(missingData.allies, []);
  assert.deepEqual(missingData.enemies, []);

  const noSample = lookupsFor(value, {
    1: done(null, { battles: 0 }),
    2: done(null, { battles: 0, shipBattles: 5, shipWinRate: 70 }),
    3: done(null, { battles: 0 }),
  });
  assert.equal(
    liveTile.liveChartData(value, noSample, {}, REGION, true).ready,
    false,
  );

  const loading = lookupsFor(value, {
    ...usable,
    2: { state: 'loading' },
  });
  assert.equal(
    liveTile.liveChartData(value, loading, {}, REGION, true).ready,
    false,
  );
  assert.equal(
    liveTile.liveChartData(value, {}, {}, REGION, true).ready,
    false,
  );
});

test('AI players never request statistics or add a chart point', () => {
  const value = roster([
    player('Alpha', '1', 0, 'selfPlayer'),
    player(':Bot 01', '-101', 0, 'ally'),
    player('Charlie', '3', 1, 'enemy'),
  ]);
  const lookups = lookupsFor(value, {
    1: done(60),
    3: done(40),
  });
  assert.equal(
    liveTile.liveLookupsSettled(value, lookups, REGION),
    true,
  );
  const data = liveTile.liveChartData(value, lookups, {}, REGION, true);
  assert.equal(data.ready, true);
  assert.deepEqual(
    data.allies.map((point) => point.row.player.name),
    ['Alpha'],
  );
  assert.equal(data.allyMetrics.sample, 1);
  assert.equal(data.allyTotal, 2);

  const botsOnly = roster([
    player(':Bot 01', '-101', 0, 'ally'),
    player(':Bot 02', '-102', 1, 'enemy'),
  ]);
  assert.equal(
    liveTile.liveLookupsSettled(botsOnly, {}, REGION),
    false,
  );
  assert.equal(
    liveTile.liveChartData(botsOnly, {}, {}, REGION, true).ready,
    false,
  );
});

test('an unsettled unknown-team human keeps the second page closed', () => {
  const value = roster([
    player('Alpha', '1', 0, 'selfPlayer'),
    player('Charlie', '3', 1, 'enemy'),
    player('Visitor', '9', null, 'unknown'),
  ]);
  const lookups = lookupsFor(value, {
    1: done(60),
    3: done(40),
    9: { state: 'loading' },
  });
  assert.equal(
    liveTile.liveLookupsSettled(value, lookups, REGION),
    false,
  );
  assert.equal(
    liveTile.liveChartData(value, lookups, {}, REGION, true).ready,
    false,
  );
  const settled = lookupsFor(value, {
    1: done(60),
    3: done(40),
    9: errorLookup(),
  });
  assert.equal(
    liveTile.liveLookupsSettled(value, settled, REGION),
    true,
  );
  const data = liveTile.liveChartData(value, settled, {}, REGION, true);
  assert.equal(data.ready, true);
  // The unknown team stays off both team panes even after its lookup settles.
  assert.equal(data.allyMetrics.sample, 1);
  assert.equal(data.enemyMetrics.sample, 1);
});

test('uneven teams keep one honest pane per team with independent means', () => {
  const value = roster([
    player('Alpha', '1', 0, 'selfPlayer'),
    player('Bravo', '2', 0, 'ally'),
    player('Echo', '5', 0, 'ally'),
    player('Charlie', '3', 1, 'enemy'),
  ]);
  const lookups = lookupsFor(value, {
    1: done(60),
    2: done(50),
    5: done(40),
    3: done(55),
  });
  const data = liveTile.liveChartData(value, lookups, {}, REGION, true);
  assert.equal(data.ready, true);
  assert.equal(data.allyTotal, 3);
  assert.equal(data.enemyTotal, 1);
  assert.equal(data.allyMetrics.sample, 3);
  assert.equal(data.allyMetrics.meanWinRate, 50);
  assert.equal(data.enemyMetrics.sample, 1);
  assert.equal(data.enemyMetrics.meanWinRate, 55);
  assert.deepEqual(
    data.allies.map((point) => [point.row.player.name, point.x, point.y]),
    [
      ['Alpha', 0, 60],
      ['Bravo', 0.5, 50],
      ['Echo', 1, 40],
    ],
  );
  assert.equal(data.enemies.length, 1);
  assert.equal(data.enemies[0].x, 0.5);
  assert.equal(data.enemies[0].y, 55);
});

test('account metric ignores ship-only statistics and missing rates', () => {
  const value = roster(basePlayers());
  const lookups = lookupsFor(value, {
    1: done(null, {
      battles: 0,
      winRate: null,
      avgDamage: null,
      shipBattles: 25,
      shipWinRate: 70,
      shipAvgDamage: 80000,
    }),
    2: done(null, {
      battles: 10,
      winRate: null,
      avgDamage: null,
      shipBattles: 10,
      shipWinRate: 65,
      shipAvgDamage: 70000,
    }),
    3: done(45),
  });
  const data = liveTile.liveChartData(value, lookups, {}, REGION, true);
  assert.equal(data.ready, true);
  assert.equal(data.allyMetrics.sample, 0);
  assert.equal(data.allyMetrics.meanWinRate, null);
  assert.deepEqual(data.allies, []);
  assert.equal(data.enemyMetrics.meanWinRate, 45);
  // The ship metric remains available to callers that ask for it.
  const ship = liveTile.liveChartData(
    value,
    lookups,
    {},
    REGION,
    true,
    'ship',
  );
  assert.equal(ship.allyMetrics.sample, 2);
  assert.equal(ship.enemyMetrics.sample, 1);
});
