import assert from 'node:assert/strict';
import test from 'node:test';

import { compileModule, loadModule } from './test-loader.mjs';

const stub = `data:text/javascript;base64,${Buffer.from(
  `export class Channel {} export function invoke() { return Promise.resolve(null); }`,
).toString('base64')}`;

const progressUrl = compileModule('./progress.ts');
const apiUrl = compileModule('./api.ts', {
  '@tauri-apps/api/core': stub,
  './progress': progressUrl,
});
const messagesUrl = compileModule('./messages.ts');
const i18nUrl = compileModule('./i18n.ts', { './messages': messagesUrl });
const shipNamesUrl = compileModule('./ship-names.ts');
const matchUrl = compileModule('./match.ts');
const gradeUrl = compileModule('./grade.ts');
const statsUrl = compileModule('./stats.ts', {
  './api': apiUrl,
  './match': matchUrl,
  './i18n': i18nUrl,
  './ship-names': shipNamesUrl,
  './grade': gradeUrl,
});
const formatUrl = compileModule('./format.ts', {
  './api': apiUrl,
  './stats': statsUrl,
  './i18n': i18nUrl,
});
const gameTextUrl = compileModule('./game-text.ts', {
  './api': apiUrl,
  './format': formatUrl,
  './match': matchUrl,
  './ship-names': shipNamesUrl,
  './stats': statsUrl,
});
const profileUrl = compileModule('./profile.ts', {
  './api': apiUrl,
  './match': matchUrl,
  './stats': statsUrl,
});

const lanShare = await loadModule('./lan-share.ts', {
  './api': apiUrl,
  './format': formatUrl,
  './game-text': gameTextUrl,
  './grade': gradeUrl,
  './i18n': i18nUrl,
  './match': matchUrl,
  './profile': profileUrl,
  './stats': statsUrl,
});

test('buildLanShareUrl encodes token cleanly', () => {
  assert.equal(
    lanShare.buildLanShareUrl('192.168.1.50', 18642, 'ABCD1234'),
    'http://192.168.1.50:18642/?t=ABCD1234',
  );
});

test('buildLanSnapshot produces idle and sorted match snapshots with dual-theme colors', () => {
  const emptyText = {
    locale: 'zh-CN',
    map: null,
    mode: null,
    players: {},
    ships: {},
    classes: {},
  };

  const idle = lanShare.buildLanSnapshot({
    source: 'idle',
    locale: 'zh-CN',
    gameLocale: 'zh-CN',
    theme: 'dark',
    networkEnabled: true,
    monitorState: '监测中',
    client: 'wargaming',
    region: 'asia',
    roster: null,
    lookups: {},
    catalog: {},
    gameText: emptyText,
    loadingCount: 0,
    doneCount: 0,
    totalTracked: 0,
    accountStableBattles: 2000,
    shipStableBattles: 60,
    fadeByBattles: true,
  });
  assert.equal(idle.source, 'idle');
  assert.equal(idle.match, null);
  assert.ok(idle.labels.waitingTitle.length > 0);

  const roster = {
    client: 'wargaming',
    playerName: 'SelfPlayer',
    matchGroup: 'pvp',
    dateTime: '18.12.2026 14:20:00',
    mapName: '16_OCEAN_new',
    players: [
      {
        name: 'DD_Player',
        clan: null,
        shipId: 'dd10',
        accountId: '101',
        teamId: 0,
        relation: 'ally',
      },
      {
        name: 'SelfPlayer',
        clan: { tag: 'OK', id: '9', color: 0xffaa00 },
        shipId: 'cv10',
        accountId: '102',
        teamId: 0,
        relation: 'selfPlayer',
      },
      {
        name: 'EnemyCA',
        clan: null,
        shipId: 'ca8',
        accountId: '201',
        teamId: 1,
        relation: 'enemy',
      },
    ],
  };

  const lookups = {
    'wargaming|asia|102|SelfPlayer|cv10': {
      state: 'done',
      stats: {
        battles: 4000,
        winRate: 61.5,
        avgDamage: 92000,
        shipBattles: 120,
        shipWinRate: 64.0,
        shipAvgDamage: 110000,
        accountId: '102',
        status: 'ok',
      },
    },
    'wargaming|asia|101|DD_Player|dd10': { state: 'loading' },
    'wargaming|asia|201|EnemyCA|ca8': {
      state: 'done',
      stats: {
        battles: 1500,
        winRate: 46.0,
        avgDamage: 28000,
        shipBattles: 40,
        shipWinRate: 45.0,
        shipAvgDamage: 25000,
        accountId: '201',
        status: 'ok',
      },
    },
  };

  const catalog = {
    dd10: { name: '岛风', class: '驱逐舰', tier: 10 },
    cv10: { name: '白龙', class: '航空母舰', tier: 10 },
    ca8: { name: '最上', class: '巡洋舰', tier: 8 },
  };

  const live = lanShare.buildLanSnapshot({
    source: 'live',
    locale: 'zh-CN',
    gameLocale: 'zh-CN',
    theme: 'dark',
    networkEnabled: true,
    monitorState: '监测中',
    client: 'wargaming',
    region: 'asia',
    roster,
    lookups,
    catalog,
    gameText: emptyText,
    loadingCount: 1,
    doneCount: 2,
    totalTracked: 3,
    accountStableBattles: 2000,
    shipStableBattles: 60,
    fadeByBattles: true,
  });

  assert.equal(live.source, 'live');
  assert.ok(live.match);
  // Carrier sorts ahead of Destroyer in default order
  assert.equal(live.match.teams.ally.length, 2);
  assert.equal(live.match.teams.ally[0].name, 'SelfPlayer');
  assert.equal(live.match.teams.ally[0].self, true);
  assert.equal(live.match.teams.ally[0].clanTag, 'OK');
  assert.equal(live.match.teams.ally[0].clanColor, '#ffaa00');
  assert.ok(live.match.teams.ally[0].account.winRateColorDark);
  assert.ok(live.match.teams.ally[0].account.winRateColorLight);
  assert.notEqual(
    live.match.teams.ally[0].account.winRateColorDark,
    live.match.teams.ally[0].account.winRateColorLight,
  );
  assert.equal(live.match.teams.ally[1].name, 'DD_Player');
  assert.equal(live.match.teams.ally[1].status, 'loading');
  assert.equal(live.match.summaries.account.ally.sample, 1);
  assert.equal(live.match.summaries.account.enemy.sample, 1);
  assert.deepEqual(
    live.match.teams.ally[0].profileLinks.map((item) => item.site),
    ['official', 'wowsNumbers'],
  );
  assert.equal(
    live.match.teams.ally[0].profileLinks[0].path,
    '/profile?client=wargaming&region=asia&site=official&accountId=102&name=SelfPlayer',
  );
  assert.equal(live.match.teams.ally[0].noProfileNote, null);

  // Lesta match exposes official, proships, and cryships; AI omits links and note; missing accountId shows note
  const mkRoster = {
    client: 'lesta',
    playerName: 'Captain_1',
    matchGroup: 'pvp',
    dateTime: null,
    mapName: '16_OCEAN_new',
    players: [
      {
        name: 'Captain_1',
        clan: null,
        shipId: 'cv10',
        accountId: '555',
        teamId: 0,
        relation: 'selfPlayer',
      },
      {
        name: 'GuestPlayer',
        clan: null,
        shipId: 'dd10',
        accountId: null,
        teamId: 0,
        relation: 'ally',
      },
      {
        name: ':IDS_BOT_1',
        clan: null,
        shipId: 'ca8',
        accountId: '-1',
        teamId: 1,
        relation: 'enemy',
      },
    ],
  };
  const mkSnap = lanShare.buildLanSnapshot({
    source: 'manual',
    locale: 'zh-CN',
    gameLocale: 'zh-CN',
    theme: 'dark',
    networkEnabled: true,
    monitorState: '未开启',
    client: 'lesta',
    region: 'ru',
    roster: mkRoster,
    lookups: {},
    catalog,
    gameText: emptyText,
    loadingCount: 0,
    doneCount: 0,
    totalTracked: 2,
    accountStableBattles: 2000,
    shipStableBattles: 60,
    fadeByBattles: true,
  });
  assert.ok(mkSnap.match);
  assert.deepEqual(
    mkSnap.match.teams.ally[0].profileLinks.map((item) => item.site),
    ['official', 'proships', 'cryships'],
  );
  assert.equal(mkSnap.match.teams.ally[1].profileLinks.length, 0);
  assert.ok(mkSnap.match.teams.ally[1].noProfileNote);
  assert.equal(mkSnap.match.teams.enemy[0].profileLinks.length, 0);
  assert.equal(mkSnap.match.teams.enemy[0].noProfileNote, null);
});
