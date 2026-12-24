import assert from 'node:assert/strict';
import test from 'node:test';

import { compileModule, loadModule } from './test-loader.mjs';

/**
 * Minimal Tauri core stub. Only the IPC boundary is replaced, so the real
 * argument shapes in api.ts are exercised in Node.
 */
const stub = `data:text/javascript;base64,${Buffer.from(
  `export class Channel {
     constructor() {
       this.onmessage = () => {};
     }
   }
   export function invoke(command, args = {}) {
     globalThis.__ipcCalls.push({ command, args });
     return Promise.resolve(globalThis.__ipcResponses[command] ?? null);
   }`,
).toString('base64')}`;

globalThis.__ipcCalls = [];
globalThis.__ipcResponses = {};

const progressUrl = compileModule('./progress.ts');
const messagesUrl = compileModule('./messages.ts');
const i18nUrl = compileModule('./i18n.ts', { './messages': messagesUrl });
const errors = await loadModule('./errors.ts', { './i18n': i18nUrl });
const api = await loadModule('./api.ts', {
  '@tauri-apps/api/core': stub,
  './progress': progressUrl,
});
const preferencesUrl = compileModule('./preferences.ts');
const preferences = await loadModule('./preferences.ts');
const feedback = await loadModule('./feedback.ts', {
  '@tauri-apps/api/core': stub,
});
const appStub = `data:text/javascript;base64,${Buffer.from(
  `export async function getVersion() { return '26.0.0'; }`,
).toString('base64')}`;
const windowStub = `data:text/javascript;base64,${Buffer.from(
  `export function getCurrentWindow() {
     return {
       minimize: async () => {},
       toggleMaximize: async () => {},
       isMaximized: async () => false,
       close: async () => {},
       setTitle: async () => {},
       startDragging: async () => {},
     };
   }`,
).toString('base64')}`;
const eventStub = `data:text/javascript;base64,${Buffer.from(
  `globalThis.__eventListeners = new Map();
   export async function listen(event, handler) {
     if (event === 'reject') {
       throw new Error('unavailable');
     }
     const set = globalThis.__eventListeners.get(event) ?? new Set();
     set.add(handler);
     globalThis.__eventListeners.set(event, set);
     return () => {
       set.delete(handler);
     };
   }
   export function emitMock(event, payload) {
     for (const handler of globalThis.__eventListeners.get(event) ?? []) {
       handler({ event, id: 0, payload });
     }
   }`,
).toString('base64')}`;
const desktop = await loadModule('./desktop.ts', {
  '@tauri-apps/api/app': appStub,
  '@tauri-apps/api/event': eventStub,
  '@tauri-apps/api/window': windowStub,
});
const eventModule = await import(eventStub);

test('preferences default to automatic live region detection', () => {
  assert.equal(api.DEFAULT_PREFERENCES.autoRegion, true);
  assert.equal(api.DEFAULT_PREFERENCES.client, 'wargaming');
  assert.equal(api.DEFAULT_PREFERENCES.region, 'asia');
  assert.equal(api.DEFAULT_PREFERENCES.monitorEnabled, false);
  assert.equal(api.DEFAULT_PREFERENCES.networkEnabled, true);
  assert.equal(api.DEFAULT_PREFERENCES.autoCheckUpdates, true);
  assert.equal(api.DEFAULT_PREFERENCES.catalogUpdates, true);
  assert.equal(api.DEFAULT_PREFERENCES.regionSelected, false);
  assert.equal(api.DEFAULT_PREFERENCES.fadeByBattles, true);
  assert.equal(api.DEFAULT_PREFERENCES.accountStableBattles, 2000);
  assert.equal(api.DEFAULT_PREFERENCES.shipStableBattles, 60);
  assert.equal(api.DEFAULT_PREFERENCES.preferGameShipNames, true);
  assert.equal(api.DEFAULT_PREFERENCES.closeBehavior, 'ask');
  assert.equal(api.DEFAULT_PREFERENCES.statsRetryCount, 2);
  assert.equal(api.DEFAULT_PREFERENCES.lanShareEnabled, false);
  assert.equal(api.DEFAULT_PREFERENCES.lanSharePort, 18642);
  assert.equal(api.DEFAULT_PREFERENCES.lanShareToken, null);
});

test('stats retry count preference validates integer bounds from 0 to 10', () => {
  assert.equal(preferences.STATS_RETRY_MIN, 0);
  assert.equal(preferences.STATS_RETRY_MAX, 10);
  assert.equal(preferences.DEFAULT_STATS_RETRY_COUNT, 2);
  assert.equal(preferences.normalizeStatsRetryCount(undefined), 2);
  assert.equal(preferences.normalizeStatsRetryCount(null), 2);
  assert.equal(preferences.normalizeStatsRetryCount(0), 0);
  assert.equal(preferences.normalizeStatsRetryCount(10), 10);
  assert.equal(preferences.normalizeStatsRetryCount('4'), 4);
  assert.equal(preferences.normalizeStatsRetryCount(-1), 2);
  assert.equal(preferences.normalizeStatsRetryCount(11), 2);
  assert.equal(preferences.normalizeStatsRetryCount(1.5), 2);
  assert.equal(preferences.normalizeStatsRetryCount('abc'), 2);
  assert.equal(preferences.isValidStatsRetryCount(0), true);
  assert.equal(preferences.isValidStatsRetryCount(10), true);
  assert.equal(preferences.isValidStatsRetryCount(-1), false);
  assert.equal(preferences.isValidStatsRetryCount(11), false);
  assert.equal(preferences.isValidStatsRetryCount(2.5), false);
});

test('lan share preferences validate enabled, port range, and token format', () => {
  assert.equal(preferences.LAN_SHARE_PORT_MIN, 1024);
  assert.equal(preferences.LAN_SHARE_PORT_MAX, 65535);
  assert.equal(preferences.DEFAULT_LAN_SHARE_PORT, 18642);
  assert.equal(preferences.normalizeLanShareEnabled(undefined), false);
  assert.equal(preferences.normalizeLanShareEnabled('true'), false);
  assert.equal(preferences.normalizeLanShareEnabled(true), true);
  assert.equal(preferences.normalizeLanSharePort(undefined), 18642);
  assert.equal(preferences.normalizeLanSharePort(80), 18642);
  assert.equal(preferences.normalizeLanSharePort(65536), 18642);
  assert.equal(preferences.normalizeLanSharePort(1024), 1024);
  assert.equal(preferences.normalizeLanSharePort(65535), 65535);
  assert.equal(preferences.normalizeLanSharePort('28642'), 28642);
  assert.equal(preferences.isValidLanSharePort(18642), true);
  assert.equal(preferences.isValidLanSharePort(80), false);
  assert.equal(preferences.isValidLanSharePort(18642.5), false);
  assert.equal(preferences.normalizeLanShareToken('  ABCD1234  '), 'ABCD1234');
  assert.equal(preferences.normalizeLanShareToken('short'), null);
  assert.equal(preferences.normalizeLanShareToken('bad token!'), null);
  assert.equal(preferences.normalizeLanShareToken(123456), null);
});

test('lan share commands send expected IPC payloads', async () => {
  globalThis.__ipcCalls = [];
  globalThis.__ipcResponses = {};
  await api.lanShareStatus();
  await api.lanShareConfigure(true, 18642, 'ABCD1234');
  await api.lanShareRotateToken();
  await api.lanShareUpdateSnapshot('{"rev":1}');
  assert.deepEqual(globalThis.__ipcCalls, [
    { command: 'lan_share_status', args: {} },
    {
      command: 'lan_share_configure',
      args: { enabled: true, port: 18642, token: 'ABCD1234' },
    },
    { command: 'lan_share_rotate_token', args: {} },
    {
      command: 'lan_share_update_snapshot',
      args: { snapshotJson: '{"rev":1}' },
    },
  ]);
});

test('stats retryability only skips permanent input/config errors', () => {
  assert.equal(errors.isRetryableStatsError('战绩服务请求超时'), true);
  assert.equal(errors.isRetryableStatsError('无法连接战绩服务：reset'), true);
  assert.equal(errors.isRetryableStatsError('战绩服务返回错误：HTTP 503'), true);
  assert.equal(errors.isRetryableStatsError('无法解析战绩数据：eof'), true);
  assert.equal(errors.isRetryableStatsError('unknown failure'), true);
  assert.equal(errors.isRetryableStatsError('未找到昵称为“Player”的玩家'), false);
  assert.equal(errors.isRetryableStatsError('账号 ID 必须是数字'), false);
  assert.equal(errors.isRetryableStatsError('舰艇 ID 必须是数字'), false);
  assert.equal(
    errors.isRetryableStatsError('联网战绩查询未开启。请在设置中明确开启后再试。'),
    false,
  );
});

test('close behavior prefers ask for missing and malformed values', () => {
  assert.equal(preferences.normalizeCloseBehaviorPreference(undefined), 'ask');
  assert.equal(preferences.normalizeCloseBehaviorPreference(null), 'ask');
  assert.equal(preferences.normalizeCloseBehaviorPreference('ask'), 'ask');
  assert.equal(preferences.normalizeCloseBehaviorPreference('tray'), 'tray');
  assert.equal(preferences.normalizeCloseBehaviorPreference('exit'), 'exit');
  assert.equal(preferences.normalizeCloseBehaviorPreference('minimize'), 'ask');
  assert.equal(preferences.normalizeCloseBehaviorPreference('EXIT'), 'ask');
  assert.equal(preferences.normalizeCloseBehaviorPreference(7), 'ask');
  assert.equal(preferences.normalizeCloseBehaviorPreference({}), 'ask');
});

test('desktop shell commands send only their fixed payloads', async () => {
  globalThis.__ipcCalls = [];
  globalThis.__ipcResponses = {};
  await api.showMainWindow();
  await api.hideMainWindow();
  await api.quitApplication();
  await api.syncTray('zh-TW', true);
  await api.syncTray('ru', false);
  assert.deepEqual(globalThis.__ipcCalls, [
    { command: 'show_main_window', args: {} },
    { command: 'hide_main_window', args: {} },
    { command: 'quit_app', args: {} },
    { command: 'sync_tray', args: { locale: 'zh-TW', monitoringActive: true } },
    { command: 'sync_tray', args: { locale: 'ru', monitoringActive: false } },
  ]);
});

test('feedback destinations are fixed and only site names cross the IPC boundary', async () => {
  assert.deepEqual(feedback.FEEDBACK_SITES, ['issues', 'discord', 'qq']);
  assert.deepEqual(feedback.FEEDBACK_URLS, {
    issues: 'https://github.com/OpenKorabli/TomatoRadar-Next/issues',
    discord: 'https://discord.gg/5TudfUyQZV',
    qq: 'https://qm.qq.com/q/c8HD2Aw1Wg',
  });
  globalThis.__ipcCalls = [];
  globalThis.__ipcResponses = {};
  await feedback.openFeedback('issues');
  await feedback.openFeedback('discord');
  await feedback.openFeedback('qq');
  assert.deepEqual(globalThis.__ipcCalls, [
    { command: 'open_feedback_link', args: { site: 'issues' } },
    { command: 'open_feedback_link', args: { site: 'discord' } },
    { command: 'open_feedback_link', args: { site: 'qq' } },
  ]);
  globalThis.__ipcCalls = [];
  await assert.rejects(() =>
    feedback.openFeedback('https://github.com/OpenKorabli/TomatoRadar-Next/issues'),
  );
  await assert.rejects(() => feedback.openFeedback('mailto:example@example.com'));
  assert.deepEqual(globalThis.__ipcCalls, []);
});

test('about page project links are fixed and only allowlisted link names cross IPC', async () => {
  assert.deepEqual(feedback.ABOUT_LINKS, ['repo', 'aperadar']);
  assert.deepEqual(feedback.ABOUT_LINK_URLS, {
    repo: 'https://github.com/OpenKorabli/TomatoRadar-Next',
    aperadar: 'https://lxdev.org/aperadar/',
  });
  globalThis.__ipcCalls = [];
  globalThis.__ipcResponses = {};
  await feedback.openAboutLink('repo');
  await feedback.openAboutLink('aperadar');
  assert.deepEqual(globalThis.__ipcCalls, [
    { command: 'open_about_link', args: { link: 'repo' } },
    { command: 'open_about_link', args: { link: 'aperadar' } },
  ]);
  globalThis.__ipcCalls = [];
  await assert.rejects(() =>
    feedback.openAboutLink('https://github.com/OpenKorabli/TomatoRadar-Next'),
  );
  await assert.rejects(() => feedback.openAboutLink('https://lxdev.org/aperadar/'));
  assert.deepEqual(globalThis.__ipcCalls, []);
});

test('native event subscriptions receive payloads and tear down cleanly', async () => {
  globalThis.__eventListeners = new Map();
  const received = [];
  const off = await desktop.listenDesktop('close-requested', (payload) => {
    received.push(payload);
  });
  eventModule.emitMock('close-requested', { trayAvailable: true });
  assert.deepEqual(received, [{ trayAvailable: true }]);
  assert.equal(globalThis.__eventListeners.get('close-requested').size, 1);
  off();
  assert.equal(globalThis.__eventListeners.get('close-requested').size, 0);
  eventModule.emitMock('close-requested', { trayAvailable: false });
  assert.deepEqual(received, [{ trayAvailable: true }]);
  const noop = await desktop.listenDesktop('reject', () => {});
  assert.equal(typeof noop, 'function');
  noop();
});

test('game text source order, multi-file import and per-import deletion payloads', async () => {
  const order = [
    { id: 'imp-111111111111111111111111', enabled: true },
    {
      id: 'local',
      enabled: false,
      layers: [
        { id: 'loc-1', enabled: true },
        { id: 'loc-2', enabled: false },
      ],
    },
    { id: 'download', enabled: true },
  ];
  globalThis.__ipcCalls = [];
  globalThis.__ipcResponses = { set_game_text_sources: null };
  await api.setGameTextSources('wargaming', 'en', order);
  await api.setGameTextSources('wargaming', 'en', null);
  assert.deepEqual(globalThis.__ipcCalls, [
    {
      command: 'set_game_text_sources',
      args: { client: 'wargaming', language: 'en', order },
    },
    {
      command: 'set_game_text_sources',
      args: { client: 'wargaming', language: 'en', order: null },
    },
  ]);

  globalThis.__ipcCalls = [];
  globalThis.__ipcResponses = {
    import_game_text_files: [
      { name: 'good.mo' },
      { name: 'broken.mo', error: 'game-text-invalid' },
    ],
  };
  const results = await api.importGameTextFiles('lesta', 'zh-CN', 'zh-CN');
  assert.deepEqual(results, [
    { name: 'good.mo' },
    { name: 'broken.mo', error: 'game-text-invalid' },
  ]);
  assert.deepEqual(globalThis.__ipcCalls, [
    {
      command: 'import_game_text_files',
      args: { client: 'lesta', language: 'zh-CN', locale: 'zh-CN' },
    },
  ]);

  globalThis.__ipcCalls = [];
  globalThis.__ipcResponses = { delete_game_text: null };
  await api.deleteGameText(
    'wargaming',
    'en',
    'import',
    'imp-111111111111111111111111',
  );
  await api.deleteGameText('wargaming', 'en', 'download');
  assert.deepEqual(globalThis.__ipcCalls, [
    {
      command: 'delete_game_text',
      args: {
        client: 'wargaming',
        language: 'en',
        source: 'import',
        id: 'imp-111111111111111111111111',
      },
    },
    {
      command: 'delete_game_text',
      args: {
        client: 'wargaming',
        language: 'en',
        source: 'download',
        id: null,
      },
    },
  ]);
});

test('game text mirror priorities use fixed payloads instead of node URLs', async () => {
  const priorities = {
    defaultOrder: ['github', 'gitlab', 'gitee'],
    globalOrder: null,
    overrides: {},
  };
  globalThis.__ipcCalls = [];
  globalThis.__ipcResponses = {
    get_game_text_mirror_priorities: priorities,
    set_game_text_mirror_priority: priorities,
  };
  assert.deepEqual(await api.getGameTextMirrorPriorities(), priorities);
  await api.setGameTextMirrorPriority(null, ['gitee', 'gitlab', 'github']);
  await api.setGameTextMirrorPriority('en', null);
  await api.setGameTextMirrorPriority('de', ['gitlab', 'github', 'gitee']);
  assert.deepEqual(globalThis.__ipcCalls, [
    {
      command: 'get_game_text_mirror_priorities',
      args: {},
    },
    {
      command: 'set_game_text_mirror_priority',
      args: {
        language: null,
        order: ['gitee', 'gitlab', 'github'],
      },
    },
    {
      command: 'set_game_text_mirror_priority',
      args: { language: 'en', order: null },
    },
    {
      command: 'set_game_text_mirror_priority',
      args: {
        language: 'de',
        order: ['gitlab', 'github', 'gitee'],
      },
    },
  ]);
});

test('a missing network flag defaults on while damaged values stay off', () => {
  assert.equal(api.normalizeNetworkPreference(undefined), true);
  assert.equal(api.normalizeNetworkPreference(true), true);
  assert.equal(api.normalizeNetworkPreference(false), false);
  assert.equal(api.normalizeNetworkPreference(null), false);
  assert.equal(api.normalizeNetworkPreference('false'), false);
  assert.equal(api.normalizeNetworkPreference(1), false);
});

test('poll_live sends the automatic region flag and returns the additive region', async () => {
  globalThis.__ipcCalls = [];
  globalThis.__ipcResponses = {
    poll_live: {
      signature: '0123456789abcdef',
      roster: { client: 'wargaming', players: [] },
      region: 'eu',
    },
  };
  const result = await api.pollLive('C:\\Games\\replays', 'wargaming', 'abc:eu', true);
  assert.deepEqual(globalThis.__ipcCalls, [
    {
      command: 'poll_live',
      args: {
        directory: 'C:\\Games\\replays',
        client: 'wargaming',
        previous: 'abc:eu',
        autoRegion: true,
      },
    },
  ]);
  assert.equal(result.region, 'eu');
});

test('monitor folder discovery sends only the saved folders', async () => {
  globalThis.__ipcCalls = [];
  const saved = ['C:/Games/Korabli'];
  const result = { directories: [{ path: saved[0], source: 'lgc', available: true, client: 'lesta' }], partial: false };
  globalThis.__ipcResponses = { list_game_directories: result };
  assert.deepEqual(await api.listGameDirectories(saved), result);
  assert.deepEqual(globalThis.__ipcCalls, [{ command: 'list_game_directories', args: { saved } }]);
  assert.deepEqual(api.DEFAULT_PREFERENCES.savedGameRoots, []);
});

test('manual region detection uses the read-only directory command', async () => {
  globalThis.__ipcCalls = [];
  globalThis.__ipcResponses = { inspect_game_directory: { client: 'lesta' } };
  const inspection = await api.inspectGameDirectory('C:\\Games\\replays');
  assert.deepEqual(inspection, { client: 'lesta' });
  assert.deepEqual(globalThis.__ipcCalls, [
    {
      command: 'inspect_game_directory',
      args: { directory: 'C:\\Games\\replays' },
    },
  ]);
});

test('update commands stay narrow and never accept a URL, key or installer', async () => {
  globalThis.__ipcCalls = [];
  globalThis.__ipcResponses = {
    store_managed_updates: true,
    check_update: { status: 'available', version: '0.2.0', notes: 'Fix' },
  };
  assert.equal(await api.storeManagedUpdates(), true);
  const checked = await api.checkUpdate();
  assert.deepEqual(checked, {
    status: 'available',
    version: '0.2.0',
    notes: 'Fix',
  });
  assert.deepEqual(globalThis.__ipcCalls, [
    { command: 'store_managed_updates', args: {} },
    { command: 'check_update', args: {} },
  ]);

  globalThis.__ipcCalls = [];
  globalThis.__ipcResponses = {};
  await api.installUpdate('0.2.0');
  assert.equal(globalThis.__ipcCalls.length, 1);
  assert.equal(globalThis.__ipcCalls[0].command, 'install_update');
  assert.equal(globalThis.__ipcCalls[0].args.version, '0.2.0');
  assert.ok(globalThis.__ipcCalls[0].args.channel);
});

test('download progress uses a scoped channel and drops malformed events', async () => {
  const progress = await import(progressUrl);
  globalThis.__ipcCalls = [];
  globalThis.__ipcResponses = {
    download_game_text: {
      updated: true,
      version: '8873943.0\n26.12',
      source: 'gitee',
      size: 10,
    },
    refresh_catalog: {
      client: 'lesta',
      version: '26.12',
      date: '20261214',
      count: 1,
      source: 'cache',
    },
    install_update: null,
  };
  const events = [];
  await api.downloadGameText('lesta', 'en', 'gitee', (event) => events.push(event));
  const download = globalThis.__ipcCalls[0];
  assert.deepEqual(
    { ...download.args, channel: undefined },
    { client: 'lesta', language: 'en', mirror: 'gitee', channel: undefined },
  );
  download.args.channel.onmessage({
    scope: 'game-text:lesta:en',
    kind: 'gameText',
    client: 'lesta',
    language: 'en',
    received: 5,
    total: 10,
    state: 'running',
  });
  download.args.channel.onmessage({ scope: '', received: 5, total: 10 });
  assert.equal(events.length, 1);
  assert.equal(events[0].scope, 'game-text:lesta:en');
  assert.equal(progress.transferPercent(events[0]), 50);

  await api.refreshCatalog('lesta', () => {});
  const refresh = globalThis.__ipcCalls[1];
  assert.equal(refresh.command, 'refresh_catalog');
  assert.equal(refresh.args.client, 'lesta');
  assert.ok(refresh.args.channel);

  await api.installUpdate('26.1.0', () => {});
  const install = globalThis.__ipcCalls[2];
  assert.equal(install.command, 'install_update');
  assert.equal(install.args.version, '26.1.0');
  assert.ok(install.args.channel);
});

test('progress percentages stay honest for known and unknown totals', async () => {
  const progress = await import(progressUrl);
  assert.equal(
    progress.transferPercent({
      scope: 'catalog:wargaming',
      kind: 'catalog',
      received: 25,
      total: 100,
      state: 'running',
    }),
    25,
  );
  assert.equal(
    progress.transferPercent({
      scope: 'update',
      kind: 'appUpdate',
      received: 25,
      total: null,
      state: 'running',
    }),
    null,
  );
  assert.equal(
    progress.transferPercent({
      scope: 'update',
      kind: 'appUpdate',
      received: 25,
      total: 0,
      state: 'running',
    }),
    null,
  );
  assert.equal(
    progress.transferPercent({
      scope: 'update',
      kind: 'appUpdate',
      received: 200,
      total: 100,
      state: 'running',
    }),
    100,
  );
  assert.equal(progress.transferPercent(null), null);
  assert.equal(
    progress.normalizeTransferProgress({
      scope: 'game-text:lesta:de',
      kind: 'gameText',
      client: 'lesta',
      language: 'de',
      received: 0,
      total: null,
      state: 'running',
    }).total,
    null,
  );
  assert.equal(
    progress.normalizeTransferProgress({
      scope: 'game-text:lesta:de',
      kind: 'gameText',
      client: 'lesta',
      language: 'fr',
      received: 0,
      total: 10,
      state: 'running',
    }),
    null,
  );
  assert.equal(
    progress.normalizeTransferProgress({
      scope: 'game-text:lesta:de',
      kind: 'unknown',
      received: 0,
      total: 10,
      state: 'running',
    }),
    null,
  );
  assert.equal(
    progress.normalizeTransferProgress({
      scope: 'game-text:lesta:de',
      kind: 'gameText',
      received: -1,
      total: 10,
      state: 'running',
    }),
    null,
  );
});

test('progress maps clean up completion and failure without cross-talk', async () => {
  const progress = await import(progressUrl);
  const first = {
    scope: 'game-text:lesta:zh-CN',
    kind: 'gameText',
    client: 'lesta',
    language: 'zh-CN',
    received: 10,
    total: 100,
    state: 'running',
  };
  const second = {
    scope: 'catalog:wargaming',
    kind: 'catalog',
    client: 'wargaming',
    received: 0,
    total: null,
    state: 'running',
  };
  let map = progress.applyTransferProgress({}, first);
  map = progress.applyTransferProgress(map, second);
  assert.deepEqual(Object.keys(map).sort(), [
    'catalog:wargaming',
    'game-text:lesta:zh-CN',
  ]);
  map = progress.applyTransferProgress(map, {
    ...first,
    received: 100,
    state: 'completed',
  });
  assert.deepEqual(Object.keys(map), ['catalog:wargaming']);
  map = progress.applyTransferProgress(map, {
    ...second,
    received: 40,
    state: 'failed',
  });
  assert.deepEqual(map, {});
  assert.deepEqual(
    progress.clearTransferScope(
      { [first.scope]: first },
      first.scope,
    ),
    {},
  );
  const unchanged = { [second.scope]: second };
  assert.equal(
    progress.applyTransferProgress(unchanged, {
      ...first,
      state: 'completed',
    }),
    unchanged,
  );
});
