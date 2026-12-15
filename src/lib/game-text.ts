import {
  gameText,
  type GameTextRequest,
  type GameTextResponse,
  type GameTextShip,
  type Roster,
  type ShipInfo,
} from './api';
import { mapTitle, modeLabel, shipClassLabel } from './format';
import type { Locale } from './i18n';
import { isBotPlayer } from './match';
import { shipNameFor } from './ship-names';
import { shipClassKey, type SortText } from './stats';

/** Stable ship-class keys sent to the game text lookup. */
export const GAME_CLASS_KEYS = [
  'destroyer',
  'cruiser',
  'battleship',
  'carrier',
  'submarine',
  'auxiliary',
] as const;

export const EMPTY_GAME_TEXT: GameTextResponse = {
  locale: '',
  map: null,
  mode: null,
  players: {},
  ships: {},
  classes: {},
};

/** Fresh empty response, safe to store in independent session state. */
export function emptyGameText(locale = ''): GameTextResponse {
  return {
    locale,
    map: null,
    mode: null,
    players: {},
    ships: {},
    classes: {},
  };
}

/**
 * Builds the minimal request for one roster.
 *
 * Only bot players with an `IDS_` name are sent because only those can be
 * localized by a direct dictionary match. `:Buchan:` and every real player
 * name stay untouched, including a human nickname that happens to equal a
 * game key such as `IDS_W02_SHP01`. Ship ids are deduplicated and carry the
 * catalog's game index when the downloaded catalog has one.
 */
export function buildGameTextRequest(
  roster: Roster,
  language: Locale,
  gameRoot: string | null,
  preferShipNames: boolean,
  catalog: Record<string, ShipInfo>,
): GameTextRequest {
  const names = new Set<string>();
  for (const player of roster.players) {
    if (isBotPlayer(player) && player.name.startsWith('IDS_')) {
      names.add(player.name);
    }
  }
  const ships: GameTextShip[] = [];
  const shipIds = new Set<string>();
  for (const player of roster.players) {
    if (player.shipId === null || shipIds.has(player.shipId)) {
      continue;
    }
    shipIds.add(player.shipId);
    const index = catalog[player.shipId]?.index?.trim();
    ships.push({
      id: player.shipId,
      index: index ? index : null,
    });
  }
  return {
    client: roster.client,
    language,
    gameRoot,
    mapName: roster.mapName,
    matchGroup: roster.matchGroup,
    playerNames: [...names],
    ships,
    preferShipNames,
    classKeys: [...GAME_CLASS_KEYS],
  };
}

const cache = new Map<string, GameTextResponse>();
const pending = new Map<string, Promise<GameTextResponse>>();

function cacheKey(request: GameTextRequest): string {
  return JSON.stringify(request);
}

/** Clears cached responses after a game directory or dictionary changes. */
export function clearGameTextCache(): void {
  cache.clear();
  pending.clear();
}

/**
 * Requests the roster's game text once per distinct request.
 *
 * A failed lookup resolves to an empty response so every caller keeps its
 * existing manual dictionary and catalog fallbacks. The native side also
 * treats a missing or corrupt game file as an empty field.
 */
export function loadGameText(request: GameTextRequest): Promise<GameTextResponse> {
  const key = cacheKey(request);
  const cached = cache.get(key);
  if (cached) {
    return Promise.resolve(cached);
  }
  const active = pending.get(key);
  if (active) {
    return active;
  }
  const requestPromise = gameText(request)
    .then((response) => {
      const normalized: GameTextResponse = {
        locale: typeof response.locale === 'string' ? response.locale : '',
        map: typeof response.map === 'string' ? response.map : null,
        mode: typeof response.mode === 'string' ? response.mode : null,
        players: response.players ?? {},
        ships: response.ships ?? {},
        classes: response.classes ?? {},
      };
      cache.set(key, normalized);
      return normalized;
    })
    .catch((): GameTextResponse => ({
      ...EMPTY_GAME_TEXT,
      locale: request.language === 'auto' ? '' : request.language,
      players: {},
      ships: {},
      classes: {},
    }))
    .finally(() => {
      pending.delete(key);
    });
  pending.set(key, requestPromise);
  return requestPromise;
}

/** Game map title with the manual title kept as a fallback. */
export function gameMapLabel(
  text: GameTextResponse,
  raw: string | null | undefined,
  locale: Locale,
): string {
  return text.map ?? mapTitle(raw, locale);
}

/** Game battle-mode label with the manual label kept as a fallback. */
export function gameModeLabel(
  text: GameTextResponse,
  raw: string | null | undefined,
  locale: Locale,
): string {
  return text.mode ?? modeLabel(raw, locale);
}

/**
 * Localizes only exact `IDS_` names on bot rows that the dictionary returned.
 *
 * Real players, `:Buchan:` style names and unknown `IDS_` keys are returned
 * byte-for-byte so identities, signatures and query keys never change. A
 * human nickname colliding with a game bot key is never translated.
 */
export function gamePlayerLabel(
  text: GameTextResponse,
  name: string,
  bot: boolean,
): string {
  if (!bot || !name.startsWith('IDS_')) {
    return name;
  }
  return text.players[name] ?? name;
}

/** Game MO ship name first, then the catalog name and its locale chain. */
export function gameShipLabel(
  text: GameTextResponse,
  ship: ShipInfo | null | undefined,
  shipId: string | null | undefined,
  locale: Locale,
): string | null {
  if (shipId && text.ships[shipId]) {
    return text.ships[shipId];
  }
  return shipNameFor(ship, locale);
}

/** Game MO class label, then the manual class labels. */
export function gameClassLabel(
  text: GameTextResponse,
  locale: Locale,
  className: string | null | undefined,
): string {
  const key = shipClassKey(className);
  if (key !== null && text.classes[key]) {
    return text.classes[key];
  }
  return shipClassLabel(locale, className);
}

/** Display-name overrides for the shared row sorter. */
export function gameSortText(text: GameTextResponse): SortText {
  return {
    playerName: (raw, row) => gamePlayerLabel(text, raw, row.bot),
    shipName: (_ship, row) =>
      row.player.shipId ? (text.ships[row.player.shipId] ?? null) : null,
  };
}
