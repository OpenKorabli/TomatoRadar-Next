import type {
  Client,
  CommunityMirror,
  GameTextLanguageStatus,
  GameTextMirrorPriorities,
  GameTextOrigin,
  GameTextSourceEntry,
  GameTextSourceLayer,
  GameTextSourceOrder,
  Mirror,
} from './api';
import type { Locale, MessageKey } from './i18n';

const SOURCE_KEYS: Record<GameTextOrigin, MessageKey> = {
  import: 'gameText.sourceImport',
  local: 'gameText.sourceLocal',
  download: 'gameText.sourceDownload',
  bundled: 'gameText.sourceBundled',
};

/** Localized source label key for an effective or managed source. */
export function gameTextSourceMessageKey(source: GameTextOrigin): MessageKey {
  return SOURCE_KEYS[source] ?? 'gameText.sourceBundled';
}

const ERROR_KEYS: Record<string, MessageKey> = {
  'game-text-network': 'gameText.errorNetwork',
  'game-text-http': 'gameText.errorHttp',
  'game-text-too-large': 'gameText.errorTooLarge',
  'game-text-invalid': 'gameText.errorInvalid',
  'game-text-language': 'gameText.errorLanguage',
  'game-text-unsupported': 'gameText.errorUnsupported',
  'game-text-untrusted': 'gameText.errorUntrusted',
  'game-text-storage': 'gameText.errorStorage',
  'game-text-read': 'gameText.errorRead',
  'game-text-picker': 'gameText.errorPicker',
  'game-text-not-found': 'gameText.errorNotFound',
  'game-text-source': 'gameText.errorSource',
};

/** Maps a stable backend code to a message key, never to raw internal text. */
export function gameTextErrorMessageKey(code: unknown): MessageKey {
  if (typeof code === 'string' && Object.prototype.hasOwnProperty.call(ERROR_KEYS, code)) {
    return ERROR_KEYS[code];
  }
  return 'gameText.errorGeneric';
}

const MIRROR_KEYS: Record<string, MessageKey> = {
  auto: 'gameText.mirrorAuto',
  github: 'gameText.mirrorGithub',
  gitlab: 'gameText.mirrorGitlab',
  gitee: 'gameText.mirrorGitee',
};

/** Localized label key for a community mirror or automatic selection. */
export function mirrorMessageKey(mirror: string): MessageKey {
  return MIRROR_KEYS[mirror] ?? 'gameText.mirrorAuto';
}

const MIRROR_ORDER: CommunityMirror[] = ['auto', 'github', 'gitlab', 'gitee'];

/** All fixed MK community download nodes in their canonical identifiers. */
export const GAME_TEXT_MIRRORS: readonly Mirror[] = ['github', 'gitlab', 'gitee'];

/** Whether an order is a complete permutation of the three fixed nodes. */
export function gameTextMirrorOrderValid(order: readonly unknown[]): order is Mirror[] {
  if (order.length !== GAME_TEXT_MIRRORS.length) {
    return false;
  }
  const seen = new Set<string>();
  for (const entry of order) {
    if (
      typeof entry !== 'string' ||
      !GAME_TEXT_MIRRORS.includes(entry as Mirror) ||
      seen.has(entry)
    ) {
      return false;
    }
    seen.add(entry);
  }
  return seen.size === GAME_TEXT_MIRRORS.length;
}

/** Moves one node up or down; returns the same array at a boundary. */
export function gameTextMoveMirror(
  order: readonly Mirror[],
  mirror: Mirror,
  direction: -1 | 1,
): Mirror[] {
  const index = order.indexOf(mirror);
  const target = index + direction;
  if (index < 0 || target < 0 || target >= order.length) {
    return order as Mirror[];
  }
  const next = [...order];
  [next[index], next[target]] = [next[target], next[index]];
  return next;
}

/** Effective full node order for one language: override, global, then default. */
export function gameTextEffectiveMirrorOrder(
  priorities: GameTextMirrorPriorities | null | undefined,
  language: Locale,
): Mirror[] {
  if (!priorities) {
    return [];
  }
  return (
    priorities.overrides[language] ??
    priorities.globalOrder ??
    priorities.defaultOrder
  );
}

/** Whether one language has its own saved order instead of following global. */
export function gameTextHasMirrorOverride(
  priorities: GameTextMirrorPriorities | null | undefined,
  language: Locale,
): boolean {
  return Boolean(priorities && priorities.overrides[language] !== undefined);
}

/**
 * Selectable mirrors for one row.
 *
 * The backend only lists mirrors that really offer the language, so Gitee is
 * never shown for a language without a confirmed Gitee repository. Official
 * only languages return an empty list.
 */
export function gameTextMirrorChoices(
  status: GameTextLanguageStatus,
): CommunityMirror[] {
  const offered = new Set(status.mirrors);
  return ['auto', ...MIRROR_ORDER.filter((mirror) => mirror !== 'auto' && offered.has(mirror))];
}

/** Whether a local or managed full MO is already usable for this row. */
export function isGameTextAvailable(
  status: GameTextLanguageStatus | null | undefined,
): boolean {
  return Boolean(status && (status.local || status.import || status.download));
}

/** Non-bundled sources in their stored order followed by the fixed bundled source. */
export function gameTextOrderedSources(
  sources: readonly GameTextSourceEntry[],
): GameTextSourceEntry[] {
  return [
    ...sources.filter((source) => source.kind !== 'bundled'),
    ...sources.filter((source) => source.kind === 'bundled'),
  ];
}

/**
 * Payload for the native source order command.
 *
 * The bundled source is always enabled and last, so it is never sent. Local
 * layers keep their individual enabled flags and order.
 */
export function gameTextSourceOrder(
  sources: readonly GameTextSourceEntry[],
): GameTextSourceOrder[] {
  return gameTextOrderedSources(sources)
    .filter((source) => source.kind !== 'bundled')
    .map((source) => {
      const entry: GameTextSourceOrder = {
        id: source.id,
        enabled: source.enabled,
      };
      if (source.kind === 'local') {
        entry.layers = (source.layers ?? []).map((layer) => ({
          id: layer.id,
          enabled: layer.enabled,
        }));
      }
      return entry;
    });
}

/**
 * Display names for imports.
 *
 * Identical basenames get a short identifier suffix only when another import
 * shares the name, so same-name imports stay distinguishable without showing
 * a full content hash.
 */
export function gameTextImportNames(
  sources: readonly GameTextSourceEntry[],
): Record<string, string> {
  const imports = sources.filter(
    (source) => source.kind === 'import' && (source.name ?? '').trim().length > 0,
  );
  const grouped = new Map<string, GameTextSourceEntry[]>();
  for (const source of imports) {
    const name = (source.name ?? '').trim();
    const group = grouped.get(name);
    if (group) {
      group.push(source);
    } else {
      grouped.set(name, [source]);
    }
  }
  const result: Record<string, string> = {};
  for (const source of imports) {
    result[source.id] = (source.name ?? '').trim();
  }
  for (const [name, group] of grouped) {
    if (group.length < 2) {
      continue;
    }
    const rawId = (id: string) => (id.startsWith('imp-') ? id.slice(4) : id);
    let length = 4;
    while (
      length < 24 &&
      new Set(group.map((source) => rawId(source.id).slice(-length))).size <
        group.length
    ) {
      length += 2;
    }
    for (const source of group) {
      result[source.id] = `${name} (${rawId(source.id).slice(-length)})`;
    }
  }
  return result;
}

/** Toggles one source without ever disabling the fixed bundled source. */
export function gameTextToggleSource(
  sources: readonly GameTextSourceEntry[],
  id: string,
  enabled: boolean,
): GameTextSourceEntry[] {
  let changed = false;
  const next = sources.map((source) => {
    if (
      source.id !== id ||
      source.kind === 'bundled' ||
      source.enabled === enabled
    ) {
      return source;
    }
    changed = true;
    return { ...source, enabled };
  });
  return changed ? next : (sources as GameTextSourceEntry[]);
}

/** Moves one non-bundled source onto another source's position. */
export function gameTextReorderSource(
  sources: readonly GameTextSourceEntry[],
  id: string,
  targetId: string,
): GameTextSourceEntry[] {
  const ordered = gameTextOrderedSources(sources);
  const bundled = ordered.filter((source) => source.kind === 'bundled');
  const movable = ordered.filter((source) => source.kind !== 'bundled');
  const from = movable.findIndex((source) => source.id === id);
  const to = movable.findIndex((source) => source.id === targetId);
  if (from < 0 || to < 0 || from === to) {
    return sources as GameTextSourceEntry[];
  }
  const next = [...movable];
  const [item] = next.splice(from, 1);
  next.splice(to, 0, item);
  return [...next, ...bundled];
}

/** Moves one non-bundled source up or down one position. */
export function gameTextMoveSource(
  sources: readonly GameTextSourceEntry[],
  id: string,
  direction: -1 | 1,
): GameTextSourceEntry[] {
  const movable = gameTextOrderedSources(sources).filter(
    (source) => source.kind !== 'bundled',
  );
  const index = movable.findIndex((source) => source.id === id);
  const target = index + direction;
  if (index < 0 || target < 0 || target >= movable.length) {
    return sources as GameTextSourceEntry[];
  }
  return gameTextReorderSource(sources, id, movable[target].id);
}

/** Toggles one local layer inside the local source group. */
export function gameTextToggleLayer(
  layers: readonly GameTextSourceLayer[],
  id: string,
  enabled: boolean,
): GameTextSourceLayer[] {
  let changed = false;
  const next = layers.map((layer) => {
    if (layer.id !== id || layer.enabled === enabled) {
      return layer;
    }
    changed = true;
    return { ...layer, enabled };
  });
  return changed ? next : (layers as GameTextSourceLayer[]);
}

/** Moves one local layer onto another layer's position. */
export function gameTextReorderLayer(
  layers: readonly GameTextSourceLayer[],
  id: string,
  targetId: string,
): GameTextSourceLayer[] {
  const from = layers.findIndex((layer) => layer.id === id);
  const to = layers.findIndex((layer) => layer.id === targetId);
  if (from < 0 || to < 0 || from === to) {
    return layers as GameTextSourceLayer[];
  }
  const next = [...layers];
  const [item] = next.splice(from, 1);
  next.splice(to, 0, item);
  return next;
}

/** Moves one local layer up or down one position. */
export function gameTextMoveLayer(
  layers: readonly GameTextSourceLayer[],
  id: string,
  direction: -1 | 1,
): GameTextSourceLayer[] {
  const index = layers.findIndex((layer) => layer.id === id);
  const target = index + direction;
  if (index < 0 || target < 0 || target >= layers.length) {
    return layers as GameTextSourceLayer[];
  }
  return gameTextReorderLayer(layers, id, layers[target].id);
}

/** First enabled source that actually answers the active effective origin. */
export function gameTextActiveSource(
  status: GameTextLanguageStatus | null | undefined,
): GameTextSourceEntry | null {
  if (!status) {
    return null;
  }
  const ordered = gameTextOrderedSources(status.sources ?? []);
  for (const source of ordered) {
    if (!source.enabled || source.kind !== status.effective) {
      continue;
    }
    if (
      source.kind === 'local' &&
      !(source.layers ?? []).some((layer) => layer.enabled)
    ) {
      continue;
    }
    return source;
  }
  return ordered.find((source) => source.kind === 'bundled') ?? null;
}

/** Compact human-readable file size used by the manager rows. */
export function formatBytes(bytes: number | null | undefined): string {
  if (typeof bytes !== 'number' || !Number.isFinite(bytes) || bytes <= 0) {
    return '0 B';
  }
  const units = ['B', 'KB', 'MB', 'GB'];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return unit === 0 ? `${Math.round(value)} B` : `${value.toFixed(1)} ${units[unit]}`;
}

/**
 * Formats a source version for a notice without exposing a content hash or
 * raw line breaks. Two-line version files read as one compact label.
 */
export function gameTextDisplayVersion(version: unknown): string {
  if (typeof version !== 'string') {
    return '';
  }
  const normalized = version.replace(/\r\n/g, '\n').replace(/\r/g, '\n').trim();
  if (!normalized) {
    return '';
  }
  if (
    /^sha256:/i.test(normalized) ||
    /^[0-9a-f]{32,}$/i.test(normalized) ||
    normalized.length > 64
  ) {
    return '';
  }
  const lines = normalized
    .split('\n')
    .map((line) => line.trim())
    .filter((line) => line.length > 0);
  if (lines.length === 0 || lines.length > 2) {
    return '';
  }
  const display = lines.join(' · ');
  return display.length > 48 ? `${display.slice(0, 45)}…` : display;
}

/** Stable key for one client and language row. */
export function gameTextRowKey(client: Client, language: Locale): string {
  return `${client}:${language}`;
}

export interface GameTextBatchItem {
  client: Client;
  language: Locale;
  mirror: CommunityMirror;
}

/**
 * Snapshots the sequential download queue for the current client tab.
 *
 * `all` takes every language of that tab; `selected` takes only checked rows.
 * The client and every mirror choice are copied into the queue so later tab
 * or selector changes can never redirect an already-started batch.
 */
export function gameTextBatchQueue(
  client: Client,
  rows: readonly GameTextLanguageStatus[],
  selected: ReadonlySet<string>,
  mode: 'selected' | 'all',
): GameTextBatchItem[] {
  return rows
    .filter(
      (row) =>
        mode === 'all' || selected.has(gameTextRowKey(client, row.language)),
    )
    .map((row) => ({
      client,
      language: row.language,
      mirror: 'auto' as const,
    }));
}

/** Number of checked rows on the active tab. */
export function gameTextSelectedCount(
  client: Client,
  rows: readonly GameTextLanguageStatus[],
  selected: ReadonlySet<string>,
): number {
  return rows.filter((row) =>
    selected.has(gameTextRowKey(client, row.language)),
  ).length;
}

export type GameTextSelectionState = 'none' | 'partial' | 'all';

/** Tri-state summary of the current tab used by the master checkbox. */
export function gameTextSelectionState(
  client: Client,
  rows: readonly GameTextLanguageStatus[],
  selected: ReadonlySet<string>,
): GameTextSelectionState {
  const count = gameTextSelectedCount(client, rows, selected);
  if (count === 0) {
    return 'none';
  }
  return count === rows.length ? 'all' : 'partial';
}

/**
 * Toggles every language of one client tab while leaving every other tab's
 * selection untouched. A partial selection becomes fully selected.
 */
export function gameTextToggleAllSelection(
  client: Client,
  rows: readonly GameTextLanguageStatus[],
  selected: ReadonlySet<string>,
): Set<string> {
  const next = new Set(selected);
  const keys = rows.map((row) => gameTextRowKey(client, row.language));
  const allSelected = keys.length > 0 && keys.every((key) => next.has(key));
  for (const key of keys) {
    if (allSelected) {
      next.delete(key);
    } else {
      next.add(key);
    }
  }
  return next;
}

/**
 * Selection after one batch item: successful items are cleared and failed
 * items stay (or become) checked so the user can retry exactly those rows.
 */
export function gameTextSelectionAfterAttempt(
  selected: ReadonlySet<string>,
  key: string,
  succeeded: boolean,
): Set<string> {
  const next = new Set(selected);
  if (succeeded) {
    next.delete(key);
  } else {
    next.add(key);
  }
  return next;
}
