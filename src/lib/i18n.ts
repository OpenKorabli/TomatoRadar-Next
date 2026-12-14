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

/**
 * Chooses a singular or plural message for the few counted nouns that need
 * it. Chinese and Japanese dictionaries provide the same wording in both
 * slots, which keeps every language on one contract.
 */
export function tPlural(
  locale: Locale,
  count: number,
  oneKey: MessageKey,
  manyKey: MessageKey,
  parameters: Readonly<Record<string, string | number>> = {},
): string {
  return t(locale, count === 1 ? oneKey : manyKey, parameters);
}

/** Endonym shown in selectors, independent of the active language. */
export function languageEndonym(locale: Locale): string {
  return LANGUAGE_ENDONYMS[locale];
}
