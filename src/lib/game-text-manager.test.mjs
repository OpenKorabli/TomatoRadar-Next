import assert from 'node:assert/strict';
import test from 'node:test';

import { loadModule } from './test-loader.mjs';

const manager = await loadModule('./game-text-manager.ts');
const preferences = await loadModule('./preferences.ts');

function row(overrides = {}) {
  return {
    language: 'zh-CN',
    effective: 'bundled',
    local: false,
    bundled: true,
    mirrors: [],
    ...overrides,
  };
}

test('every effective source maps to its own localized label key', () => {
  assert.equal(manager.gameTextSourceMessageKey('import'), 'gameText.sourceImport');
  assert.equal(manager.gameTextSourceMessageKey('local'), 'gameText.sourceLocal');
  assert.equal(manager.gameTextSourceMessageKey('download'), 'gameText.sourceDownload');
  assert.equal(manager.gameTextSourceMessageKey('bundled'), 'gameText.sourceBundled');
});

test('backend error codes map to localized message keys, never raw text', () => {
  for (const [code, key] of [
    ['game-text-network', 'gameText.errorNetwork'],
    ['game-text-http', 'gameText.errorHttp'],
    ['game-text-too-large', 'gameText.errorTooLarge'],
    ['game-text-invalid', 'gameText.errorInvalid'],
    ['game-text-language', 'gameText.errorLanguage'],
    ['game-text-unsupported', 'gameText.errorUnsupported'],
    ['game-text-untrusted', 'gameText.errorUntrusted'],
    ['game-text-storage', 'gameText.errorStorage'],
    ['game-text-read', 'gameText.errorRead'],
    ['game-text-picker', 'gameText.errorPicker'],
    ['game-text-not-found', 'gameText.errorNotFound'],
    ['game-text-source', 'gameText.errorSource'],
  ]) {
    assert.equal(manager.gameTextErrorMessageKey(code), key);
  }
  assert.equal(manager.gameTextErrorMessageKey('internal: secret path'), 'gameText.errorGeneric');
  assert.equal(manager.gameTextErrorMessageKey(null), 'gameText.errorGeneric');
});

test('only mirrors offered by the backend become selectable', () => {
  assert.deepEqual(manager.gameTextMirrorChoices(row()), ['auto']);
  assert.deepEqual(
    manager.gameTextMirrorChoices(row({ mirrors: ['github', 'gitlab'] })),
    ['auto', 'github', 'gitlab'],
  );
  assert.deepEqual(
    manager.gameTextMirrorChoices(row({ mirrors: ['github', 'gitlab', 'gitee'] })),
    ['auto', 'github', 'gitlab', 'gitee'],
  );
  assert.deepEqual(
    manager.gameTextMirrorChoices(row({ mirrors: ['gitee', 'github'] })),
    ['auto', 'github', 'gitee'],
  );
  assert.equal(manager.mirrorMessageKey('gitee'), 'gameText.mirrorGitee');
  assert.equal(manager.mirrorMessageKey('unknown'), 'gameText.mirrorAuto');
});

test('availability treats local, imported and downloaded text as present', () => {
  assert.equal(manager.isGameTextAvailable(null), false);
  assert.equal(manager.isGameTextAvailable(row()), false);
  assert.equal(manager.isGameTextAvailable(row({ local: true })), true);
  assert.equal(
    manager.isGameTextAvailable(row({ import: { source: 'import', size: 1, sha256: '' } })),
    true,
  );
  assert.equal(
    manager.isGameTextAvailable(row({ download: { source: 'download', size: 1, sha256: '' } })),
    true,
  );
});

test('sizes are concise and deterministic', () => {
  assert.equal(manager.formatBytes(0), '0 B');
  assert.equal(manager.formatBytes(512), '512 B');
  assert.equal(manager.formatBytes(1024), '1.0 KB');
  assert.equal(manager.formatBytes(7.5 * 1024 * 1024), '7.5 MB');
  assert.equal(manager.formatBytes(undefined), '0 B');
});

test('version labels hide content hashes and compact two-line versions', () => {
  assert.equal(manager.gameTextDisplayVersion('26.1'), '26.1');
  assert.equal(
    manager.gameTextDisplayVersion('8873943.0\n26.12'),
    '8873943.0 · 26.12',
  );
  assert.equal(
    manager.gameTextDisplayVersion('8873943.0\r\n26.12\r\n'),
    '8873943.0 · 26.12',
  );
  assert.equal(
    manager.gameTextDisplayVersion(`sha256:${'a'.repeat(64)}`),
    '',
  );
  assert.equal(manager.gameTextDisplayVersion('a'.repeat(64)), '');
  assert.equal(manager.gameTextDisplayVersion('x'.repeat(65)), '');
  assert.equal(manager.gameTextDisplayVersion(''), '');
  assert.equal(manager.gameTextDisplayVersion(null), '');
  assert.ok(
    manager.gameTextDisplayVersion('a very long version label '.repeat(4)).length <= 49,
  );
});

test('game text preference defaults match the backend migration rules', () => {
  assert.equal(preferences.normalizeGameTextAutoUpdatePreference(undefined), true);
  assert.equal(preferences.normalizeGameTextAutoUpdatePreference(true), true);
  assert.equal(preferences.normalizeGameTextAutoUpdatePreference(false), false);
  assert.equal(preferences.normalizeGameTextAutoUpdatePreference('yes'), false);
  assert.equal(preferences.normalizeGameTextAutoUpdatePreference(null), false);
  assert.equal(preferences.normalizeGameTextPromptDismissedPreference(undefined), false);
  assert.equal(preferences.normalizeGameTextPromptDismissedPreference(true), true);
  assert.equal(preferences.normalizeGameTextPromptDismissedPreference('true'), false);
});

test('batch queues snapshot the active client and selection and always use auto', () => {
  const rows = [
    row({ language: 'zh-CN' }),
    row({ language: 'en' }),
    row({ language: 'de' }),
  ];
  const selected = new Set(['wargaming:zh-CN', 'lesta:en']);
  assert.deepEqual(
    manager.gameTextBatchQueue('wargaming', rows, selected, 'selected'),
    [{ client: 'wargaming', language: 'zh-CN', mirror: 'auto' }],
  );
  assert.deepEqual(
    manager.gameTextBatchQueue('wargaming', rows, selected, 'all'),
    [
      { client: 'wargaming', language: 'zh-CN', mirror: 'auto' },
      { client: 'wargaming', language: 'en', mirror: 'auto' },
      { client: 'wargaming', language: 'de', mirror: 'auto' },
    ],
  );
  assert.equal(
    manager.gameTextSelectedCount('wargaming', rows, selected),
    1,
  );
  assert.equal(manager.gameTextSelectedCount('lesta', rows, selected), 1);
});

test('mirror orders accept only complete permutations and move at boundaries', () => {
  assert.equal(manager.gameTextMirrorOrderValid(['github', 'gitlab', 'gitee']), true);
  assert.equal(manager.gameTextMirrorOrderValid(['gitee', 'github', 'gitlab']), true);
  assert.equal(manager.gameTextMirrorOrderValid(['github', 'gitlab']), false);
  assert.equal(
    manager.gameTextMirrorOrderValid(['github', 'gitlab', 'gitee', 'github']),
    false,
  );
  assert.equal(
    manager.gameTextMirrorOrderValid(['github', 'github', 'gitee']),
    false,
  );
  assert.equal(
    manager.gameTextMirrorOrderValid(['github', 'gitlab', 'auto']),
    false,
  );
  assert.equal(
    manager.gameTextMirrorOrderValid(['https://github.com', 'gitlab', 'gitee']),
    false,
  );
  const order = ['github', 'gitlab', 'gitee'];
  assert.deepEqual(manager.gameTextMoveMirror(order, 'gitlab', -1), [
    'gitlab',
    'github',
    'gitee',
  ]);
  assert.deepEqual(manager.gameTextMoveMirror(order, 'gitlab', 1), [
    'github',
    'gitee',
    'gitlab',
  ]);
  assert.equal(manager.gameTextMoveMirror(order, 'github', -1), order);
  assert.equal(manager.gameTextMoveMirror(order, 'gitee', 1), order);
  assert.deepEqual(order, ['github', 'gitlab', 'gitee']);
});

test('effective mirror order follows override, global and default independently', () => {
  const priorities = {
    defaultOrder: ['gitee', 'gitlab', 'github'],
    globalOrder: ['gitlab', 'github', 'gitee'],
    overrides: { 'zh-CN': ['github', 'gitee', 'gitlab'] },
  };
  assert.deepEqual(manager.gameTextEffectiveMirrorOrder(priorities, 'zh-CN'), [
    'github',
    'gitee',
    'gitlab',
  ]);
  assert.deepEqual(manager.gameTextEffectiveMirrorOrder(priorities, 'en'), [
    'gitlab',
    'github',
    'gitee',
  ]);
  assert.deepEqual(
    manager.gameTextEffectiveMirrorOrder(
      { ...priorities, globalOrder: null },
      'en',
    ),
    ['gitee', 'gitlab', 'github'],
  );
  assert.equal(manager.gameTextHasMirrorOverride(priorities, 'zh-CN'), true);
  assert.equal(manager.gameTextHasMirrorOverride(priorities, 'en'), false);
  assert.deepEqual(manager.gameTextEffectiveMirrorOrder(null, 'en'), []);
  assert.equal(manager.gameTextHasMirrorOverride(null, 'en'), false);
});

test('failed batch items stay selected and successful items are cleared', () => {
  const initial = new Set(['wargaming:zh-CN', 'wargaming:en']);
  const failed = manager.gameTextSelectionAfterAttempt(
    initial,
    'wargaming:zh-CN',
    false,
  );
  assert.deepEqual([...failed], ['wargaming:zh-CN', 'wargaming:en']);
  const recovered = manager.gameTextSelectionAfterAttempt(
    failed,
    'wargaming:zh-CN',
    true,
  );
  assert.deepEqual([...recovered], ['wargaming:en']);
  assert.equal(initial.size, 2, 'the previous selection is not mutated');
  assert.deepEqual(
    [...manager.gameTextSelectionAfterAttempt(new Set(), 'wargaming:de', false)],
    ['wargaming:de'],
  );
});

test('the master selection is tri-state and toggles only the active tab', () => {
  const wows = [
    row({ language: 'zh-CN' }),
    row({ language: 'en' }),
    row({ language: 'de' }),
  ];
  const lesta = [
    row({ language: 'zh-CN' }),
    row({ language: 'ru' }),
    row({ language: 'ja' }),
  ];
  assert.equal(
    manager.gameTextSelectionState('wargaming', wows, new Set()),
    'none',
  );
  const partial = new Set(['wargaming:en', 'lesta:ja']);
  assert.equal(
    manager.gameTextSelectionState('wargaming', wows, partial),
    'partial',
  );
  assert.equal(
    manager.gameTextSelectionState('lesta', lesta, partial),
    'partial',
  );
  const selectedAll = manager.gameTextToggleAllSelection(
    'wargaming',
    wows,
    partial,
  );
  assert.equal(
    manager.gameTextSelectionState('wargaming', wows, selectedAll),
    'all',
  );
  assert.equal(
    manager.gameTextSelectionState('lesta', lesta, selectedAll),
    'partial',
    'selecting the active tab preserves the other tab exactly',
  );
  assert.deepEqual(
    [...selectedAll].sort(),
    [
      'lesta:ja',
      'wargaming:de',
      'wargaming:en',
      'wargaming:zh-CN',
    ].sort(),
  );
  const cleared = manager.gameTextToggleAllSelection(
    'wargaming',
    wows,
    selectedAll,
  );
  assert.equal(
    manager.gameTextSelectionState('wargaming', wows, cleared),
    'none',
  );
  assert.equal(
    manager.gameTextSelectionState('lesta', lesta, cleared),
    'partial',
    'clearing the active tab never clears another tab',
  );
  assert.ok(selectedAll.has('wargaming:en'), 'the previous set is not mutated');
  const allOnEmptyTab = manager.gameTextToggleAllSelection(
    'wargaming',
    [],
    partial,
  );
  assert.deepEqual([...allOnEmptyTab], [...partial]);
});

test('failed rows leave the master selection partial while successes clear', () => {
  const rows = [row({ language: 'zh-CN' }), row({ language: 'de' })];
  let selected = new Set(['wargaming:zh-CN', 'wargaming:de']);
  selected = manager.gameTextSelectionAfterAttempt(
    selected,
    'wargaming:zh-CN',
    true,
  );
  selected = manager.gameTextSelectionAfterAttempt(
    selected,
    'wargaming:de',
    false,
  );
  assert.equal(
    manager.gameTextSelectionState('wargaming', rows, selected),
    'partial',
  );
});

test('local game MO and download version labels stay readable and hide hashes', () => {
  assert.equal(manager.gameTextDisplayVersion('8873943'), '8873943');
  assert.equal(
    manager.gameTextDisplayVersion('8873943.0\n26.12'),
    '8873943.0 · 26.12',
  );
  assert.equal(manager.gameTextDisplayVersion(`sha256:${'c'.repeat(64)}`), '');
  assert.equal(manager.gameTextDisplayVersion('f'.repeat(64)), '');
});

function source(overrides = {}) {
  return {
    id: 'local',
    kind: 'local',
    enabled: true,
    name: '游戏文件',
    size: 1024,
    layers: [],
    ...overrides,
  };
}

function importSource(id, name = 'global.mo') {
  return source({
    id,
    kind: 'import',
    name,
    size: 2048,
    layers: undefined,
  });
}

test('source order keeps bundled last and sends only non-bundled entries', () => {
  const bundled = source({ id: 'bundled', kind: 'bundled', name: undefined, layers: undefined, size: undefined });
  const download = source({
    id: 'download',
    kind: 'download',
    version: '26.1',
    layers: undefined,
    size: 4096,
  });
  const local = source({
    id: 'local',
    kind: 'local',
    layers: [
      { id: 'loc-1', name: 'res/texts/en/LC_MESSAGES/global.mo', enabled: true, size: 100 },
      { id: 'loc-2', name: 'res_mods/texts/en/LC_MESSAGES/global.mo', enabled: false, size: 200 },
    ],
  });
  const imported = importSource('imp-aaaaaaaaaaaaaaaaaaaaaaaa', 'global.mo');
  const ordered = manager.gameTextOrderedSources([
    bundled,
    download,
    local,
    imported,
  ]);
  assert.deepEqual(
    ordered.map((entry) => entry.id),
    ['download', 'local', imported.id, 'bundled'],
  );
  assert.deepEqual(manager.gameTextSourceOrder(ordered), [
    { id: 'download', enabled: true },
    {
      id: 'local',
      enabled: true,
      layers: [
        { id: 'loc-1', enabled: true },
        { id: 'loc-2', enabled: false },
      ],
    },
    { id: imported.id, enabled: true },
  ]);
});

test('same-name imports get a short distinguishing id suffix only when needed', () => {
  const first = importSource('imp-111122223333444455556666', 'global.mo');
  const second = importSource('imp-aaaabbbbccccddddeeeeffff', 'global.mo');
  const third = importSource('imp-999988887777666655554444', 'custom.mo');
  const names = manager.gameTextImportNames([first, second, third]);
  assert.equal(names[first.id], 'global.mo (6666)');
  assert.equal(names[second.id], 'global.mo (ffff)');
  assert.equal(names[third.id], 'custom.mo');
  assert.ok(!names[first.id].includes(first.id));
  const collisionA = importSource('imp-aaaaaaaaaaaaaaaaaaaa1111', 'same.mo');
  const collisionB = importSource('imp-bbbbbbbbbbbbbbbbbbbb1111', 'same.mo');
  const collisionNames = manager.gameTextImportNames([collisionA, collisionB]);
  assert.notEqual(collisionNames[collisionA.id], collisionNames[collisionB.id]);
  assert.ok(collisionNames[collisionA.id].startsWith('same.mo ('));
});

test('sources move up and down without crossing the locked bundled source', () => {
  const bundled = source({ id: 'bundled', kind: 'bundled', layers: undefined, name: undefined, size: undefined });
  const first = importSource('imp-111111111111111111111111', 'a.mo');
  const local = source({ id: 'local', kind: 'local' });
  const download = source({ id: 'download', kind: 'download', layers: undefined });
  const sources = [first, local, download, bundled];
  assert.deepEqual(
    manager.gameTextMoveSource(sources, local.id, -1).map((entry) => entry.id),
    [local.id, first.id, download.id, 'bundled'],
  );
  assert.deepEqual(
    manager.gameTextMoveSource(sources, local.id, 1).map((entry) => entry.id),
    [first.id, download.id, local.id, 'bundled'],
  );
  assert.equal(manager.gameTextMoveSource(sources, first.id, -1), sources);
  assert.equal(manager.gameTextMoveSource(sources, download.id, 1), sources);
  assert.equal(manager.gameTextReorderSource(sources, 'bundled', local.id), sources);
  assert.deepEqual(
    manager.gameTextReorderSource(sources, first.id, download.id).map((entry) => entry.id),
    [local.id, download.id, first.id, 'bundled'],
  );
});

test('source toggles keep data and never disable bundled', () => {
  const bundled = source({ id: 'bundled', kind: 'bundled', layers: undefined, name: undefined, size: undefined });
  const imported = importSource('imp-111111111111111111111111', 'a.mo');
  const sources = [imported, bundled];
  const disabled = manager.gameTextToggleSource(sources, imported.id, false);
  assert.equal(disabled[0].enabled, false);
  assert.equal(disabled[0].name, 'a.mo');
  assert.equal(disabled[0].size, imported.size);
  assert.equal(manager.gameTextToggleSource(disabled, 'bundled', false), disabled);
  assert.equal(manager.gameTextToggleSource(sources, imported.id, true), sources);
});

test('local layers move, reorder and toggle independently', () => {
  const layers = [
    { id: 'loc-1', name: 'res/texts/en/LC_MESSAGES/global.mo', enabled: true, size: 100 },
    { id: 'loc-2', name: 'res_mods/texts/en/LC_MESSAGES/global.mo', enabled: true, size: 200 },
    { id: 'loc-3', name: 'mods/pack.zip!res/texts/en/LC_MESSAGES/global.mo', enabled: false, size: 300 },
  ];
  assert.deepEqual(
    manager.gameTextMoveLayer(layers, 'loc-1', 1).map((layer) => layer.id),
    ['loc-2', 'loc-1', 'loc-3'],
  );
  assert.deepEqual(
    manager.gameTextMoveLayer(layers, 'loc-3', -1).map((layer) => layer.id),
    ['loc-1', 'loc-3', 'loc-2'],
  );
  assert.equal(manager.gameTextMoveLayer(layers, 'loc-1', -1), layers);
  assert.equal(manager.gameTextMoveLayer(layers, 'loc-3', 1), layers);
  assert.deepEqual(
    manager.gameTextReorderLayer(layers, 'loc-1', 'loc-3').map((layer) => layer.id),
    ['loc-2', 'loc-3', 'loc-1'],
  );
  const toggled = manager.gameTextToggleLayer(layers, 'loc-2', false);
  assert.equal(toggled[1].enabled, false);
  assert.equal(toggled[1].size, 200);
  assert.equal(manager.gameTextToggleLayer(layers, 'loc-2', true), layers);
});

test('active source resolves the first enabled source for the effective origin', () => {
  const bundled = source({ id: 'bundled', kind: 'bundled', layers: undefined, name: undefined, size: undefined });
  const first = importSource('imp-111111111111111111111111', 'first.mo');
  const second = importSource('imp-222222222222222222222222', 'second.mo');
  const local = source({
    id: 'local',
    kind: 'local',
    layers: [
      { id: 'loc-1', name: 'a', enabled: false, size: 100 },
      { id: 'loc-2', name: 'b', enabled: true, size: 200 },
    ],
  });
  const row = {
    language: 'en',
    effective: 'import',
    local: true,
    bundled: true,
    mirrors: [],
    sources: [
      { ...first, enabled: false },
      second,
      local,
      bundled,
    ],
  };
  assert.equal(manager.gameTextActiveSource(row).id, second.id);
  assert.equal(
    manager.gameTextActiveSource({ ...row, effective: 'local' }).id,
    'local',
  );
  assert.equal(
    manager.gameTextActiveSource({
      ...row,
      effective: 'local',
      sources: [
        {
          ...local,
          layers: [{ id: 'loc-1', name: 'a', enabled: false, size: 100 }],
        },
        bundled,
      ],
    }).id,
    'bundled',
  );
  assert.equal(
    manager.gameTextActiveSource({ ...row, effective: 'download' }).id,
    'bundled',
  );
});
