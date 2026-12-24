import { Channel, invoke } from '@tauri-apps/api/core';
import type { Language, Locale } from './i18n';
import {
  normalizeTransferProgress,
  type ProgressListener,
  type TransferProgress,
} from './progress';

export type Client = 'wargaming' | 'lesta';
export type Region = 'asia' | 'eu' | 'na' | 'ru';
export type Theme = 'dark' | 'light';
/** What an ordinary main-window close request does. */
export type CloseBehavior = 'ask' | 'tray' | 'exit';
export type { Language } from './i18n';
export type Relation = 'selfPlayer' | 'ally' | 'enemy' | 'unknown';
export type ProfileStatus = 'ok' | 'hidden' | 'unavailable';
export type ProfileSite = 'official' | 'wowsNumbers' | 'proships' | 'cryships';

export interface Player {
  name: string;
  clan?: { tag: string; id: string | null; color: number | null } | null;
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

export interface GameDirectory {
  path: string;
  client: Client | null;
  source: 'wgc' | 'lgc' | 'steam' | null;
  available: boolean;
}

export interface GameDirectoryList {
  directories: GameDirectory[];
  partial: boolean;
}

export function listGameDirectories(saved: string[]): Promise<GameDirectoryList> {
  return invoke<GameDirectoryList>('list_game_directories', { saved });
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
  /** Internal game ship index used for `IDS_<index>` text lookups. */
  index?: string;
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
  savedGameRoots: string[];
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
  /** Language used for map, mode, ship and ship class terms. */
  gameLanguage: Language;
  /** Whether game MO ship names are preferred over the ship catalog. */
  preferGameShipNames: boolean;
  /** Whether installed downloaded game texts update automatically once a day. */
  gameTextAutoUpdate: boolean;
  /** Whether the one-time download suggestion was permanently dismissed. */
  gameTextPromptDismissed: boolean;
  /** What an ordinary main-window close request does. */
  closeBehavior: CloseBehavior;
  /** Number of automatic retries after a player statistics lookup fails. */
  statsRetryCount: number;
  /** Whether the read-only LAN companion server is enabled. */
  lanShareEnabled: boolean;
  /** Preferred TCP port for the LAN companion server (`1024..=65535`). */
  lanSharePort: number;
  /** Persistent access token required on LAN companion requests. */
  lanShareToken: string | null;
}

export interface LanAddress {
  ip: string;
  name: string;
  isVirtual: boolean;
  isPrimary: boolean;
}

export interface LanShareStatus {
  running: boolean;
  enabled: boolean;
  preferredPort: number;
  boundPort: number | null;
  token: string | null;
  addresses: LanAddress[];
  activeClients: number;
  lastAccessMs: number | null;
  error: string | null;
}

export const DEFAULT_PREFERENCES: Preferences = {
  client: 'wargaming',
  region: 'asia',
  gameRoot: null,
  savedGameRoots: [],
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
  gameLanguage: 'auto',
  preferGameShipNames: true,
  gameTextAutoUpdate: true,
  gameTextPromptDismissed: false,
  closeBehavior: 'ask',
  statsRetryCount: 2,
  lanShareEnabled: false,
  lanSharePort: 18642,
  lanShareToken: null,
};

/** One roster ship sent to the game text lookup. */
export interface GameTextShip {
  id: string;
  /** Index carried by a downloaded catalog for ships absent from the bundled map. */
  index?: string | null;
}

/**
 * Request for only the game strings one roster needs.
 *
 * The raw replay map and match group are sent unchanged so the native side
 * can build the original full game keys before any fallback title is chosen.
 */
export interface GameTextRequest {
  client: Client;
  language: Language;
  gameRoot: string | null;
  mapName: string | null;
  matchGroup: string | null;
  playerNames: string[];
  ships: GameTextShip[];
  preferShipNames: boolean;
  classKeys: string[];
}

/** Localized game text returned for one roster. */
export interface GameTextResponse {
  locale: string;
  map: string | null;
  mode: string | null;
  players: Record<string, string>;
  ships: Record<string, string>;
  classes: Record<string, string>;
}

export function gameText(request: GameTextRequest): Promise<GameTextResponse> {
  return invoke<GameTextResponse>('game_text', { request });
}

export type GameTextOrigin = 'import' | 'local' | 'download' | 'bundled';
export type ManagedTextSource = 'import' | 'download';
export type GameTextSourceKind = GameTextOrigin;
/** One fixed community download node, never `auto`. */
export type Mirror = 'github' | 'gitlab' | 'gitee';
export type CommunityMirror = 'auto' | Mirror;

/** Saved and effective community download node order for MK texts. */
export interface GameTextMirrorPriorities {
  /** Current Windows region/fallback default. */
  defaultOrder: Mirror[];
  /** Saved global order, or `null` when the region default is followed. */
  globalOrder: Mirror[] | null;
  /** Independent per-language orders keyed by locale tag. */
  overrides: Partial<Record<Locale, Mirror[]>>;
}

/** One managed import or downloaded game text file. */
export interface GameTextManagedFile {
  source: ManagedTextSource;
  size: number;
  sha256: string;
  version?: string;
  originalName?: string;
  mirror?: string;
}

/** One local game text layer nested inside the local source group. */
export interface GameTextSourceLayer {
  id: string;
  /** Concise path relative to the game build, never an absolute path. */
  name: string;
  enabled: boolean;
  size?: number;
}

/** One selectable source in priority order. */
export interface GameTextSourceEntry {
  id: string;
  kind: GameTextSourceKind;
  enabled: boolean;
  /** Original import basename or the native local group name. */
  name?: string;
  size?: number;
  version?: string;
  layers?: GameTextSourceLayer[];
}

/** Source order sent back for one client and language. */
export interface GameTextSourceOrder {
  id: string;
  enabled: boolean;
  layers?: { id: string; enabled: boolean }[];
}

/** One per-file result of the multi-file import picker. */
export interface GameTextImportFileResult {
  name: string;
  error?: string;
}

/** Effective source and managed copies for one game language. */
export interface GameTextLanguageStatus {
  language: Locale;
  effective: GameTextOrigin;
  size?: number;
  local: boolean;
  localSize?: number;
  /** Numeric build directory of the installed game MO, when present. */
  localVersion?: string;
  import?: GameTextManagedFile;
  download?: GameTextManagedFile;
  bundled: boolean;
  /** Community mirrors that really offer this language. */
  mirrors: string[];
  /** Selectable sources in priority order, ending with the bundled source. */
  sources: GameTextSourceEntry[];
}

export interface GameTextClientStatus {
  client: Client;
  languages: GameTextLanguageStatus[];
}

/** Complete game text manager payload, read without network access. */
export interface GameTextOverview {
  clients: GameTextClientStatus[];
  managedBytes: number;
}

/** Result of one explicit language download or update. */
export interface GameTextDownloadOutcome {
  updated: boolean;
  version: string;
  source: string;
  size: number;
}

/** One requested language in a grouped download batch. */
export interface GameTextBatchItem {
  language: Locale;
  mirror: CommunityMirror;
}

/** One per-language result of a grouped download batch. */
export interface GameTextBatchResult {
  language: Locale;
  outcome?: GameTextDownloadOutcome;
  error?: string;
}

/** Result of a manual or automatic update check. */
export interface GameTextUpdateSummary {
  ran: boolean;
  checked: number;
  updated: number;
  failed: string[];
}

/** Reads managed and local game text status without network requests. */
export function gameTextStatus(): Promise<GameTextOverview> {
  return invoke<GameTextOverview>('game_text_status');
}

/** Reads the saved global and per-language MK download node order. */
export function getGameTextMirrorPriorities(): Promise<GameTextMirrorPriorities> {
  return invoke<GameTextMirrorPriorities>('get_game_text_mirror_priorities');
}

/**
 * Saves a complete node order or clears an override.
 *
 * `language = null` targets the global order. `order = null` restores the
 * region default globally or makes one language follow the global order.
 */
export function setGameTextMirrorPriority(
  language: Locale | null,
  order: readonly Mirror[] | null,
): Promise<GameTextMirrorPriorities> {
  return invoke<GameTextMirrorPriorities>('set_game_text_mirror_priority', {
    language,
    order: order ? [...order] : null,
  });
}

function progressChannel(
  listener?: ProgressListener,
): Channel<TransferProgress> {
  const channel = new Channel<TransferProgress>();
  channel.onmessage = (message) => {
    if (!listener) {
      return;
    }
    const progress = normalizeTransferProgress(message);
    if (progress) {
      listener(progress);
    }
  };
  return channel;
}

/** Downloads or updates one language from a fixed official or community source. */
export function downloadGameText(
  client: Client,
  language: Locale,
  mirror: CommunityMirror = 'auto',
  onProgress?: ProgressListener,
): Promise<GameTextDownloadOutcome> {
  return invoke<GameTextDownloadOutcome>('download_game_text', {
    client,
    language,
    mirror,
    channel: progressChannel(onProgress),
  });
}

/** Downloads or updates several languages of one client in one native batch. */
export function downloadGameTextBatch(
  client: Client,
  items: readonly GameTextBatchItem[],
  onProgress?: ProgressListener,
): Promise<GameTextBatchResult[]> {
  return invoke<GameTextBatchResult[]>('download_game_text_batch', {
    client,
    items,
    channel: progressChannel(onProgress),
  });
}

/** Opens the native MO picker and imports into one explicit language. */
export function importGameText(
  client: Client,
  language: Locale,
  locale?: string,
): Promise<GameTextManagedFile | null> {
  return invoke<GameTextManagedFile | null>('import_game_text', {
    client,
    language,
    locale,
  });
}

/** Opens the native multi-file MO picker and imports every chosen file. */
export function importGameTextFiles(
  client: Client,
  language: Locale,
  locale?: string,
): Promise<GameTextImportFileResult[]> {
  return invoke<GameTextImportFileResult[]>('import_game_text_files', {
    client,
    language,
    locale,
  });
}

/** Replaces the source order and enabled flags for one client and language. */
export function setGameTextSources(
  client: Client,
  language: Locale,
  order: GameTextSourceOrder[] | null,
): Promise<void> {
  return invoke<void>('set_game_text_sources', {
    client,
    language,
    order,
  });
}

/** Deletes only one managed copy after the interface asked for confirmation. */
export function deleteGameText(
  client: Client,
  language: Locale,
  source: ManagedTextSource,
  id?: string,
): Promise<void> {
  return invoke<void>('delete_game_text', {
    client,
    language,
    source,
    id: id ?? null,
  });
}

/** Manually checks every installed downloaded copy. */
export function checkGameTextUpdates(
  onProgress?: ProgressListener,
): Promise<GameTextUpdateSummary> {
  return invoke<GameTextUpdateSummary>('check_game_text_updates', {
    channel: progressChannel(onProgress),
  });
}

/** Runs the persisted once-per-day automatic update pass. */
export function autoUpdateGameText(
  onProgress?: ProgressListener,
): Promise<GameTextUpdateSummary> {
  return invoke<GameTextUpdateSummary>('auto_update_game_text', {
    channel: progressChannel(onProgress),
  });
}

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

/** Shows, unminimizes and focuses the main window through the native side. */
export function showMainWindow(): Promise<void> {
  return invoke<void>('show_main_window');
}

/** Hides the main window only while the native tray is available. */
export function hideMainWindow(): Promise<void> {
  return invoke<void>('hide_main_window');
}

/** Exits directly without the ordinary close prompt. */
export function quitApplication(): Promise<void> {
  return invoke<void>('quit_app');
}

/** Mirrors the resolved locale and real monitoring state into the tray. */
export function syncTray(
  locale: string,
  monitoringActive: boolean,
): Promise<void> {
  return invoke<void>('sync_tray', { locale, monitoringActive });
}

export function shipCatalog(client: Client): Promise<Record<string, ShipInfo>> {
  return invoke<Record<string, ShipInfo>>('ship_catalog', { client });
}

export function catalogInfo(client: Client): Promise<CatalogInfo> {
  return invoke<CatalogInfo>('catalog_info', { client });
}

export function refreshCatalog(
  client: Client,
  onProgress?: ProgressListener,
): Promise<CatalogInfo> {
  return invoke<CatalogInfo>('refresh_catalog', {
    client,
    channel: progressChannel(onProgress),
  });
}

export function storeManagedUpdates(): Promise<boolean> {
  return invoke<boolean>('store_managed_updates');
}

export function lanShareStatus(): Promise<LanShareStatus> {
  return invoke<LanShareStatus>('lan_share_status');
}

export function lanShareConfigure(
  enabled: boolean,
  port: number,
  token: string | null,
): Promise<LanShareStatus> {
  return invoke<LanShareStatus>('lan_share_configure', {
    enabled,
    port,
    token,
  });
}

export function lanShareRotateToken(): Promise<LanShareStatus> {
  return invoke<LanShareStatus>('lan_share_rotate_token');
}

export function lanShareUpdateSnapshot(snapshotJson: string): Promise<void> {
  return invoke<void>('lan_share_update_snapshot', { snapshotJson });
}

/** Checks the fixed native update channel without downloading anything. */
export function checkUpdate(): Promise<UpdateCheck> {
  return invoke<UpdateCheck>('check_update');
}

/** Downloads, verifies and installs the exact version the native side offered. */
export function installUpdate(
  version: string,
  onProgress?: ProgressListener,
): Promise<void> {
  return invoke<void>('install_update', {
    version,
    channel: progressChannel(onProgress),
  });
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
