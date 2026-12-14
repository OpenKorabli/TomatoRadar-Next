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
const profile = await loadModule('./profile.ts', {
  './match': matchUrl,
  './stats': statsUrl,
});

function statsValue(overrides = {}) {
  return {
    battles: 1000,
    winRate: 50,
    avgDamage: 50000,
    shipBattles: 100,
    shipWinRate: 55,
    shipAvgDamage: 60000,
    accountId: '1001',
    status: 'ok',
    ...overrides,
  };
}

function done(overrides = {}) {
  return { state: 'done', stats: statsValue(overrides) };
}

function row(overrides = {}) {
  const name = overrides.name ?? 'Player';
  return {
    player: {
      name,
      accountId: overrides.accountId === undefined ? '1001' : overrides.accountId,
      teamId: 0,
      relation: 'ally',
      shipId: '500',
    },
    index: 0,
    key: `0-${name}`,
    lookup: overrides.lookup,
    ship:
      overrides.ship === undefined
        ? { name: '测试舰', class: '巡洋舰', tier: 9 }
        : overrides.ship,
    self: false,
    bot: overrides.bot ?? false,
  };
}

test('account ids are positive bounded decimal strings only', () => {
  assert.equal(profile.validAccountId('1'), '1');
  assert.equal(profile.validAccountId('3542328112'), '3542328112');
  assert.equal(profile.validAccountId('12345678901234567890'), '12345678901234567890');
  for (const value of [
    '',
    '0',
    '000',
    '-1',
    '+1',
    '12a',
    '1.5',
    '1e3',
    ' 1',
    '1 ',
    '١٢٣',
    '123456789012345678901',
    null,
    undefined,
  ]) {
    assert.equal(profile.validAccountId(value), null, JSON.stringify(value));
  }
});

test('a replay id wins and a completed lookup can resolve a nickname', () => {
  assert.equal(
    profile.resolvedAccountId(
      row({ accountId: '1001', lookup: done({ accountId: '9999' }) }),
    ),
    '1001',
    'the replay id is used directly',
  );
  assert.equal(
    profile.resolvedAccountId(
      row({ accountId: null, lookup: done({ accountId: '7777' }) }),
    ),
    '7777',
    'a name-only replay uses the resolved id',
  );
  assert.equal(
    profile.resolvedAccountId(
      row({ accountId: null, lookup: done({ accountId: '7777', status: 'hidden' }) }),
    ),
    '7777',
    'a hidden profile still resolved its account',
  );
  assert.equal(
    profile.resolvedAccountId(
      row({
        accountId: null,
        lookup: done({ accountId: '7777', status: 'unavailable' }),
      }),
    ),
    '7777',
    'an unavailable profile still resolved its account',
  );
  for (const lookup of [
    { state: 'loading' },
    { state: 'error', message: 'offline' },
    undefined,
  ]) {
    assert.equal(
      profile.resolvedAccountId(row({ accountId: null, lookup })),
      null,
      'no id without a completed resolver',
    );
  }
  assert.equal(
    profile.resolvedAccountId(
      row({ accountId: '000', lookup: done({ accountId: '42' }) }),
    ),
    '42',
    'a malformed replay id falls back to the resolver',
  );
  assert.equal(
    profile.resolvedAccountId(
      row({ accountId: '-101', lookup: done({ accountId: 'bad' }) }),
    ),
    null,
  );
});

test('AI players never get an external action', () => {
  assert.equal(
    profile.profileAccountId(row({ accountId: '-101', bot: true, lookup: done() })),
    null,
  );
  assert.equal(
    profile.profileAccountId(row({ name: ':Bot 01', accountId: null, bot: false })),
    null,
  );
  assert.equal(
    profile.profileAccountId(row({ accountId: '1001' })),
    '1001',
  );
});

test('each client and region offers only its own destinations', () => {
  assert.deepEqual(profile.profileSites('wargaming', 'asia'), [
    'official',
    'wowsNumbers',
  ]);
  assert.deepEqual(profile.profileSites('wargaming', 'eu'), [
    'official',
    'wowsNumbers',
  ]);
  assert.deepEqual(profile.profileSites('wargaming', 'na'), [
    'official',
    'wowsNumbers',
  ]);
  assert.deepEqual(profile.profileSites('lesta', 'ru'), [
    'official',
    'proships',
    'cryships',
  ]);
  assert.deepEqual(profile.profileSites('lesta', 'asia'), []);
  assert.deepEqual(profile.profileSites('wargaming', 'ru'), []);

  assert.equal(profile.siteAvailable('wargaming', 'asia', 'official'), true);
  assert.equal(profile.siteAvailable('wargaming', 'asia', 'wowsNumbers'), true);
  assert.equal(profile.siteAvailable('wargaming', 'asia', 'proships'), false);
  assert.equal(profile.siteAvailable('wargaming', 'asia', 'cryships'), false);
  assert.equal(profile.siteAvailable('lesta', 'ru', 'official'), true);
  assert.equal(profile.siteAvailable('lesta', 'ru', 'wowsNumbers'), false);
  assert.equal(profile.siteAvailable('lesta', 'ru', 'proships'), true);
  assert.equal(profile.siteAvailable('lesta', 'ru', 'cryships'), true);
  assert.equal(profile.clientRegionAllowed('lesta', 'eu'), false);
  assert.equal(profile.clientRegionAllowed('wargaming', 'na'), true);
});

test('the hover detail shows both metric sets independently of the pivot', () => {
  const player = row({
    lookup: done({
      battles: 1200,
      winRate: 52,
      avgDamage: 41000,
      shipBattles: 88,
      shipWinRate: 0,
      shipAvgDamage: 72000,
    }),
  });
  const detail = profile.playerDetail(player, true);
  assert.equal(detail.status, 'ok');
  assert.deepEqual(detail.account, {
    battles: 1200,
    winRate: 52,
    avgDamage: 41000,
  });
  assert.deepEqual(detail.ship, {
    battles: 88,
    winRate: 0,
    avgDamage: 72000,
  });
  assert.equal(detail.hasShip, true);
  assert.equal(detail.accountEmpty, false);
  assert.equal(detail.shipEmpty, false);
});

test('zero and missing ship values stay honest', () => {
  const zeroShip = profile.playerDetail(
    row({
      lookup: done({ shipBattles: 0, shipWinRate: null, shipAvgDamage: null }),
    }),
    true,
  );
  assert.deepEqual(zeroShip.ship, { battles: null, winRate: null, avgDamage: null });
  assert.equal(zeroShip.shipEmpty, true);
  assert.equal(zeroShip.hasShip, true);

  const noShip = profile.playerDetail(
    row({ ship: null, lookup: done({ shipBattles: null }) }),
    true,
  );
  assert.equal(noShip.hasShip, false);

  const zeroAccount = profile.playerDetail(
    row({
      lookup: done({ battles: 0, winRate: null, avgDamage: null }),
    }),
    true,
  );
  assert.deepEqual(zeroAccount.account, {
    battles: null,
    winRate: null,
    avgDamage: null,
  });
  assert.equal(zeroAccount.accountEmpty, true);
});

test('statuses replace invented numbers', () => {
  const cases = [
    [row({ lookup: done() }), false, 'offline'],
    [row({ lookup: undefined }), true, 'loading'],
    [row({ lookup: { state: 'error', message: 'x' } }), true, 'error'],
    [row({ lookup: done({ status: 'hidden' }) }), true, 'hidden'],
    [row({ lookup: done({ status: 'unavailable' }) }), true, 'unavailable'],
    [row({ bot: true, lookup: done() }), true, 'bot'],
  ];
  for (const [player, network, status] of cases) {
    const detail = profile.playerDetail(player, network);
    assert.equal(detail.status, status);
    for (const values of [detail.account, detail.ship]) {
      assert.deepEqual(values, {
        battles: null,
        winRate: null,
        avgDamage: null,
      });
    }
  }
});

test('the panel opens below a row and stays inside the viewport', () => {
  const viewport = { width: 1280, height: 720, footer: 58 };
  const middle = profile.placeFloating(
    { top: 300, left: 40, right: 460, bottom: 326 },
    { width: 300, height: 150 },
    viewport,
  );
  assert.deepEqual(middle, { left: 40, top: 330 });

  const bottom = profile.placeFloating(
    { top: 600, left: 40, right: 460, bottom: 626 },
    { width: 300, height: 150 },
    viewport,
  );
  assert.equal(bottom.top, 446, 'flips above the row');
  assert.ok(bottom.top + 150 <= 720 - 58 - 8);

  const right = profile.placeFloating(
    { top: 300, left: 1100, right: 1260, bottom: 326 },
    { width: 300, height: 160 },
    viewport,
  );
  assert.equal(right.left, 1280 - 8 - 300);

  const cramped = profile.placeFloating(
    { top: 550, left: 900, right: 955, bottom: 570 },
    { width: 300, height: 200 },
    { width: 960, height: 600, footer: 58 },
  );
  assert.ok(cramped.left >= 8);
  assert.ok(cramped.left + 300 <= 960 - 8);
  assert.ok(cramped.top >= 8);
  assert.ok(cramped.top + 200 <= 600 - 58 - 8);
});

test('a pointer anchor keeps the menu below the cursor until it must flip', () => {
  const anchor = profile.pointAnchor(640, 300);
  assert.deepEqual(anchor, { top: 300, left: 640, right: 640, bottom: 300 });
  const placed = profile.placeFloating(
    anchor,
    { width: 248, height: 180 },
    { width: 960, height: 600, footer: 58 },
    2,
    6,
  );
  assert.deepEqual(placed, { left: 640, top: 302 });
  const clamped = profile.placeFloating(
    profile.pointAnchor(950, 590),
    { width: 248, height: 180 },
    { width: 960, height: 600, footer: 58 },
  );
  assert.equal(clamped.left, 960 - 8 - 248);
  assert.ok(clamped.top + 180 <= 600 - 58 - 8);
});
