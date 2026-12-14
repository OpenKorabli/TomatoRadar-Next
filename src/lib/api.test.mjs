import assert from 'node:assert/strict';
import test from 'node:test';

import { loadModule } from './test-loader.mjs';

/**
 * Minimal Tauri core stub. Only the IPC boundary is replaced, so the real
 * argument shapes in api.ts are exercised in Node.
 */
const stub = `data:text/javascript;base64,${Buffer.from(
  `export function invoke(command, args = {}) {
     globalThis.__ipcCalls.push({ command, args });
     return Promise.resolve(globalThis.__ipcResponses[command] ?? null);
   }`,
).toString('base64')}`;

globalThis.__ipcCalls = [];
globalThis.__ipcResponses = {};

const api = await loadModule('./api.ts', {
  '@tauri-apps/api/core': stub,
});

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
    check_update: { status: 'available', version: '0.2.0', notes: 'Fix' },
  };
  const checked = await api.checkUpdate();
  assert.deepEqual(checked, {
    status: 'available',
    version: '0.2.0',
    notes: 'Fix',
  });
  assert.deepEqual(globalThis.__ipcCalls, [
    { command: 'check_update', args: {} },
  ]);

  globalThis.__ipcCalls = [];
  globalThis.__ipcResponses = {};
  await api.installUpdate('0.2.0');
  assert.deepEqual(globalThis.__ipcCalls, [
    { command: 'install_update', args: { version: '0.2.0' } },
  ]);
});
