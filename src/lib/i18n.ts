import {
  LANGUAGE_ENDONYMS,
  LOCALES,
  MESSAGES,
  type Language,
  type Locale,
  type MessageKey,
} from './messages';

export {
  LANGUAGE_ENDONYMS,
  LOCALES,
  MESSAGES,
  type Language,
  type Locale,
  type MessageKey,
};

const LOCALE_SET: ReadonlySet<string> = new Set(LOCALES);

export function isLocale(value: unknown): value is Locale {
  return typeof value === 'string' && LOCALE_SET.has(value);
}

/**
 * Maps a system language tag to one of the supported locales.
 *
 * Handles common navigator variants such as `en-US`, `es-MX`,
 * `zh-Hant-HK` and `zh-Hans-SG`. Traditional Chinese is chosen for
 * Hong Kong, Macao, Taiwan and any explicit Hant tag.
 */
export function normalizeLocale(value: unknown): Locale | null {
  if (typeof value !== 'string' || value.trim().length === 0) {
    return null;
  }
  const tag = value.trim().replace(/_/g, '-').toLowerCase();
  const parts = tag.split('-');
  const language = parts[0];
  const rest = parts.slice(1).join('-');
  switch (language) {
    case 'zh':
      if (/(hant|tw|hk|mo)/.test(rest)) {
        return 'zh-TW';
      }
      return 'zh-CN';
    case 'en':
      return 'en';
    case 'ja':
      return 'ja';
    case 'de':
      return 'de';
    case 'es':
      return 'es';
    case 'ru':
      return 'ru';
    default:
      return null;
  }
}

/** Keeps a persisted language value valid without discarding other settings. */
export function normalizeLanguagePreference(value: unknown): Language {
  if (value === 'auto') {
    return 'auto';
  }
  return isLocale(value) ? value : 'auto';
}

/**
 * Resolves the active UI locale from the saved preference and the browser's
 * ordered language list. Explicit choices win. Automatic mode takes the first
 * supported system language and falls back to English.
 */
export function resolveLanguage(
  preference: unknown,
  systemLanguages: readonly unknown[] = [],
): Locale {
  const normalized = normalizeLanguagePreference(preference);
  if (normalized !== 'auto') {
    return normalized;
  }
  for (const candidate of systemLanguages) {
    const locale = normalizeLocale(candidate);
    if (locale !== null) {
      return locale;
    }
  }
  return 'en';
}

/**
 * Resolves the game-side locale used for map names, modes, ship names and
 * ship class terms.
 *
 * `auto` follows the already resolved interface locale, while every explicit
 * choice stays independent of the interface language.
 */
export function resolveGameLanguage(
  preference: unknown,
  interfaceLocale: Locale,
): Locale {
  const normalized = normalizeLanguagePreference(preference);
  return normalized === 'auto' ? interfaceLocale : normalized;
}

/** Replaces named `{placeholders}`. Unknown placeholders stay visible. */
export function interpolate(
  template: string,
  parameters: Readonly<Record<string, string | number>> = {},
): string {
  return template.replace(/\{([a-zA-Z0-9_]+)\}/g, (match, name: string) =>
    Object.prototype.hasOwnProperty.call(parameters, name)
      ? String(parameters[name])
      : match,
  );
}

/** Looks up one message and fills its parameters. */
export function t(
  locale: Locale,
  key: MessageKey,
  parameters: Readonly<Record<string, string | number>> = {},
): string {
  return interpolate(MESSAGES[locale][key], parameters);
}

const pluralRules = new Map<string, Intl.PluralRules>();

function pluralRule(locale: Locale): Intl.PluralRules {
  const cached = pluralRules.get(locale);
  if (cached) {
    return cached;
  }
  const rule = new Intl.PluralRules(locale);
  pluralRules.set(locale, rule);
  return rule;
}

/**
 * Chooses a plural message for every counted noun.
 *
 * The plural category comes from `Intl.PluralRules`, so Russian picks its
 * one, few and many forms for counts such as 1, 2, 5, 11 and 21. The `…Few`
 * key is derived from the many key; languages without a few form keep using
 * their one and many wording.
 */
export function tPlural(
  locale: Locale,
  count: number,
  oneKey: MessageKey,
  manyKey: MessageKey,
  parameters: Readonly<Record<string, string | number>> = {},
): string {
  const category = pluralRule(locale).select(count);
  if (category === 'one') {
    return t(locale, oneKey, parameters);
  }
  if (category === 'few') {
    const fewKey = `${manyKey}Few` as MessageKey;
    if (Object.prototype.hasOwnProperty.call(MESSAGES[locale], fewKey)) {
      return t(locale, fewKey, parameters);
    }
  }
  return t(locale, manyKey, parameters);
}

/** Endonym shown in selectors, independent of the active language. */
export function languageEndonym(locale: Locale): string {
  return LANGUAGE_ENDONYMS[locale];
}
