import assert from 'node:assert/strict';
import test from 'node:test';

import { compileModule, loadModule } from './test-loader.mjs';

const apiSource = `
export async function gameText(request) {
  globalThis.__gameTextCalls = (globalThis.__gameTextCalls ?? 0) + 1;
  if (request.gameRoot === 'C:\\\\fail') {
    throw new Error('game text failed');
  }
  return {
    locale: request.language,
    map: 'Map from game',
    mode: 'Mode from game',
    players: { 'IDS_OP_01_04_ATAKER_C1': 'Dami' },
    ships: { '3540956368': 'Game Tianjin' },
    classes: { destroyer: 'Game Destroyer' },
  };
}
`;
const apiStub = `data:text/javascript;base64,${Buffer.from(apiSource).toString('base64')}`;
const matchUrl = compileModule('./match.ts');
const messagesUrl = compileModule('./messages.ts');
const i18nUrl = compileModule('./i18n.ts', { './messages': messagesUrl });
const gradeUrl = compileModule('./grade.ts');
const shipNamesUrl = compileModule('./ship-names.ts');
const statsUrl = compileModule('./stats.ts', {
  './match': matchUrl,
  './i18n': i18nUrl,
  './ship-names': shipNamesUrl,
  './grade': gradeUrl,
});
const formatUrl = compileModule('./format.ts', {
  './i18n': i18nUrl,
  './stats': statsUrl,
});
const gameTextModule = await loadModule('./game-text.ts', {
  './api': apiStub,
  './format': formatUrl,
  './i18n': i18nUrl,
  './match': matchUrl,
  './ship-names': shipNamesUrl,
  './stats': statsUrl,
});
const format = await import(formatUrl);
const stats = await import(statsUrl);

function response(overrides = {}) {
  return {
    locale: 'zh-CN',
    map: null,
    mode: null,
    players: {},
    ships: {},
    classes: {},
    ...overrides,
  };
}

function roster(overrides = {}) {
  return {
    client: 'wargaming',
    playerName: 'RealPlayer',
    matchGroup: 'cooperative',
    dateTime: '14.12.2026 21:08:00',
    mapName: 'spaces/28_naval_mission',
    players: [
      {
        name: 'IDS_OP_01_04_ATAKER_C1',
        shipId: '3540956368',
        accountId: '-1',
        teamId: 0,
        relation: 'ally',
      },
      {
        name: ':Buchan:',
        shipId: '3540956368',
        accountId: '-2',
        teamId: 0,
        relation: 'ally',
      },
      {
        name: 'RealPlayer',
        shipId: '4179605488',
        accountId: '1001',
        teamId: 0,
        relation: 'selfPlayer',
      },
      {
        name: 'IDS_W02_SHP01',
        shipId: null,
        accountId: '1002',
        teamId: 0,
        relation: 'ally',
      },
    ],
    ...overrides,
  };
}

test('the request carries only IDS names, unique ships and the full raw map key', () => {
  const request = gameTextModule.buildGameTextRequest(
    roster(),
    'zh-CN',
    'C:\\Games\\World_of_Warships',
    true,
    {
      '3540956368': {
        name: '天津',
        class: '巡洋舰',
        tier: 9,
        index: 'PZSC719',
      },
    },
  );
  assert.equal(request.client, 'wargaming');
  assert.equal(request.language, 'zh-CN');
  assert.equal(request.gameRoot, 'C:\\Games\\World_of_Warships');
  assert.equal(request.mapName, 'spaces/28_naval_mission');
  assert.equal(request.matchGroup, 'cooperative');
  assert.equal(request.preferShipNames, true);
  assert.deepEqual(request.playerNames, ['IDS_OP_01_04_ATAKER_C1']);
  assert.deepEqual(request.ships, [
    { id: '3540956368', index: 'PZSC719' },
    { id: '4179605488', index: null },
  ]);
  assert.deepEqual(request.classKeys, [
    'destroyer',
    'cruiser',
    'battleship',
    'carrier',
    'submarine',
    'auxiliary',
  ]);
});

test('map and mode text fall back to the manual titles per field', () => {
  const text = response({ map: '荒漠之泪', mode: '联合作战' });
  assert.equal(
    gameTextModule.gameMapLabel(text, 'spaces/28_naval_mission', 'zh-CN'),
    '荒漠之泪',
  );
  assert.equal(
    gameTextModule.gameModeLabel(text, 'cooperative', 'zh-CN'),
    '联合作战',
  );
  const empty = response();
  assert.equal(
    gameTextModule.gameMapLabel(empty, 'spaces/s02_Naval_Defense', 'zh-CN'),
    format.mapTitle('spaces/s02_Naval_Defense', 'zh-CN'),
  );
  assert.equal(
    gameTextModule.gameModeLabel(empty, 'pve', 'zh-CN'),
    format.modeLabel('pve', 'zh-CN'),
  );
  assert.equal(
    gameTextModule.gameModeLabel(empty, 'cooperative', 'en'),
    'Co-op battle',
  );
});

test('only direct IDS bot names are localized and identities stay intact', () => {
  const text = response({
    players: {
      IDS_OP_01_04_ATAKER_C1: 'Dami',
      IDS_W02_SHP01: 'Translated human collision',
    },
  });
  assert.equal(
    gameTextModule.gamePlayerLabel(text, 'IDS_OP_01_04_ATAKER_C1', true),
    'Dami',
  );
  assert.equal(
    gameTextModule.gamePlayerLabel(text, ':Buchan:', true),
    ':Buchan:',
  );
  assert.equal(
    gameTextModule.gamePlayerLabel(text, 'RealPlayer', false),
    'RealPlayer',
  );
  assert.equal(
    gameTextModule.gamePlayerLabel(text, 'IDS_UNKNOWN_KEY', true),
    'IDS_UNKNOWN_KEY',
  );
  assert.equal(
    gameTextModule.gamePlayerLabel(text, 'IDS_W02_SHP01', false),
    'IDS_W02_SHP01',
    'a human nickname colliding with a game bot key is never translated',
  );
  assert.equal(
    gameTextModule.gamePlayerLabel(text, 'IDS_W02_SHP01', true),
    'Translated human collision',
    'the same spelling on an actual bot row is localized',
  );
});

test('game ship names win when present and catalog names remain the fallback', () => {
  const ship = {
    name: '天津',
    class: '巡洋舰',
    tier: 9,
    names: { 'zh-CN': '天津', en: 'Tianjin' },
  };
  const text = response({ ships: { '3540956368': 'Game Tianjin' } });
  assert.equal(
    gameTextModule.gameShipLabel(text, ship, '3540956368', 'zh-CN'),
    'Game Tianjin',
  );
  assert.equal(
    gameTextModule.gameShipLabel(response(), ship, '3540956368', 'zh-CN'),
    '天津',
  );
  assert.equal(
    gameTextModule.gameShipLabel(response(), ship, '3540956368', 'en'),
    'Tianjin',
  );
  assert.equal(gameTextModule.gameShipLabel(response(), null, '999', 'zh-CN'), null);
});

test('class labels use game text first and the manual labels otherwise', () => {
  const text = response({ classes: { destroyer: 'Game Destroyer' } });
  assert.equal(
    gameTextModule.gameClassLabel(text, 'zh-CN', '驱逐舰'),
    'Game Destroyer',
  );
  assert.equal(
    gameTextModule.gameClassLabel(text, 'zh-CN', '巡洋舰'),
    format.shipClassLabel('zh-CN', '巡洋舰'),
  );
  assert.equal(
    gameTextModule.gameClassLabel(response(), 'zh-CN', '未知类型'),
    format.shipClassLabel('zh-CN', '未知类型'),
  );
});

test('the shared sorter compares localized player and ship names', () => {
  const rows = [
    {
      player: {
        name: 'IDS_B',
        shipId: '3540956368',
        accountId: '-2',
        teamId: 0,
        relation: 'ally',
      },
      index: 0,
      key: '0-IDS_B',
      lookup: undefined,
      ship: { name: 'Ship A', class: '巡洋舰', tier: 9 },
      self: false,
      bot: true,
    },
    {
      player: {
        name: 'IDS_A',
        shipId: '4179605488',
        accountId: '-1',
        teamId: 0,
        relation: 'ally',
      },
      index: 1,
      key: '1-IDS_A',
      lookup: undefined,
      ship: { name: 'Ship B', class: '巡洋舰', tier: 9 },
      self: false,
      bot: true,
    },
  ];
  const text = response({
    players: { IDS_A: 'Zulu', IDS_B: 'Alpha' },
    ships: { '3540956368': 'Zulu Ship', '4179605488': 'Alpha Ship' },
  });
  const sortedPlayers = stats.sortRows(
    rows,
    { key: 'player', direction: 'asc' },
    'account',
    'en',
    gameTextModule.gameSortText(text),
  );
  assert.deepEqual(
    sortedPlayers.map((row) => row.player.name),
    ['IDS_B', 'IDS_A'],
    'Alpha sorts before Zulu while the original ids stay in place',
  );
  const sortedShips = stats.sortRows(
    rows,
    { key: 'ship', direction: 'asc' },
    'account',
    'en',
    gameTextModule.gameSortText(text),
  );
  assert.deepEqual(
    sortedShips.map((row) => row.player.name),
    ['IDS_A', 'IDS_B'],
    'Alpha Ship sorts before Zulu Ship',
  );
});

test('the sorter localizes only bot player names, not human key collisions', () => {
  const text = response({ players: { IDS_W02_SHP01: 'Translated bot' } });
  const sortText = gameTextModule.gameSortText(text);
  assert.equal(
    sortText.playerName('IDS_W02_SHP01', { bot: false }),
    'IDS_W02_SHP01',
  );
  assert.equal(
    sortText.playerName('IDS_W02_SHP01', { bot: true }),
    'Translated bot',
  );
});

test('identical requests are cached and failures keep the manual fallbacks', async () => {
  gameTextModule.clearGameTextCache();
  globalThis.__gameTextCalls = 0;
  const request = {
    client: 'wargaming',
    language: 'zh-CN',
    gameRoot: null,
    mapName: 'spaces/28_naval_mission',
    matchGroup: 'cooperative',
    playerNames: [],
    ships: [],
    preferShipNames: false,
    classKeys: [],
  };
  const first = await gameTextModule.loadGameText(request);
  const second = await gameTextModule.loadGameText({ ...request });
  assert.equal(first.map, 'Map from game');
  assert.equal(second.map, 'Map from game');
  assert.equal(globalThis.__gameTextCalls, 1, 'the request is cached');

  const different = await gameTextModule.loadGameText({
    ...request,
    language: 'en',
  });
  assert.equal(different.locale, 'en');
  assert.equal(globalThis.__gameTextCalls, 2);

  const failed = await gameTextModule.loadGameText({
    ...request,
    gameRoot: 'C:\\fail',
  });
  assert.equal(failed.map, null);
  assert.equal(failed.mode, null);
  assert.deepEqual(failed.players, {});
  assert.equal(
    gameTextModule.gameMapLabel(failed, 'spaces/s02_Naval_Defense', 'zh-CN'),
    format.mapTitle('spaces/s02_Naval_Defense', 'zh-CN'),
  );
});
