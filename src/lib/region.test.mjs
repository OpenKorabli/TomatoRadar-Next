import assert from 'node:assert/strict';
import test from 'node:test';

import {
  effectiveRegionFor,
  isWgRegion,
  livePollKey,
  monitorRegionFor,
  monitoringClientFor,
  normalizeWgRegion,
  statsClientFor,
  statsRegionFor,
} from './region.js';

test('MK always routes statistics to ru', () => {
  for (const preference of ['asia', 'eu', 'na', 'ru']) {
    assert.equal(statsRegionFor('lesta', preference), 'ru');
  }
});

test('WoWs routes to the normalized last WoWs region', () => {
  assert.equal(statsRegionFor('wargaming', 'asia'), 'asia');
  assert.equal(statsRegionFor('wargaming', 'eu'), 'eu');
  assert.equal(statsRegionFor('wargaming', 'na'), 'na');
  assert.equal(statsRegionFor('wargaming', 'ru'), 'asia');
});

test('a loaded roster overrides the monitoring client', () => {
  assert.equal(statsClientFor('lesta', 'wargaming'), 'lesta');
  assert.equal(statsClientFor('wargaming', 'lesta'), 'wargaming');
  assert.equal(
    statsRegionFor(statsClientFor('lesta', 'wargaming'), 'na'),
    'ru',
  );
  assert.equal(
    statsRegionFor(statsClientFor('wargaming', 'lesta'), 'na'),
    'na',
  );
});

test('without a roster the selected monitoring client decides', () => {
  assert.equal(statsClientFor(null, 'lesta'), 'lesta');
  assert.equal(statsClientFor(null, 'wargaming'), 'wargaming');
  assert.equal(statsRegionFor(statsClientFor(null, 'lesta'), 'asia'), 'ru');
  assert.equal(statsRegionFor(statsClientFor(null, 'wargaming'), 'eu'), 'eu');
});

test('invalid WoWs region falls back to asia', () => {
  assert.equal(normalizeWgRegion('ru'), 'asia');
  assert.equal(normalizeWgRegion('asia'), 'asia');
  assert.equal(normalizeWgRegion('eu'), 'eu');
  assert.equal(normalizeWgRegion('na'), 'na');
  assert.equal(isWgRegion('ru'), false);
  assert.equal(isWgRegion('na'), true);
});

test('a live WoWs region overrides the saved manual fallback', () => {
  assert.equal(effectiveRegionFor('wargaming', 'asia', 'eu'), 'eu');
  assert.equal(effectiveRegionFor('wargaming', 'na', 'asia'), 'asia');
  assert.equal(effectiveRegionFor('wargaming', 'eu', null), 'eu');
  // ru and cn are never accepted as a World of Warships live region.
  assert.equal(effectiveRegionFor('wargaming', 'na', 'ru'), 'na');
  assert.equal(effectiveRegionFor('wargaming', 'na', 'cn'), 'na');
});

test('MK always keeps the fixed Russian region', () => {
  assert.equal(effectiveRegionFor('lesta', 'eu', 'na'), 'ru');
  assert.equal(effectiveRegionFor('lesta', 'asia', null), 'ru');
});

test('a unique install marker overrides the saved fallback client', () => {
  assert.equal(monitoringClientFor('wargaming', 'lesta'), 'wargaming');
  assert.equal(monitoringClientFor('lesta', 'wargaming'), 'lesta');
  assert.equal(monitoringClientFor(null, 'lesta'), 'lesta');
  assert.equal(monitoringClientFor(undefined, 'wargaming'), 'wargaming');
});

test('the live poll key changes with the detected region', () => {
  assert.equal(livePollKey('abc', 'eu'), 'abc:eu');
  assert.equal(livePollKey('abc', null), 'abc:');
  assert.notEqual(livePollKey('abc', 'eu'), livePollKey('abc', 'na'));
  assert.notEqual(livePollKey('abc', 'eu'), livePollKey('abc', null));
});

test('the monitor tile shows a confirmed WoWs region only', () => {
  const base = {
    autoRegion: true,
    savedRegion: 'asia',
    liveRegion: null,
    regionSelected: false,
  };
  assert.equal(monitorRegionFor('wargaming', base), null);
  assert.equal(
    monitorRegionFor('wargaming', { ...base, liveRegion: 'eu' }),
    'eu',
  );
  assert.equal(
    monitorRegionFor('wargaming', {
      ...base,
      regionSelected: true,
      savedRegion: 'na',
    }),
    'na',
  );
  assert.equal(
    monitorRegionFor('wargaming', {
      ...base,
      autoRegion: false,
      savedRegion: 'eu',
    }),
    'eu',
    'manual region mode counts as a selected region',
  );
  assert.equal(
    monitorRegionFor('wargaming', {
      ...base,
      autoRegion: false,
      savedRegion: 'ru',
    }),
    'asia',
    'an invalid saved WoWs region never becomes a confirmed region',
  );
  assert.equal(
    monitorRegionFor('lesta', {
      ...base,
      autoRegion: false,
      regionSelected: true,
      liveRegion: 'eu',
    }),
    null,
    'MK never shows a WoWs region',
  );
});
