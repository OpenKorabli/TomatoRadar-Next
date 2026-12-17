import assert from 'node:assert/strict';
import test from 'node:test';

import { compileModule, loadModule } from './test-loader.mjs';

const messagesUrl = compileModule('./messages.ts');
const i18nUrl = compileModule('./i18n.ts', { './messages': messagesUrl });
const matchUrl = compileModule('./match.ts');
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
const errorsUrl = compileModule('./errors.ts', { './i18n': i18nUrl });

const i18n = await loadModule('./i18n.ts', { './messages': messagesUrl });
const messages = await loadModule('./messages.ts');
const stats = await loadModule('./stats.ts', {
  './match': matchUrl,
  './i18n': i18nUrl,
  './ship-names': shipNamesUrl,
  './grade': gradeUrl,
});
const format = await loadModule('./format.ts', {
  './stats': statsUrl,
  './i18n': i18nUrl,
});
const errors = await loadModule('./errors.ts', { './i18n': i18nUrl });

const LOCALES = ['zh-CN', 'zh-TW', 'en', 'ja', 'de', 'es', 'ru'];

function placeholders(template) {
  return [...template.matchAll(/\{([a-zA-Z0-9_]+)\}/g)]
    .map((match) => match[1])
    .sort();
}

function statsValue(overrides = {}) {
  return {
    battles: 1000,
    winRate: 50,
    avgDamage: 50000,
    shipBattles: 100,
    shipWinRate: 55,
    shipAvgDamage: 60000,
    status: 'ok',
    ...overrides,
  };
}

function row(name, className, tier = 10) {
  return {
    player: {
      name,
      accountId: name,
      teamId: 0,
      relation: 'ally',
      shipId: '500',
    },
    index: 0,
    key: `0-${name}`,
    lookup: { state: 'done', stats: statsValue() },
    ship: className === null ? null : { name: '测试舰', class: className, tier },
    self: false,
    bot: false,
  };
}

test('explicit language choices win over system languages', () => {
  for (const locale of LOCALES) {
    assert.equal(i18n.resolveLanguage(locale, ['de-DE', 'ja-JP']), locale);
  }
  assert.equal(i18n.resolveLanguage('auto', ['de-DE', 'ja-JP']), 'de');
  assert.equal(i18n.resolveLanguage('fr-FR', ['es-MX']), 'es');
});

test('automatic mode handles navigator language variants in order', () => {
  assert.equal(i18n.resolveLanguage('auto', ['en-US']), 'en');
  assert.equal(i18n.resolveLanguage('auto', ['es-MX']), 'es');
  assert.equal(i18n.resolveLanguage('auto', ['zh-Hant-HK']), 'zh-TW');
  assert.equal(i18n.resolveLanguage('auto', ['zh-Hans-SG']), 'zh-CN');
  assert.equal(i18n.resolveLanguage('auto', ['zh-HK']), 'zh-TW');
  assert.equal(i18n.resolveLanguage('auto', ['zh-MO']), 'zh-TW');
  assert.equal(i18n.resolveLanguage('auto', ['zh-TW']), 'zh-TW');
  assert.equal(i18n.resolveLanguage('auto', ['zh-CN']), 'zh-CN');
  assert.equal(i18n.resolveLanguage('auto', ['ja-JP']), 'ja');
  assert.equal(i18n.resolveLanguage('auto', ['de-AT']), 'de');
  assert.equal(i18n.resolveLanguage('auto', ['ru-RU']), 'ru');
  assert.equal(i18n.resolveLanguage('auto', ['ru']), 'ru');
  assert.equal(i18n.resolveLanguage('auto', ['fr-FR', 'zh-Hant-TW']), 'zh-TW');
  assert.equal(i18n.resolveLanguage('auto', []), 'en');
  assert.equal(i18n.resolveLanguage('auto', ['fr-FR', 'it-IT']), 'en');
  assert.equal(i18n.resolveLanguage('auto', [null, 7, 'de']), 'de');
});

test('persisted language values normalize without resetting other settings', () => {
  assert.equal(i18n.normalizeLanguagePreference('auto'), 'auto');
  assert.equal(i18n.normalizeLanguagePreference('zh-TW'), 'zh-TW');
  assert.equal(i18n.normalizeLanguagePreference('ru'), 'ru');
  assert.equal(i18n.normalizeLanguagePreference('fr-FR'), 'auto');
  assert.equal(i18n.normalizeLanguagePreference(undefined), 'auto');
});

test('follow-system and download node copy are simplified in every locale', () => {
  assert.equal(messages.MESSAGES['zh-CN']['language.auto'], '跟随系统');
  assert.equal(messages.MESSAGES['zh-TW']['language.auto'], '跟隨系統');
  assert.equal(messages.MESSAGES.en['language.auto'], 'Follow system');
  assert.equal(messages.MESSAGES.ja['language.auto'], 'システムに従う');
  assert.equal(messages.MESSAGES.de['language.auto'], 'System folgen');
  assert.equal(messages.MESSAGES.es['language.auto'], 'Seguir el sistema');
  assert.equal(messages.MESSAGES.ru['language.auto'], 'Как в системе');
  for (const locale of LOCALES) {
    const dictionary = messages.MESSAGES[locale];
    assert.notEqual(dictionary['language.auto'], dictionary['language.gameAuto']);
    assert.ok(dictionary['gameText.mirrorGlobal'].trim().length > 0, locale);
    assert.ok(dictionary['gameText.mirrorFollowGlobal'].trim().length > 0, locale);
    assert.ok(dictionary['gameText.mirrorSave'].trim().length > 0, locale);
  }
});

test('game language follows the interface only in automatic mode', () => {
  assert.equal(i18n.resolveGameLanguage('auto', 'ru'), 'ru');
  assert.equal(i18n.resolveGameLanguage('auto', 'en'), 'en');
  assert.equal(i18n.resolveGameLanguage('de', 'ru'), 'de');
  assert.equal(i18n.resolveGameLanguage('ru', 'en'), 'ru');
  assert.equal(i18n.resolveGameLanguage(undefined, 'ja'), 'ja');
  assert.equal(i18n.resolveGameLanguage('fr-FR', 'ru'), 'ru');
});

test('all dictionaries expose the complete key and placeholder contract', () => {
  const baseKeys = Object.keys(messages.MESSAGES.en).sort();
  assert.ok(baseKeys.length > 150);
  for (const locale of LOCALES) {
    const dictionary = messages.MESSAGES[locale];
    assert.deepEqual(Object.keys(dictionary).sort(), baseKeys, locale);
    for (const key of baseKeys) {
      assert.equal(
        typeof dictionary[key],
        'string',
        `${locale} ${key} must be a string`,
      );
      assert.ok(dictionary[key].trim().length > 0, `${locale} ${key} is empty`);
      assert.deepEqual(
        placeholders(dictionary[key]),
        placeholders(messages.MESSAGES.en[key]),
        `${locale} ${key} placeholders`,
      );
    }
  }
  for (const locale of ['en', 'de', 'es', 'ru']) {
    for (const [key, value] of Object.entries(messages.MESSAGES[locale])) {
      assert.ok(!/\p{Script=Han}/u.test(value), `${locale} ${key} leaks Han text`);
    }
  }
});

test('interpolation fills named parameters and leaves unknown ones intact', () => {
  assert.equal(
    i18n.t('en', 'home.resumeMeta', { map: 'North', count: 12 }),
    'North · 12 players',
  );
  assert.equal(
    i18n.interpolate('{a}-{b}', { a: 'x' }),
    'x-{b}',
  );
  assert.equal(i18n.languageEndonym('zh-TW'), '繁體中文');
  assert.equal(i18n.languageEndonym('ru'), 'Русский');
  assert.equal(i18n.t('de', 'settings.catalogCurrent', { version: '15.5' }), 'Aktuell · 15.5');
});

test('game text bulk labels use the agreed translations in every locale', () => {
  assert.equal(messages.MESSAGES['zh-CN']['gameText.downloadAll'], '全部下载/更新');
  assert.equal(messages.MESSAGES['zh-CN']['gameText.downloadSelected'], '下载/更新选中');
  assert.equal(messages.MESSAGES['zh-CN']['gameText.selectAll'], '全选');
  for (const locale of LOCALES) {
    const dictionary = messages.MESSAGES[locale];
    assert.ok(dictionary['gameText.downloadAll'].trim().length > 0, locale);
    assert.ok(dictionary['gameText.downloadSelected'].trim().length > 0, locale);
    assert.ok(dictionary['gameText.selectAll'].trim().length > 0, locale);
    if (locale !== 'en') {
      assert.notEqual(
        dictionary['gameText.selectAll'],
        messages.MESSAGES.en['gameText.selectAll'],
        `${locale} select-all label`,
      );
    }
  }
});

test('Russian copy is translated instead of falling back to English', () => {
  const sharedEnglish = new Set([
    'app.windowTitle',
    'app.name',
    'home.liveSample',
    'profile.wowsNumbers',
    'profile.proships',
    'profile.cryships',
    'table.tagBot',
    'status.bot',
    'table.shipTitle',
    'chart.tipTitle',
    'chart.pointLabel',
    'region.ru',
    'gameText.mirrorGithub',
    'gameText.mirrorGitlab',
    'gameText.mirrorGitee',
    'about.feedbackIssues',
    'about.feedbackDiscord',
  ]);
  for (const key of Object.keys(messages.MESSAGES.en)) {
    if (sharedEnglish.has(key)) {
      continue;
    }
    assert.notEqual(
      messages.MESSAGES.ru[key],
      messages.MESSAGES.en[key],
      `ru ${key} still uses English`,
    );
    assert.ok(
      /\p{Script=Cyrillic}/u.test(messages.MESSAGES.ru[key]),
      `ru ${key} has no Russian text: ${messages.MESSAGES.ru[key]}`,
    );
  }
  assert.equal(messages.MESSAGES.ru['table.tagBot'], 'AI');
  assert.equal(messages.MESSAGES.ru['status.bot'], 'AI');
  assert.ok(!/\bбот/i.test(messages.MESSAGES.ru['table.botTitle']));

  for (const locale of LOCALES) {
    const dictionary = messages.MESSAGES[locale];
    assert.ok(dictionary['settings.gameLanguage'].trim().length > 0, locale);
    assert.notEqual(
      dictionary['settings.language'],
      dictionary['settings.gameLanguage'],
      `${locale} names the two language selectors apart`,
    );
    assert.ok(dictionary['language.gameAuto'].trim().length > 0, locale);
  }
  assert.equal(messages.MESSAGES.en['settings.language'], 'Interface language');
  assert.equal(messages.MESSAGES.en['settings.gameLanguage'], 'Game language');
  assert.equal(messages.MESSAGES.ru['settings.language'], 'Язык интерфейса');
  assert.equal(messages.MESSAGES.ru['settings.gameLanguage'], 'Язык игры');
});

test('counted copy uses singular for one and plural otherwise', () => {
  const pairs = [
    ['home.resumeMetaOne', 'home.resumeMeta'],
    ['match.playersOne', 'match.players'],
    ['settings.catalogCountOne', 'settings.catalogCount'],
    ['table.rateTitleOne', 'table.rateTitle'],
  ];
  for (const locale of LOCALES) {
    for (const [one, many] of pairs) {
      assert.deepEqual(
        placeholders(messages.MESSAGES[locale][one]),
        placeholders(messages.MESSAGES[locale][many]),
        `${locale} ${one} placeholders`,
      );
    }
  }

  assert.equal(
    i18n.tPlural('en', 1, 'home.resumeMetaOne', 'home.resumeMeta', {
      map: 'North',
      count: 1,
    }),
    'North · 1 player',
  );
  assert.equal(
    i18n.tPlural('en', 2, 'home.resumeMetaOne', 'home.resumeMeta', {
      map: 'North',
      count: 2,
    }),
    'North · 2 players',
  );
  assert.equal(
    i18n.tPlural('es', 1, 'match.playersOne', 'match.players', { count: 1 }),
    '1 jugador',
  );
  assert.equal(
    i18n.tPlural('es', 2, 'match.playersOne', 'match.players', { count: 2 }),
    '2 jugadores',
  );
  assert.equal(
    i18n.tPlural('de', 1, 'settings.catalogCountOne', 'settings.catalogCount', {
      count: 1,
    }),
    '1 Schiff',
  );
  assert.equal(
    i18n.tPlural('de', 2, 'settings.catalogCountOne', 'settings.catalogCount', {
      count: 2,
    }),
    '2 Schiffe',
  );
  assert.equal(
    i18n.tPlural('en', 1, 'table.rateTitleOne', 'table.rateTitle', {
      scope: 'Account',
      battles: 1,
      rate: '50.0%',
      damage: '50,000',
    }),
    'Account 1 battle · win rate 50.0% · average 50,000',
  );
  assert.equal(
    i18n.tPlural('en', 2, 'table.rateTitleOne', 'table.rateTitle', {
      scope: 'Account',
      battles: 2,
      rate: '50.0%',
      damage: '50,000',
    }),
    'Account 2 battles · win rate 50.0% · average 50,000',
  );

  const pluralAfterOne = /1 (players|ships|battles|Schiffe|buques|partidas|Gefechte|jugadores)/;
  for (const locale of LOCALES) {
    const rendered = [
      i18n.tPlural(locale, 1, 'home.resumeMetaOne', 'home.resumeMeta', {
        map: 'North',
        count: 1,
      }),
      i18n.tPlural(locale, 1, 'match.playersOne', 'match.players', { count: 1 }),
      i18n.tPlural(locale, 1, 'settings.catalogCountOne', 'settings.catalogCount', {
        count: 1,
      }),
      i18n.tPlural(locale, 1, 'table.rateTitleOne', 'table.rateTitle', {
        scope: 'X',
        battles: 1,
        rate: '50.0%',
        damage: '1',
      }),
    ].join(' ');
    assert.ok(!pluralAfterOne.test(rendered), `${locale}: ${rendered}`);
  }
  assert.equal(
    i18n.tPlural('zh-CN', 1, 'match.playersOne', 'match.players', { count: 1 }),
    '1 人',
  );
  assert.equal(
    i18n.tPlural('ja', 2, 'settings.catalogCountOne', 'settings.catalogCount', {
      count: 2,
    }),
    '2 隻',
  );
});

test('Russian counted nouns use one, few and many forms', () => {
  const category = new Intl.PluralRules('ru');
  const expected = [
    [1, 'one'],
    [2, 'few'],
    [5, 'many'],
    [11, 'many'],
    [21, 'one'],
  ];
  for (const [count, name] of expected) {
    assert.equal(category.select(count), name, `Intl.PluralRules ru ${count}`);
  }

  const playerForms = [
    [1, '1 игрок'],
    [2, '2 игрока'],
    [5, '5 игроков'],
    [11, '11 игроков'],
    [21, '21 игрок'],
  ];
  for (const [count, text] of playerForms) {
    assert.equal(
      i18n.tPlural('ru', count, 'match.playersOne', 'match.players', {
        count,
      }),
      text,
      `players ${count}`,
    );
    assert.equal(
      i18n.tPlural('ru', count, 'home.resumeMetaOne', 'home.resumeMeta', {
        map: 'Север',
        count,
      }),
      `Север · ${text}`,
      `resume ${count}`,
    );
  }

  const shipForms = [
    [1, '1 корабль'],
    [2, '2 корабля'],
    [5, '5 кораблей'],
    [11, '11 кораблей'],
    [21, '21 корабль'],
  ];
  for (const [count, text] of shipForms) {
    assert.equal(
      i18n.tPlural(
        'ru',
        count,
        'settings.catalogCountOne',
        'settings.catalogCount',
        { count },
      ),
      text,
      `ships ${count}`,
    );
  }

  for (const [count, noun] of [
    [1, 'бой'],
    [2, 'боя'],
    [5, 'боёв'],
    [11, 'боёв'],
    [21, 'бой'],
  ]) {
    const rendered = i18n.tPlural(
      'ru',
      count,
      'table.rateTitleOne',
      'table.rateTitle',
      {
        scope: 'Аккаунт',
        battles: count,
        rate: '50,0 %',
        damage: '50 000',
      },
    );
    assert.ok(
      rendered.startsWith(`Аккаунт ${count} ${noun} ·`),
      `${count}: ${rendered}`,
    );
  }
});

test('numbers, percentages and clock times follow the active locale', () => {
  assert.equal(format.formatNumber(1234567, 'en'), '1,234,567');
  assert.equal(format.formatNumber(1234567, 'de'), '1.234.567');
  assert.equal(format.formatNumber(1234567, 'es'), '1.234.567');
  assert.equal(format.formatNumber(1234567, 'zh-CN'), '1,234,567');
  assert.equal(format.formatNumber(1234567, 'zh-TW'), '1,234,567');
  assert.equal(format.formatNumber(1234567, 'ru').replace(/\s/g, ' '), '1 234 567');
  assert.equal(format.formatDamage(9876.6, 'de'), '9.877');
  assert.equal(format.formatDamage(9876.6, 'ru').replace(/\s/g, ' '), '9 877');
  assert.equal(format.formatRate(54.3, 'en'), '54.3%');
  assert.equal(format.formatRate(54.3, 'ru').replace(/\s/g, ''), '54,3%');
  assert.equal(format.formatRate(54.3, 'de').replace(/\s/g, ''), '54,3%');
  assert.equal(format.formatRate(54.3, 'es').replace(/\s/g, ''), '54,3%');
  assert.equal(format.formatRate(0, 'zh-CN'), '0.0%');
  assert.equal(format.formatRate(null, 'ja'), '—');
  assert.equal(format.formatPercent(30, 'de').replace(/\s/g, ''), '30%');
  assert.equal(format.formatPercent(30, 'ru').replace(/\s/g, ''), '30%');
  const clock = format.formatClock(new Date(2026, 11, 14, 21, 8, 5), 'de');
  assert.ok(/21[:.]08/.test(clock), clock);
});

test('known maps, modes, regions and classes are translated but unknown ids stay raw', () => {
  const rawMap = 'spaces/s02_Naval_Defense';
  assert.equal(format.mapTitle(rawMap, 'en'), 'Naval Defense');
  assert.equal(format.mapTitle(rawMap, 'de'), 'Marineverteidigung');
  assert.equal(format.mapTitle(rawMap, 'es'), 'Defensa naval');
  assert.equal(format.mapTitle(rawMap, 'ja'), '海軍防衛');
  assert.equal(format.mapTitle(rawMap, 'zh-TW'), '海軍防禦');
  assert.equal(format.mapTitle(rawMap, 'ru'), 'Морская оборона');
  assert.equal(format.mapTitle(null, 'en'), 'Unknown map');
  assert.equal(format.mapTitle(null, 'ru'), 'Неизвестная карта');
  assert.equal(
    format.mapTitle('spaces/99_custom_arena', 'de'),
    'custom arena',
  );
  assert.notEqual(format.mapTitle('spaces/99_custom_arena', 'de'), 'Unbekannte Karte');

  assert.equal(format.modeLabel('randombattle', 'en'), 'Random battle');
  assert.equal(format.modeLabel('pvp', 'de'), 'Standardgefecht');
  assert.equal(format.modeLabel('coop', 'es'), 'Partida cooperativa');
  assert.equal(format.modeLabel('randombattle', 'ru'), 'Случайный бой');
  assert.equal(format.modeLabel('coop', 'ru'), 'Кооперативный бой');
  assert.equal(format.modeLabel('unknown_mode', 'en'), 'unknown mode');
  assert.equal(format.modeLabel(null, 'zh-TW'), '未知模式');
  assert.equal(format.modeLabel(null, 'ru'), 'Неизвестный режим');

  assert.equal(format.regionLabel('asia', 'en'), 'Asia');
  assert.equal(format.regionLabel('na', 'de'), 'Nordamerika');
  assert.equal(format.regionLabel('ru', 'zh-TW'), '俄服');
  assert.equal(format.regionLabel('asia', 'ru'), 'Азия');
  assert.equal(format.regionLabel('ru', 'ru'), 'RU');

  assert.equal(format.shipClassLabel('en', '驱逐舰'), 'Destroyer');
  assert.equal(format.shipClassLabel('de', '航空母舰'), 'Flugzeugträger');
  assert.equal(format.shipClassLabel('es', '潜艇'), 'Submarino');
  assert.equal(format.shipClassLabel('zh-TW', '战列舰'), '戰列艦');
  assert.equal(format.shipClassLabel('ru', '驱逐舰'), 'Эсминец');
  assert.equal(format.shipClassLabel('ru', '航空母舰'), 'Авианосец');
  assert.equal(format.shipClassLabel('en', 'unknown-class'), 'Unknown type');
  assert.equal(format.shipClassLabel('ru', 'unknown-class'), 'Неизвестный тип');
  assert.equal(format.tierNumeral(1), 'I');
  assert.equal(format.tierNumeral(4), 'IV');
  assert.equal(format.tierNumeral(8), 'VIII');
  assert.equal(format.tierNumeral(10), 'X');
  assert.equal(format.tierNumeral(11), '★');
  assert.equal(format.tierNumeral(0), null);
  assert.equal(format.tierNumeral(12), null);
  assert.equal(format.tierNumeral(null), null);
  assert.equal(format.tierLabel('en', 10), 'Tier X');
  assert.equal(format.tierLabel('zh-TW', 10), 'X 級');
  assert.equal(format.tierLabel('en', 11), 'Tier ★');
  assert.equal(format.tierLabel('en', null), 'Unknown tier');
  assert.equal(format.tierLabel('ru', 10), 'Уровень X');
  assert.equal(format.tierLabel('ru', null), 'Неизвестный уровень');
});

test('class ranking, grouping and sorting stay independent of display language', () => {
  assert.equal(stats.classRank('航空母舰'), 0);
  assert.equal(stats.classRank('Aircraft Carrier'), 0);
  assert.equal(stats.classRank('Flugzeugträger'), 0);
  assert.equal(stats.classRank('战列舰'), 1);
  assert.equal(stats.classRank('巡洋舰'), 2);
  assert.equal(stats.classRank('驱逐舰'), 3);
  assert.equal(stats.classRank('Destroyer'), 3);
  assert.equal(stats.classRank('Zerstörer'), 3);
  assert.equal(stats.classRank('潜艇'), 4);
  assert.equal(stats.classRank('辅助舰'), 5);
  assert.equal(stats.classRank('unknown'), 6);
  assert.equal(stats.classRank(null), 7);

  const rows = [
    row('Destroyer', '驱逐舰', 8),
    row('Battleship', '战列舰', 10),
    row('Unknown', null),
  ];
  const sorted = stats.sortRows(rows, { key: 'ship', direction: 'asc' }, 'account');
  assert.deepEqual(
    sorted.map((entry) => entry.player.name),
    ['Battleship', 'Destroyer', 'Unknown'],
  );
  const englishClasses = [
    row('Destroyer', 'Destroyer', 8),
    row('Battleship', 'Battleship', 10),
    row('Unknown', null),
  ];
  assert.deepEqual(
    stats
      .sortRows(englishClasses, { key: 'ship', direction: 'asc' }, 'account')
      .map((entry) => entry.player.name),
    ['Battleship', 'Destroyer', 'Unknown'],
  );
});

test('status notes and native errors localize at render time', () => {
  assert.equal(stats.statusNote('hidden', 'en'), 'Hidden');
  assert.equal(stats.statusNote('unavailable', 'de'), 'Keine Daten');
  assert.equal(stats.statusNote('error', 'zh-TW'), '失敗');
  assert.equal(stats.statusNote('ok', 'de'), '');

  const cases = [
    ['回放仍在写入或数据不完整：x。请稍后重试。', 'replayIncomplete'],
    ['结算名单仍为空，可能仍在写入；请等待回放文件更新后重试。', 'settlementEmpty'],
    ['该回放格式或版本暂不支持：x。', 'replayUnsupported'],
    ['回放数据无效：x。', 'invalidReplay'],
    ['找不到回放文件：C:\\x', 'fileMissing'],
    ['不支持的文件类型“txt”。', 'unsupportedFileType'],
    ['所选文件没有扩展名。', 'noExtension'],
    ['无法读取回放文件：x。', 'readFailed'],
    ['监控目录不存在或不可访问：C:\\x', 'monitorDirectory'],
    ['无法打开文件选择器：x', 'pickerFile'],
    ['无法打开目录选择器：x', 'pickerDirectory'],
    ['联网战绩查询未开启。请在设置中明确开启后再试。', 'networkDisabled'],
    ['未找到昵称为“x”的玩家', 'playerNotFound'],
    ['账号 ID 必须是数字', 'invalidAccountId'],
    ['舰艇 ID 必须是数字', 'invalidShipId'],
    ['战绩服务请求超时', 'timeout'],
    ['无法连接战绩服务：x', 'network'],
    ['战绩服务返回错误：HTTP 500', 'service'],
    ['无法解析战绩数据：x', 'decode'],
    ['无法保存设置：x', 'saveSettings'],
    ['无法读取设置，已使用离线默认值：x', 'loadSettings'],
    ['无法读取舰艇名称表，将显示原始 ID：x', 'catalogRead'],
    ['无法连接舰艇目录服务器：x。请检查网络后重试。', 'catalogNetwork'],
    ['舰艇目录服务器返回异常状态（HTTP 500）。', 'catalogHttp'],
    ['舰艇目录 SHA-256 校验失败，已取消更新并保留本地目录。', 'catalogDigest'],
    ['舰艇目录压缩包缺少 wg.json，已取消更新。', 'catalogArchive'],
    ['下载内容超过允许大小，已取消更新并保留本地目录。', 'catalogArchive'],
    ['舰艇目录数据无效：x。已保留本地目录。', 'catalogInvalid'],
    ['无法写入舰艇目录缓存：x。请检查磁盘权限后重试。', 'catalogCache'],
  ];
  for (const [raw, expected] of cases) {
    assert.equal(errors.classifyError(raw), expected, raw);
    const english = errors.localizeError('en', raw, 'generic');
    assert.ok(english.length > 0);
    assert.ok(!/\p{Script=Han}/u.test(english), `${expected} leaked Han text`);
    const german = errors.localizeError('de', raw, 'generic');
    assert.ok(!/\p{Script=Han}/u.test(german));
    const russian = errors.localizeError('ru', raw, 'generic');
    assert.ok(russian.length > 0);
    assert.ok(!/\p{Script=Han}/u.test(russian));
    const traditional = errors.localizeError('zh-TW', raw, 'generic');
    assert.ok(!traditional.includes('回放'), `${expected} used Simplified wording`);
    assert.equal(errors.localizeError('zh-CN', raw, 'generic'), raw);
  }

  assert.equal(
    errors.localizeError('en', new Error('unexpected failure'), 'generic'),
    i18n.t('en', 'error.generic'),
  );
  assert.equal(
    errors.localizeError('de', 'unexpected failure', 'saveSettings'),
    i18n.t('de', 'error.saveSettings'),
  );
  assert.equal(
    errors.localizeError('ru', 'unexpected failure', 'saveSettings'),
    i18n.t('ru', 'error.saveSettings'),
  );
  assert.equal(errors.errorMessageKey('timeout'), 'error.timeout');
});

test('AI player labels avoid robot wording in every locale', () => {
  const forbidden = /\u673a\u5668\u4eba|\u6a5f\u5668\u4eba|\u30dc\u30c3\u30c8|\bbots?\b/i;
  for (const locale of LOCALES) {
    const dictionary = messages.MESSAGES[locale];
    assert.equal(dictionary['table.tagBot'], 'AI', locale);
    assert.equal(dictionary['status.bot'], 'AI', locale);
    for (const key of ['table.tagBot', 'status.bot', 'table.botTitle']) {
      assert.ok(
        !forbidden.test(dictionary[key]),
        `${locale} ${key} still uses robot wording: ${dictionary[key]}`,
      );
    }
  }
});

test('Chinese copy uses 友军/友軍 and 您 across the whole interface', () => {
  const zhCN = messages.MESSAGES['zh-CN'];
  const zhTW = messages.MESSAGES['zh-TW'];
  assert.equal(zhCN['match.teamAlly'], '友军');
  assert.equal(zhCN['match.teamEnemy'], '敌军');
  assert.equal(zhCN['chart.legendAlly'], '友军');
  assert.equal(zhCN['chart.legendEnemy'], '敌军');
  assert.equal(zhCN['table.tagSelf'], '您');
  assert.equal(zhTW['match.teamAlly'], '友軍');
  assert.equal(zhTW['match.teamEnemy'], '敵軍');
  assert.equal(zhTW['chart.legendAlly'], '友軍');
  assert.equal(zhTW['chart.legendEnemy'], '敵軍');
  assert.equal(zhTW['table.tagSelf'], '您');

  for (const [locale, forbidden] of [
    ['zh-CN', ['你', '友方', '敌方']],
    ['zh-TW', ['你', '友方', '敵方']],
  ]) {
    for (const [key, value] of Object.entries(messages.MESSAGES[locale])) {
      for (const word of forbidden) {
        assert.ok(!value.includes(word), `${locale} ${key} still contains ${word}`);
      }
    }
  }
});

test('retry copy names failed statistics requests in every locale', () => {
  const expected = {
    'zh-CN': ['重查失败战绩', '重查失败战绩'],
    'zh-TW': ['重查失敗戰績', '重查失敗戰績'],
    en: ['Retry failed stats', 'Retry failed'],
    ja: ['失敗した戦績を再取得', '失敗分を再取得'],
    de: ['Fehlgeschlagene Statistiken erneut abrufen', 'Fehler erneut'],
    es: ['Reintentar estadísticas fallidas', 'Repetir fallos'],
    ru: ['Повторить неудачные запросы', 'Повторить'],
  };
  for (const [locale, [chartLabel, commandLabel]] of Object.entries(expected)) {
    const dictionary = messages.MESSAGES[locale];
    assert.equal(dictionary['match.retryFailed'], chartLabel, locale);
    assert.equal(dictionary['match.retry'], commandLabel, locale);
    assert.ok(
      dictionary['match.retryTitle'].length > dictionary['match.retry'].length,
      `${locale} retry title explains the scope`,
    );
  }
  assert.ok(messages.MESSAGES.en['match.retryTitle'].includes('failed'));
  assert.ok(messages.MESSAGES['zh-CN']['match.retryTitle'].includes('失败'));
});

test('server labels are localized independently of client names', () => {
  assert.equal(format.clientLabel('wargaming'), 'World of Warships');
  assert.equal(format.clientLabel('lesta'), 'Мир кораблей');
  const expected = {
    en: { asia: 'Asia', eu: 'EU', na: 'NA', ru: 'RU' },
    'zh-CN': { asia: '亚服', eu: '欧服', na: '美服', ru: '俄服' },
    'zh-TW': { asia: '亞服', eu: '歐服', na: '美服', ru: '俄服' },
    ja: { asia: 'アジア', eu: 'ヨーロッパ', na: '北米', ru: 'ロシア' },
    de: { asia: 'Asien', eu: 'Europa', na: 'Nordamerika', ru: 'Russland' },
    es: { asia: 'Asia', eu: 'Europa', na: 'Norteamérica', ru: 'Rusia' },
    ru: { asia: 'Азия', eu: 'Европа', na: 'Северная Америка', ru: 'RU' },
  };
  for (const locale of LOCALES) {
    for (const [region, label] of Object.entries(expected[locale])) {
      assert.equal(format.regionLabel(region, locale), label, `${locale} ${region}`);
      assert.equal(messages.MESSAGES[locale][`region.${region}`], label);
    }
    const body = messages.MESSAGES[locale]['regionDialog.body'];
    assert.ok(
      !body.includes('World of Warships') && !body.includes('Мир кораблей'),
      `${locale} region dialog repeats the game name`,
    );
  }
});

test('settings copy names client type, auto detection and manual selection', () => {
  const expected = {
    'zh-CN': {
      clientType: '客户端类型',
      auto: '自动识别',
      manual: '手动指定',
      unknown: '未识别，将使用手动指定的客户端',
    },
    'zh-TW': {
      clientType: '用戶端類型',
      auto: '自動識別',
      manual: '手動指定',
      unknown: '未識別，將使用手動指定的用戶端',
    },
    en: {
      clientType: 'Client type',
      auto: 'Auto-detect',
      manual: 'Manual select',
      unknown: 'Not detected, using the manually selected client',
    },
    ja: {
      clientType: 'クライアントの種類',
      auto: '自動検出',
      manual: '手動指定',
      unknown: '未検出のため手動指定のクライアントを使用',
    },
    de: {
      clientType: 'Client-Typ',
      auto: 'Automatisch erkennen',
      manual: 'Manuell wählen',
      unknown: 'Nicht erkannt, manuell gewählter Client wird verwendet',
    },
    es: {
      clientType: 'Tipo de cliente',
      auto: 'Detectar automáticamente',
      manual: 'Seleccionar manualmente',
      unknown: 'No detectado, se usa el cliente elegido manualmente',
    },
    ru: {
      clientType: 'Тип клиента',
      auto: 'Автоопределение',
      manual: 'Выбрать вручную',
      unknown: 'Не обнаружен, используется выбранный вручную клиент',
    },
  };
  const removed = [
    'settings.fallbackClient',
    'settings.fallbackHelp',
    'settings.regionAuto',
    'settings.regionManual',
    'settings.regionFixed',
  ];
  for (const locale of LOCALES) {
    const dictionary = messages.MESSAGES[locale];
    const copy = expected[locale];
    assert.equal(dictionary['settings.detectedClient'], copy.clientType, locale);
    assert.equal(dictionary['settings.autoDetect'], copy.auto, locale);
    assert.equal(dictionary['settings.manualSelect'], copy.manual, locale);
    assert.equal(dictionary['settings.detectionUnknown'], copy.unknown, locale);
    assert.ok(dictionary['settings.manualHelp'].trim().length > 0, locale);
    for (const key of removed) {
      assert.ok(!(key in dictionary), `${locale} still exposes ${key}`);
    }
  }
});

test('defensive privacy boilerplate and its redundant keys stay removed', () => {
  const removed = [
    'optin.quiet',
    'optin.currentReplay',
    'optin.monitoredClient',
    'settings.detectionHelp',
    'language.help',
    'settings.regionHelpRoster',
    'settings.regionHelpClient',
  ];
  const forbidden = [
    'credentials',
    'never uploaded',
    'made-up values',
    '凭据',
    '不上传',
    '不上傳',
    '憑證',
    '認証情報',
    '数値を作りません',
    'Zugangsdaten',
    'erfundene',
    'credenciales',
    'inventar valores',
    'SHA-256',
  ];
  for (const locale of LOCALES) {
    const dictionary = messages.MESSAGES[locale];
    for (const key of removed) {
      assert.ok(!(key in dictionary), `${locale} still exposes ${key}`);
    }
    for (const [key, value] of Object.entries(dictionary)) {
      for (const phrase of forbidden) {
        assert.ok(
          !value.toLowerCase().includes(phrase.toLowerCase()),
          `${locale} ${key} keeps defensive copy: ${phrase}`,
        );
      }
    }
  }
  assert.equal(
    messages.MESSAGES['zh-CN']['update.unconfigured'],
    '更新渠道尚未启用',
  );
});

test('network opt-in keeps actual lookup inputs and the settings toggle', () => {
  const expected = {
    'zh-CN': ['昵称', '账号', '舰艇 ID', '设置中关闭'],
    'zh-TW': ['暱稱', '帳號', '艦艇 ID', '設定中關閉'],
    en: ['nicknames', 'account IDs', 'ship IDs', 'turn this off in Settings'],
    ja: ['ニックネーム', 'アカウント ID', '艦艇 ID', '設定からいつでも無効'],
    de: ['Nicknamen', 'Konto-IDs', 'Schiff-IDs', 'in den Einstellungen ausschalten'],
    es: ['apodos', 'ID de cuenta', 'ID de buque', 'Ajustes'],
    ru: ['псевдонимы', 'ID аккаунта', 'ID корабля', 'настройках'],
  };
  for (const locale of LOCALES) {
    const body = messages.MESSAGES[locale]['optin.body'];
    assert.ok(body.includes('{region}'), `${locale} names the service region`);
    for (const phrase of expected[locale]) {
      assert.ok(body.includes(phrase), `${locale} opt-in names ${phrase}`);
    }
  }
});

test('update copy covers every status and warns before installing', () => {
  const closing = {
    'zh-CN': '应用将关闭',
    'zh-TW': '應用程式將關閉',
    en: 'will close',
    ja: '終了します',
    de: 'geschlossen',
    es: 'se cerrará',
    ru: 'закроется',
  };
  const unconfigured = {
    'zh-CN': '更新渠道尚未启用',
    'zh-TW': '更新管道尚未啟用',
    en: 'Update channel is not enabled',
    ja: '更新チャネルは有効になっていません',
    de: 'Update-Kanal ist nicht aktiviert',
    es: 'El canal de actualizaciones no está activado',
    ru: 'Канал обновлений не включён',
  };
  for (const locale of LOCALES) {
    const dictionary = messages.MESSAGES[locale];
    assert.equal(dictionary['update.unconfigured'], unconfigured[locale]);
    assert.equal(dictionary['update.error.unconfigured'], unconfigured[locale]);
    assert.ok(
      dictionary['update.installWarning'].includes(closing[locale]),
      `${locale} install warning names the app closing`,
    );
    for (const key of [
      'update.available',
      'update.installAria',
      'update.homeAvailable',
    ]) {
      assert.ok(
        dictionary[key].includes('{version}'),
        `${locale} ${key} names the offered version`,
      );
    }
    for (const [key, value] of Object.entries(dictionary)) {
      if (!key.startsWith('update.')) {
        continue;
      }
      assert.ok(
        !/[;:]/.test(value),
        `${locale} ${key} uses a prose separator`,
      );
    }
  }
});

test('the ship name list and project license use the current wording', () => {
  const expected = {
    'zh-CN': { heading: '舰艇名称列表', auto: '启动时更新舰艇名称列表' },
    'zh-TW': { heading: '艦艇名稱清單', auto: '啟動時更新艦艇名稱清單' },
    en: { heading: 'Ship names', auto: 'Update ship name list at startup' },
    ja: { heading: '艦艇名の一覧', auto: '起動時に艦艇名の一覧を更新' },
    de: { heading: 'Schiffsnamen', auto: 'Schiffsnamen beim Start aktualisieren' },
    es: {
      heading: 'Nombres de buques',
      auto: 'Actualizar los nombres de buques al iniciar',
    },
    ru: {
      heading: 'Названия кораблей',
      auto: 'Обновлять список названий кораблей при запуске',
    },
  };
  for (const locale of LOCALES) {
    const dictionary = messages.MESSAGES[locale];
    assert.equal(dictionary['settings.catalog'], expected[locale].heading, locale);
    assert.equal(
      dictionary['settings.catalogAutoLabel'],
      expected[locale].auto,
      locale,
    );
    assert.ok(dictionary['settings.catalog'].trim().length > 0, locale);
    assert.ok(dictionary['about.license'].includes('GNU GPL 3.0'), locale);
    assert.ok(
      !/OpenKorabli|Tomato\s?Radar|ApeRadar/.test(dictionary['about.license']),
      `${locale} license names only this project`,
    );
    assert.ok(
      !/\b(catalog|catalogue|catálogo|カタログ|Katalog)\b/i.test(
        `${dictionary['settings.catalog']} ${dictionary['settings.catalogAutoLabel']}`,
      ) ||
        locale === 'ja',
      `${locale} ship name labels do not call it a catalog`,
    );
  }
});

test('long folder paths keep both ends on the monitor tile', () => {
  const short = 'C:\\Games\\replays';
  assert.equal(format.truncatePath(short), short);
  const long =
    'C:\\Users\\Mikha\\Documents\\Games\\World of Warships\\replays\\versions\\15.4\\very long player folder name\\replays';
  const shown = format.truncatePath(long);
  assert.ok(shown.includes('…'));
  assert.ok(shown.startsWith('C:\\Users\\Mikha'));
  assert.ok(shown.endsWith('name\\replays'));
  assert.ok(shown.length < long.length);
  assert.equal(format.truncatePath(''), '');
});

test('new ship name list diagnostics stay recognized', () => {
  const cases = [
    ['无法读取舰艇名称列表，将显示原始 ID：x', 'catalogRead'],
    ['无法连接舰艇名称列表服务器：x', 'catalogNetwork'],
    ['舰艇名称列表服务器返回异常状态（HTTP 500）。', 'catalogHttp'],
    ['舰艇名称列表 SHA-256 校验失败，已保留本地列表。', 'catalogDigest'],
    ['舰艇名称列表的清单或压缩包无效，已保留本地列表。', 'catalogArchive'],
    ['舰艇名称列表数据无效：x。已保留本地列表。', 'catalogInvalid'],
    ['无法写入舰艇名称列表缓存：x。请检查磁盘权限后重试。', 'catalogCache'],
  ];
  for (const [raw, expected] of cases) {
    assert.equal(errors.classifyError(raw), expected, raw);
    assert.ok(errors.localizeError('de', raw).length > 0);
    assert.equal(errors.localizeError('zh-CN', raw), raw);
  }
});
