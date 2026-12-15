import assert from 'node:assert/strict';
import test from 'node:test';

import { loadModule } from './test-loader.mjs';

const { localizedShip, shipNameFor } = await loadModule('./ship-names.ts');

function ship(overrides = {}) {
  return {
    name: '天津',
    class: '巡洋舰',
    tier: 9,
    ...overrides,
  };
}

test('localized names follow the documented fallback chain', () => {
  const names = {
    'zh-CN': '天津',
    'zh-TW': '天津',
    en: 'Tianjin',
    ja: '天津',
    de: 'Tianjin',
  };
  const entry = ship({ names });
  assert.equal(shipNameFor(entry, 'zh-CN'), '天津');
  assert.equal(shipNameFor(entry, 'zh-TW'), '天津');
  assert.equal(shipNameFor(entry, 'en'), 'Tianjin');
  assert.equal(shipNameFor(entry, 'ja'), '天津');
  assert.equal(shipNameFor(entry, 'de'), 'Tianjin');
  assert.equal(shipNameFor(entry, 'es'), 'Tianjin', 'Spanish falls back to English');

  assert.equal(
    shipNameFor(ship({ names: { en: 'Tianjin' } }), 'zh-TW'),
    '天津',
    'Traditional Chinese falls back to the legacy Simplified name',
  );
  assert.equal(
    shipNameFor(ship({ names: { de: 'Tianjin', en: 'Tianjin' } }), 'zh-CN'),
    '天津',
    'Simplified Chinese uses the legacy default',
  );
  assert.equal(
    shipNameFor(ship({ name: 'Legacy', names: {} }), 'de'),
    'Legacy',
    'old records without translations keep their existing name',
  );
  assert.equal(shipNameFor(ship({ names: undefined }), 'ja'), '天津');
});

test('omitting duplicate catalog names preserves every displayed language', () => {
  const names = { 'zh-CN': '中途岛', en: 'Midway' };
  const compact = ship({ name: 'Internal', names });
  const expanded = ship({
    name: 'Internal',
    names: { ...names, 'zh-TW': '中途岛', ja: 'Midway', de: 'Midway', ru: 'Midway' },
  });
  for (const locale of ['zh-CN', 'zh-TW', 'en', 'ja', 'de', 'ru', 'es']) {
    const expected = locale.startsWith('zh-') ? '中途岛' : 'Midway';
    assert.equal(shipNameFor(compact, locale), expected, locale);
    assert.equal(localizedShip(compact, locale).name, shipNameFor(expanded, locale));
  }
});

test('blank localized values are ignored instead of winning', () => {
  const entry = ship({
    names: {
      'zh-CN': '   ',
      'zh-TW': '',
      en: '  ',
      ja: 'Tianjin',
      de: '\t',
    },
  });
  assert.equal(shipNameFor(entry, 'zh-CN'), '天津');
  assert.equal(
    shipNameFor(entry, 'de'),
    '天津',
    'German has no usable English value and keeps the default',
  );
  assert.equal(shipNameFor(entry, 'es'), '天津');
  assert.equal(
    shipNameFor(entry, 'ja'),
    'Tianjin',
    'non-empty Japanese still wins for Japanese before the default',
  );
});

test('an available translation is the last resort before a raw id', () => {
  const entry = ship({
    name: '',
    names: { ja: '天津' },
  });
  assert.equal(shipNameFor(entry, 'de'), '天津');
  assert.equal(shipNameFor(entry, 'zh-CN'), '天津');
  assert.equal(shipNameFor(entry, 'zh-TW'), '天津');
  assert.equal(shipNameFor(ship({ name: '', names: {} }), 'en'), null);
  assert.equal(shipNameFor(null, 'en'), null);
});

test('names are trimmed before display', () => {
  const entry = ship({ names: { en: '  Tianjin  ' } });
  assert.equal(shipNameFor(entry, 'en'), 'Tianjin');
});

test('Spanish always uses English and Russian prefers its own name', () => {
  const entry = ship({
    names: {
      'zh-CN': '天津',
      'zh-TW': '天津',
      en: 'Tianjin',
      es: 'Barco español',
      ru: 'Тяньцзинь',
    },
  });
  assert.equal(
    shipNameFor(entry, 'es'),
    'Tianjin',
    'Spanish ignores the Spanish catalog data',
  );
  assert.equal(shipNameFor(entry, 'ru'), 'Тяньцзинь');

  const withoutRussian = ship({
    names: { 'zh-CN': '天津', en: 'Tianjin', es: 'Barco español' },
  });
  assert.equal(
    shipNameFor(withoutRussian, 'ru'),
    'Tianjin',
    'Russian falls back to English',
  );
  assert.equal(
    shipNameFor(ship({ names: { en: 'Tianjin', es: 'Barco español' } }), 'es'),
    'Tianjin',
  );
  assert.equal(
    shipNameFor(ship({ names: { en: 'Tianjin', es: 'Barco español' } }), 'ru'),
    'Tianjin',
  );
  assert.equal(
    shipNameFor(ship({ name: 'Legacy', names: { es: 'Barco español' } }), 'es'),
    'Legacy',
    'Spanish data is never used even when English is missing',
  );
  assert.equal(
    shipNameFor(
      ship({ names: { 'zh-TW': '天津', en: 'Tianjin' } }),
      'zh-TW',
    ),
    '天津',
    'Traditional Chinese keeps falling back to Simplified Chinese',
  );
});

test('every supported locale resolves a ship name', () => {
  const entry = ship({
    names: {
      'zh-CN': '天津',
      'zh-TW': '天津',
      en: 'Tianjin',
      ja: '天津',
      de: 'Tianjin',
      ru: 'Тяньцзинь',
    },
  });
  for (const locale of ['zh-CN', 'zh-TW', 'en', 'ja', 'de', 'es', 'ru']) {
    const name = shipNameFor(entry, locale);
    assert.equal(typeof name, 'string', locale);
    assert.ok(name.trim().length > 0, locale);
  }
});

test('row copies carry the localized name without mutating the catalog', () => {
  const entry = ship({ names: { en: 'Tianjin', 'zh-CN': '天津' } });
  const english = localizedShip(entry, 'en');
  assert.equal(english.name, 'Tianjin');
  assert.equal(english.class, '巡洋舰');
  assert.equal(entry.name, '天津');
  assert.equal(localizedShip(null, 'en'), null);
});
