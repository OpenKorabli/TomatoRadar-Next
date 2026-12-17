import assert from 'node:assert/strict';
import test from 'node:test';

import { loadModule } from './test-loader.mjs';

const update = await loadModule('./update.ts');
const preferences = await loadModule('./preferences.ts');

test('update responses are validated before they reach the interface', () => {
  assert.deepEqual(
    update.normalizeUpdateCheck({
      status: 'available',
      version: ' 26.1.0 ',
      notes: 'Fixes',
    }),
    { status: 'available', version: '26.1.0', notes: 'Fixes' },
  );
  assert.deepEqual(
    update.normalizeUpdateCheck({
      status: 'unconfigured',
      version: null,
      notes: null,
    }),
    { status: 'unconfigured', version: null, notes: null },
  );
  assert.deepEqual(
    update.normalizeUpdateCheck({
      status: 'current',
      version: '26.0.0',
      notes: 'ignored',
    }),
    { status: 'current', version: '26.0.0', notes: null },
  );
  assert.equal(
    update.normalizeUpdateCheck({ status: 'available', version: '', notes: null }),
    null,
  );
  assert.equal(
    update.normalizeUpdateCheck({ status: 'available', notes: null }),
    null,
  );
  assert.equal(update.normalizeUpdateCheck({ status: 'up-to-date' }), null);
  assert.equal(update.normalizeUpdateCheck(null), null);
  assert.equal(update.normalizeUpdateCheck('current'), null);
});

test('stable update errors localize without exposing native details', () => {
  assert.equal(
    update.updateErrorKey('UPDATE_BUSY', 'install'),
    'update.error.busy',
  );
  assert.equal(update.updateErrorKey('UPDATE_STALE'), 'update.error.stale');
  assert.equal(
    update.updateErrorKey('UPDATE_CHECK_FAILED'),
    'update.error.check',
  );
  assert.equal(
    update.updateErrorKey('UPDATE_INSTALL_FAILED'),
    'update.error.install',
  );
  assert.equal(
    update.updateErrorKey('UPDATE_UNCONFIGURED'),
    'update.error.unconfigured',
  );
  assert.equal(
    update.updateErrorKey(new Error('UPDATE_INSTALL_FAILED'), 'check'),
    'update.error.install',
  );
  assert.equal(
    update.updateErrorKey('https://example.invalid/update', 'install'),
    'update.error.install',
  );
  assert.equal(update.updateErrorKey(undefined, 'check'), 'update.error.check');
});

test('install and check actions stay guarded while work is active', () => {
  const initial = { ...update.INITIAL_UPDATE_VIEW };
  assert.equal(update.canCheckUpdate(initial), true);
  assert.equal(update.canInstallUpdate(initial), false);

  const offered = {
    ...initial,
    phase: 'available',
    version: '26.1.0',
  };
  assert.equal(update.canInstallUpdate(offered), true);

  assert.equal(
    update.canInstallUpdate({ ...offered, checking: true }),
    false,
  );
  assert.equal(
    update.canInstallUpdate({ ...offered, installing: true }),
    false,
  );
  assert.equal(update.canCheckUpdate({ ...offered, checking: true }), false);
  assert.equal(update.canCheckUpdate({ ...offered, installing: true }), false);
  assert.equal(
    update.canInstallUpdate({ ...offered, version: null }),
    false,
  );
});

test('the optional update-check preference keeps older and damaged values on', () => {
  assert.equal(preferences.normalizeAutoCheckPreference(undefined), true);
  assert.equal(preferences.normalizeAutoCheckPreference(true), true);
  assert.equal(preferences.normalizeAutoCheckPreference(false), false);
  assert.equal(preferences.normalizeAutoCheckPreference('false'), true);
  assert.equal(preferences.normalizeAutoCheckPreference(null), true);
});

test('automatic ship name list updates default on without overriding an opt-out', () => {
  assert.equal(preferences.normalizeCatalogUpdatesPreference(undefined), true);
  assert.equal(preferences.normalizeCatalogUpdatesPreference(true), true);
  assert.equal(preferences.normalizeCatalogUpdatesPreference(false), false);
  assert.equal(preferences.normalizeCatalogUpdatesPreference('false'), false);
  assert.equal(preferences.normalizeCatalogUpdatesPreference(null), false);
  assert.equal(preferences.normalizeCatalogUpdatesPreference(1), false);
});

test('only an explicit region choice counts as selected', () => {
  assert.equal(preferences.normalizeRegionSelectedPreference(undefined), false);
  assert.equal(preferences.normalizeRegionSelectedPreference(true), true);
  assert.equal(preferences.normalizeRegionSelectedPreference(false), false);
  assert.equal(preferences.normalizeRegionSelectedPreference('true'), false);
});

test('the game ship name preference defaults on unless explicitly disabled', () => {
  assert.equal(
    preferences.normalizePreferGameShipNamesPreference(undefined),
    true,
  );
  assert.equal(
    preferences.normalizePreferGameShipNamesPreference(true),
    true,
  );
  assert.equal(
    preferences.normalizePreferGameShipNamesPreference(false),
    false,
  );
  assert.equal(
    preferences.normalizePreferGameShipNamesPreference('false'),
    true,
  );
  assert.equal(preferences.normalizePreferGameShipNamesPreference(1), true);
});
