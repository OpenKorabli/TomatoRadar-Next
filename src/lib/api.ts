import { invoke } from '@tauri-apps/api/core';
import type { Language } from './i18n';

export type Client = 'wargaming' | 'lesta';
export type Region = 'asia' | 'eu' | 'na' | 'ru';
export type Theme = 'dark' | 'light';
export type { Language } from './i18n';
export type Relation = 'selfPlayer' | 'ally' | 'enemy' | 'unknown';
export type ProfileStatus = 'ok' | 'hidden' | 'unavailable';
export type ProfileSite = 'official' | 'wowsNumbers' | 'proships' | 'cryships';

export interface Player {
  name: string;
  shipId: string | null;
  accountId: string | null;
  teamId: number | null;
  relation: Relation;
}

export interface Roster {
  client: Client;
  playerName: string | null;
  matchGroup: string | null;
  dateTime: string | null;
  mapName: string | null;
  players: Player[];
}

export interface LiveMatch {
  signature: string;
  roster: Roster;
  /** Effective live region, when the poll could determine one. */
  region: Region | null;
}

/** Read-only result of inspecting a selected game or replay folder. */
export interface GameDirectoryInspection {
  client: Client | null;
}

export interface ShipInfo {
  /** Default ship name, kept as Simplified Chinese when available. */
  name: string;
  /** Localized names keyed by interface locale code. */
  names?: Record<string, string>;
  class: string;
  tier: number;
}

export type CatalogSource = 'bundled' | 'cache';

export interface CatalogInfo {
  client: Client;
  version: string;
  date: string;
  count: number;
  source: CatalogSource;
  /** SHA-256 of the validated cached archive, when one is known. */
  digest?: string;
}

/** Result of checking the configured signed update channel. */
export type UpdateCheckStatus = 'unconfigured' | 'current' | 'available';

export interface UpdateCheck {
  status: UpdateCheckStatus;
  /** Offered release version, or the running version for `current`. */
  version: string | null;
  /** Plain-text release notes, only for an available release. */
  notes: string | null;
}

/** Structured catalog update feedback, localized when rendered. */
export interface CatalogNotice {
  kind: 'current' | 'updated';
  version: string;
  date?: string;
}

export interface Stats {
  battles: number;
  winRate: number | null;
  avgDamage: number | null;
  shipBattles: number | null;
  shipWinRate: number | null;
  shipAvgDamage: number | null;
  /** Numeric account id the lookup resolved to, when one is known. */
  accountId: string | null;
  status: ProfileStatus;
}

export interface Preferences {
  client: Client;
  region: Region;
  gameRoot: string | null;
  monitorEnabled: boolean;
  networkEnabled: boolean;
  /** Whether the app checks the update channel once at startup. */
  autoCheckUpdates: boolean;
  /** Whether ship name lists update automatically at startup. */
  catalogUpdates: boolean;
  /** Whether the live region may be read from the client log. */
  autoRegion: boolean;
  /** Whether the saved WoWs region was chosen explicitly. */
  regionSelected: boolean;
  /** Whether small battle counts fade a metric towards a neutral tone. */
  fadeByBattles: boolean;
  /** Account battle count that reaches the full grade. */
  accountStableBattles: number;
  /** Ship battle count that reaches the full grade. */
  shipStableBattles: number;
  theme: Theme;
  language: Language;
}

export const DEFAULT_PREFERENCES: Preferences = {
  client: 'wargaming',
  region: 'asia',
  gameRoot: null,
  monitorEnabled: false,
  networkEnabled: true,
  autoCheckUpdates: true,
  catalogUpdates: true,
  autoRegion: true,
  regionSelected: false,
  fadeByBattles: true,
  accountStableBattles: 2000,
  shipStableBattles: 60,
  theme: 'dark',
  language: 'auto',
};

/**
 * Normalizes a stored network flag from a successful preference read.
 *
 * A missing field comes from an older install and follows the on default. Any
 * other non-boolean value is treated as off so a damaged payload cannot grant
 * network access.
 */
export function normalizeNetworkPreference(value: unknown): boolean {
  return value === undefined ? true : value === true;
}

export function openReplay(path: string, client: Client): Promise<Roster> {
  return invoke<Roster>('open_replay', { path, client });
}

export function pollLive(
  directory: string,
  client: Client,
  previous: string | null,
  autoRegion: boolean,
): Promise<LiveMatch | null> {
  return invoke<LiveMatch | null>('poll_live', {
    directory,
    client,
    previous,
    autoRegion,
  });
}

/**
 * Resolves the installed client from a selected game root or replay folder.
 *
 * The native side checks fixed executable names in the folder and a bounded
 * chain of parents. Nothing is executed.
 */
export function inspectGameDirectory(
  directory: string,
): Promise<GameDirectoryInspection> {
  return invoke<GameDirectoryInspection>('inspect_game_directory', {
    directory,
  });
}

export function playerStats(
  region: Region,
  name: string,
  accountId: string | null,
  shipId: string | null,
): Promise<Stats> {
  return invoke<Stats>('player_stats', { region, name, accountId, shipId });
}

/**
 * Opens one allowlisted public profile page in the default browser.
 *
 * The native side validates the client, region, destination, account id and
 * nickname, then assembles the link itself.
 */
export function openPlayerProfile(
  client: Client,
  region: Region,
  destination: ProfileSite,
  accountId: string,
  name: string,
): Promise<void> {
  return invoke<void>('open_player_profile', {
    client,
    region,
    destination,
    accountId,
    name,
  });
}

export function pickReplayFile(locale?: string): Promise<string | null> {
  return invoke<string | null>('pick_replay_file', { locale });
}

export function pickDirectory(locale?: string): Promise<string | null> {
  return invoke<string | null>('pick_directory', { locale });
}

export function loadPreferences(): Promise<Preferences> {
  return invoke<Preferences>('load_preferences');
}

export function savePreferences(preferences: Preferences): Promise<void> {
  return invoke<void>('save_preferences', { preferences });
}

export function shipCatalog(client: Client): Promise<Record<string, ShipInfo>> {
  return invoke<Record<string, ShipInfo>>('ship_catalog', { client });
}

export function catalogInfo(client: Client): Promise<CatalogInfo> {
  return invoke<CatalogInfo>('catalog_info', { client });
}

export function refreshCatalog(client: Client): Promise<CatalogInfo> {
  return invoke<CatalogInfo>('refresh_catalog', { client });
}

/** Checks the fixed native update channel without downloading anything. */
export function checkUpdate(): Promise<UpdateCheck> {
  return invoke<UpdateCheck>('check_update');
}

/** Downloads, verifies and installs the exact version the native side offered. */
export function installUpdate(version: string): Promise<void> {
  return invoke<void>('install_update', { version });
}

export function errorMessage(error: unknown): string {
  if (typeof error === 'string') {
    return error;
  }
  if (error instanceof Error) {
    return error.message;
  }
  return '';
}
