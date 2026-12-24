<script lang="ts">
  import { onMount, tick } from 'svelte';
  import {
    autoUpdateGameText,
    DEFAULT_PREFERENCES,
    checkUpdate,
    downloadGameText,
    errorMessage,
    gameTextStatus,
    hideMainWindow,
    inspectGameDirectory,
    installUpdate,
    lanShareConfigure,
    lanShareRotateToken,
    lanShareStatus as fetchLanShareStatus,
    lanShareUpdateSnapshot,
    loadPreferences,
    normalizeNetworkPreference,
    openReplay,
    pickReplayFile,
    playerStats,
    pollLive,
    quitApplication,
    savePreferences,
    showMainWindow,
    storeManagedUpdates,
    syncTray,
    type CatalogInfo,
    type CatalogNotice,
    type Client,
    type CloseBehavior,
    type GameTextResponse,
    type LanShareStatus,
    type Language,
    type Preferences,
    type Region,
    type Roster,
    type ShipInfo,
    type Stats,
    type Theme,
  } from './lib/api';
  import type { ChartMode } from './lib/chart';
  import {
    clientLabel,
    formatNumber,
    regionLabel,
    truncatePath,
  } from './lib/format';
  import {
    buildGameTextRequest,
    clearGameTextCache,
    emptyGameText,
    gameMapLabel,
    loadGameText,
  } from './lib/game-text';
  import {
    normalizeLanguagePreference,
    resolveGameLanguage,
    resolveLanguage,
    LANGUAGE_ENDONYMS,
    t,
    tPlural,
    type Locale,
  } from './lib/i18n';
  import { isRetryableStatsError, localizeError, type ErrorCategory } from './lib/errors';
  import { isBotPlayer, lookupKey, sameBattle, splitTeams } from './lib/match';
  import {
    effectiveRegionFor,
    isWgRegion,
    livePollKey,
    monitorRegionFor,
    monitoringClientFor,
    normalizeWgRegion,
  } from './lib/region.js';
  import { catalogInfo, loadShips, refreshCatalog } from './lib/ships';
  import {
    DEFAULT_ACCOUNT_STABLE,
    DEFAULT_LAN_SHARE_PORT,
    DEFAULT_SHIP_STABLE,
    DEFAULT_STATS_RETRY_COUNT,
    normalizeAutoCheckPreference,
    normalizeCatalogUpdatesPreference,
    normalizeCloseBehaviorPreference,
    normalizeGameTextAutoUpdatePreference,
    normalizeGameTextPromptDismissedPreference,
    normalizeLanShareEnabled,
    normalizeLanSharePort,
    normalizeLanShareToken,
    normalizePreferGameShipNamesPreference,
    normalizeRegionSelectedPreference,
    normalizeStableBattles,
    normalizeStatsRetryCount,
  } from './lib/preferences';
  import {
    StatsScheduler,
    type ScheduledTask,
  } from './lib/stats-scheduler';
  import {
    nextSortState,
    type Lookup,
    type MetricSet,
    type SortKey,
    type SortState,
  } from './lib/stats';
  import { isGameTextAvailable } from './lib/game-text-manager';
  import type { TransferProgress } from './lib/progress';
  import {
    applicationVersion,
    listenDesktop,
    setWindowTitle,
    type ClosePromptPayload,
  } from './lib/desktop';
  import { openAboutLink, openFeedback } from './lib/feedback';
  import { buildLanSnapshot } from './lib/lan-share';
  import {
    INITIAL_UPDATE_VIEW,
    canCheckUpdate,
    canInstallUpdate,
    normalizeUpdateCheck,
    type UpdateView,
  } from './lib/update';
  import AboutFlyout from './lib/components/AboutFlyout.svelte';
  import CloseDialog from './lib/components/CloseDialog.svelte';
  import DirectoryDialog from './lib/components/DirectoryDialog.svelte';
  import GameTextManager from './lib/components/GameTextManager.svelte';
  import GameTextPromptDialog from './lib/components/GameTextPromptDialog.svelte';
  import ProgressBar from './lib/components/ProgressBar.svelte';
  import Icon from './lib/components/Icon.svelte';
  import LiveTile from './lib/components/LiveTile.svelte';
  import LanShareFlyout from './lib/components/LanShareFlyout.svelte';
  import MatchView from './lib/components/MatchView.svelte';
  import OptInDialog from './lib/components/OptInDialog.svelte';
  import RegionDialog from './lib/components/RegionDialog.svelte';
  import SettingsFlyout from './lib/components/SettingsFlyout.svelte';
  import TitleBar from './lib/components/TitleBar.svelte';

  let preferences = $state<Preferences>({ ...DEFAULT_PREFERENCES });
  let ready = $state(false);
  let view = $state<'home' | 'live' | 'manual'>('home');
  // The live session owns the monitored match. It keeps updating in the
  // background while a manual replay is open or a region choice is pending.
  let liveRoster = $state<Roster | null>(null);
  let liveLookups = $state<Record<string, Lookup>>({});
  let liveSort = $state<SortState>({ key: 'default', direction: 'desc' });
  let liveCatalog = $state<Record<string, ShipInfo>>({});
  let liveCatalogClient = $state<Client | null>(null);
  let liveGameText = $state<GameTextResponse>(emptyGameText());
  let liveStatsRegion = $state<Region | null>(null);
  // The manual session owns the replay the user opened. Polls and live region
  // detection never overwrite it.
  let manualRoster = $state<Roster | null>(null);
  let manualLookups = $state<Record<string, Lookup>>({});
  let manualSort = $state<SortState>({ key: 'default', direction: 'desc' });
  let manualCatalog = $state<Record<string, ShipInfo>>({});
  let manualCatalogClient = $state<Client | null>(null);
  let manualGameText = $state<GameTextResponse>(emptyGameText());
  let manualRegion = $state<Region | null>(null);
  let signature = $state<string | null>(null);
  let metric = $state<MetricSet>('account');
  let chartMode = $state<ChartMode>('lineDesc');
  let chartVisible = $state(true);
  let openBusy = $state(false);
  let monitorPaused = $state(false);
  let detectedClient = $state<Client | null>(null);
  let liveRegion = $state<Region | null>(null);
  let liveFallbackRegion = $state<Region>(
    normalizeWgRegion(DEFAULT_PREFERENCES.region),
  );
  let liveRegionSelected = $state(false);
  let monitorLiveRegion = $state<Region | null>(null);
  let regionChoice = $state<Region>('asia');
  let pendingOpen = $state<{ roster: Roster } | null>(null);
  let regionReturnFocus: HTMLElement | null = null;
  let settingsOpen = $state(false);
  let lanShareOpen = $state(false);
  let aboutOpen = $state(false);
  let lanShareStatus = $state<LanShareStatus | null>(null);
  let lanShareBusy = $state(false);
  let lanShareError = $state('');
  let lanShareReturnFocus: HTMLElement | null = null;
  let lanShareSnapshotTimer: number | undefined;
  let optInOpen = $state(false);
  let gameTextManagerOpen = $state(false);
  let gameTextPromptOpen = $state(false);
  let gameTextPromptBusy = $state(false);
  let gameTextPromptError = $state('');
  let gameTextPromptProgress = $state<TransferProgress | null>(null);
  let gameTextPromptTarget = $state<{
    client: Client;
    language: Locale;
  } | null>(null);
  let gameTextAutoProgress = $state<TransferProgress | null>(null);
  let appVersion = $state<string | null>(null);
  let networkSaving = $state(false);
  let catalogInfos = $state<Partial<Record<Client, CatalogInfo>>>({});
  let catalogBusy = $state<Partial<Record<Client, boolean>>>({});
  let catalogErrors = $state<Partial<Record<Client, string>>>({});
  let catalogNotices = $state<Partial<Record<Client, CatalogNotice>>>({});
  let catalogProgress = $state<Partial<Record<Client, TransferProgress>>>({});
  let systemLanguages = $state<string[]>([]);
  let errorState = $state<{ error: unknown; fallback: ErrorCategory } | null>(null);
  let networkErrorState = $state<{
    error: unknown;
    fallback: ErrorCategory;
  } | null>(null);
  let updateView = $state<UpdateView>({ ...INITIAL_UPDATE_VIEW });
  let updateProgress = $state<TransferProgress | null>(null);

  let errorTimer: number | undefined;
  let monitorEpoch = $state(0);
  let directoryRequest = 0;
  let directoryDialog = $state<{ start: boolean } | null>(null);
  let directoryReturnFocus: HTMLElement | null = null;
  let pollBusy = false;
  let lastPollStartedAt = 0;
  let catalogRequest: Partial<Record<Client, number>> = {};
  let liveGameTextKey = '';
  let manualGameTextKey = '';
  let liveGameTextToken = 0;
  let manualGameTextToken = 0;
  let storeManaged = $state<boolean | null>(null);
  let updateCheckInFlight = false;
  let updateInstallInFlight = false;
  let autoUpdateCheckStarted = false;
  let settingsReturnFocus: HTMLElement | null = null;
  let aboutReturnFocus: HTMLElement | null = null;
  let gameTextReturnFocus: HTMLElement | null = null;
  let closePrompt = $state<{ trayAvailable: boolean } | null>(null);
  let closePromptBusy = $state(false);
  let closePromptError = $state('');
  let closePromptReturnFocus: HTMLElement | null = null;

  const locale = $derived(resolveLanguage(preferences.language, systemLanguages));
  const gameLocale = $derived(
    resolveGameLanguage(preferences.gameLanguage, locale),
  );
  const errorText = $derived(
    errorState
      ? localizeError(locale, errorState.error, errorState.fallback)
      : '',
  );
  const networkError = $derived(
    networkErrorState
      ? localizeError(locale, networkErrorState.error, networkErrorState.fallback)
      : '',
  );

  function makeScheduler(kind: 'live' | 'manual') {
    return new StatsScheduler<Stats>({
      maxRetries: preferences.statsRetryCount,
      shouldRetry: isRetryableStatsError,
      onLoading: (key) => {
        setSessionLookup(kind, key, { state: 'loading' });
      },
      onDone: (key, stats) => {
        setSessionLookup(kind, key, { state: 'done', stats });
      },
      onError: (key, error) => {
        setSessionLookup(kind, key, {
          state: 'error',
          message: errorMessage(error),
        });
      },
    });
  }

  const liveScheduler = makeScheduler('live');
  const manualScheduler = makeScheduler('manual');

  $effect(() => {
    const retries = preferences.statsRetryCount;
    liveScheduler.setMaxRetries(retries);
    manualScheduler.setMaxRetries(retries);
  });

  function setSessionLookup(kind: 'live' | 'manual', key: string, value: Lookup) {
    if (kind === 'live') {
      liveLookups = { ...liveLookups, [key]: value };
    } else {
      manualLookups = { ...manualLookups, [key]: value };
    }
  }

  function schedulerFor(kind: 'live' | 'manual') {
    return kind === 'live' ? liveScheduler : manualScheduler;
  }

  function sessionLookups(kind: 'live' | 'manual') {
    return kind === 'live' ? liveLookups : manualLookups;
  }

  const monitorClient = $derived(
    monitoringClientFor(detectedClient, preferences.client),
  );
  const liveEffectiveRegion = $derived.by((): Region | null => {
    if (!liveRoster) {
      return null;
    }
    return (
      liveStatsRegion ??
      effectiveRegionFor(liveRoster.client, liveFallbackRegion, liveRegion)
    );
  });
  const liveDisplayRegion = $derived.by((): Region | null => {
    if (!liveRoster) {
      return null;
    }
    return monitorRegionFor(liveRoster.client, {
      autoRegion: preferences.autoRegion,
      savedRegion: liveFallbackRegion,
      liveRegion,
      regionSelected: liveRegionSelected,
    });
  });
  const manualEffectiveRegion = $derived.by((): Region => {
    if (!manualRoster) {
      return normalizeWgRegion(preferences.region);
    }
    return effectiveRegionFor(
      manualRoster.client,
      normalizeWgRegion(manualRegion ?? preferences.region),
      null,
    );
  });
  const currentRoster = $derived(
    view === 'manual' ? manualRoster : view === 'live' ? liveRoster : null,
  );
  const currentLookups = $derived(
    view === 'manual' ? manualLookups : liveLookups,
  );
  const currentCatalog = $derived(
    view === 'manual' ? manualCatalog : liveCatalog,
  );
  const currentSort = $derived(view === 'manual' ? manualSort : liveSort);
  const currentRegion = $derived.by((): Region => {
    if (view === 'manual') {
      return manualEffectiveRegion;
    }
    return (
      liveEffectiveRegion ?? normalizeWgRegion(liveFallbackRegion)
    );
  });
  const currentSplit = $derived(
    currentRoster ? splitTeams(currentRoster) : null,
  );
  const canCloseMatch = $derived(
    view === 'manual' && manualRoster !== null,
  );
  const totalTracked = $derived(
    currentRoster
      ? currentRoster.players.filter((player) => !isBotPlayer(player)).length
      : 0,
  );
  const loadingCount = $derived(
    Object.values(currentLookups).filter((lookup) => lookup.state === 'loading')
      .length,
  );
  const failedCount = $derived(
    Object.values(currentLookups).filter((lookup) => lookup.state === 'error')
      .length,
  );
  const doneCount = $derived(
    Object.values(currentLookups).filter((lookup) => lookup.state === 'done')
      .length,
  );
  const displayRegion = $derived.by((): Region => {
    if (view === 'manual' && manualRoster) {
      return manualEffectiveRegion;
    }
    if (liveRoster) {
      return (
        liveEffectiveRegion ??
        effectiveRegionFor(liveRoster.client, liveFallbackRegion, liveRegion)
      );
    }
    return effectiveRegionFor(monitorClient, preferences.region, liveRegion);
  });
  const settingsSource = $derived.by((): 'manual' | 'live' | 'monitor' => {
    if (view === 'manual' && manualRoster) {
      return 'manual';
    }
    if (liveRoster) {
      return 'live';
    }
    if (manualRoster) {
      return 'manual';
    }
    return 'monitor';
  });
  const settingsStatsClient = $derived.by((): Client => {
    if (settingsSource === 'manual' && manualRoster) {
      return manualRoster.client;
    }
    if (settingsSource === 'live' && liveRoster) {
      return liveRoster.client;
    }
    return monitorClient;
  });
  const settingsEffectiveRegion = $derived.by((): Region => {
    if (settingsSource === 'manual' && manualRoster) {
      return manualEffectiveRegion;
    }
    if (settingsSource === 'live' && liveRoster) {
      return (
        liveEffectiveRegion ??
        effectiveRegionFor(liveRoster.client, liveFallbackRegion, liveRegion)
      );
    }
    return effectiveRegionFor(monitorClient, preferences.region, liveRegion);
  });
  const settingsHasRoster = $derived(settingsSource !== 'monitor');

  const monitorState = $derived.by(() => {
    if (!preferences.gameRoot) {
      return t(locale, 'home.monitorNoDirectory');
    }
    if (!preferences.monitorEnabled) {
      return t(locale, 'home.monitorOff');
    }
    if (monitorPaused) {
      return t(locale, 'home.monitorPaused');
    }
    return t(locale, 'home.monitorActive');
  });
  const monitorMode = $derived(
    preferences.gameRoot && preferences.monitorEnabled
      ? monitorPaused
        ? 'paused'
        : 'running'
      : 'off',
  );
  const monitorRegionShown = $derived(
    monitorRegionFor(monitorClient, {
      autoRegion: preferences.autoRegion,
      savedRegion: preferences.region,
      liveRegion: monitorLiveRegion,
      regionSelected: preferences.regionSelected,
    }),
  );
  const monitorPathDisplay = $derived(
    truncatePath(preferences.gameRoot ?? ''),
  );

  function setError(error: unknown, fallback: ErrorCategory = 'generic') {
    if (error === null || error === undefined || error === '') {
      errorState = null;
      if (errorTimer !== undefined) {
        window.clearTimeout(errorTimer);
        errorTimer = undefined;
      }
      return;
    }
    errorState = { error, fallback };
    if (errorTimer !== undefined) {
      window.clearTimeout(errorTimer);
      errorTimer = undefined;
    }
    if (error) {
      errorTimer = window.setTimeout(() => {
        errorState = null;
        errorTimer = undefined;
      }, 15000);
    }
  }

  async function persist() {
    if (!ready) {
      return;
    }
    try {
      await savePreferences($state.snapshot(preferences));
    } catch (error) {
      setError(error, 'saveSettings');
    }
  }

  async function ensureCatalog(kind: 'live' | 'manual', client: Client) {
    const currentClient =
      kind === 'live' ? liveCatalogClient : manualCatalogClient;
    const currentCatalog = kind === 'live' ? liveCatalog : manualCatalog;
    if (currentClient === client && Object.keys(currentCatalog).length > 0) {
      return;
    }
    try {
      const loaded = await loadShips(client);
      const current = kind === 'live' ? liveRoster : manualRoster;
      if (current?.client === client) {
        if (kind === 'live') {
          liveCatalog = loaded;
          liveCatalogClient = client;
        } else {
          manualCatalog = loaded;
          manualCatalogClient = client;
        }
      }
    } catch (error) {
      setError(error, 'catalogRead');
    }
  }

  function clearSessionGameText(kind: 'live' | 'manual') {
    if (kind === 'live') {
      liveGameTextKey = '';
      liveGameTextToken += 1;
      liveGameText = emptyGameText();
    } else {
      manualGameTextKey = '';
      manualGameTextToken += 1;
      manualGameText = emptyGameText();
    }
  }

  /**
   * Refreshes only the game text for one session. A language or game-root
   * change reaches this path without touching the statistics scheduler.
   */
  function refreshGameText(
    kind: 'live' | 'manual',
    roster: Roster,
    catalog: Record<string, ShipInfo>,
  ) {
    const request = buildGameTextRequest(
      roster,
      gameLocale,
      preferences.gameRoot,
      preferences.preferGameShipNames,
      catalog,
    );
    const key = JSON.stringify(request);
    const currentKey = kind === 'live' ? liveGameTextKey : manualGameTextKey;
    if (key === currentKey) {
      return;
    }
    if (kind === 'live') {
      liveGameTextKey = key;
      const token = (liveGameTextToken += 1);
      void loadGameText(request).then((text) => {
        if (token === liveGameTextToken && liveGameTextKey === key) {
          liveGameText = text;
        }
      });
    } else {
      manualGameTextKey = key;
      const token = (manualGameTextToken += 1);
      void loadGameText(request).then((text) => {
        if (token === manualGameTextToken && manualGameTextKey === key) {
          manualGameText = text;
        }
      });
    }
  }

  /**
   * A live poll only ever changes the live session. Growth of the same battle
   * keeps the sort and lookups; a new battle or a changed region resets them.
   */
  function applyLiveRoster(next: Roster, detectedRegion: Region | null) {
    const previous = liveRoster;
    const same = previous !== null && sameBattle(previous, next);
    const region = effectiveRegionFor(
      next.client,
      liveFallbackRegion,
      detectedRegion,
    );
    const previousRegion = liveStatsRegion;
    liveRoster = next;
    liveRegion = detectedRegion;
    monitorLiveRegion = detectedRegion;
    if (liveCatalogClient !== next.client) {
      liveCatalog = {};
      liveCatalogClient = null;
    }
    void ensureCatalog('live', next.client);
    if (!same) {
      liveSort = { key: 'default', direction: 'desc' };
      liveStatsRegion = region;
      startSessionStats('live', next, region);
      return;
    }
    liveStatsRegion = region;
    if (region !== previousRegion) {
      startSessionStats('live', next, region);
    } else {
      refreshSessionStats('live', next, region);
    }
  }

  function applyManualRoster(next: Roster) {
    manualRoster = next;
    manualSort = { key: 'default', direction: 'desc' };
    manualLookups = {};
    if (manualCatalogClient !== next.client) {
      manualCatalog = {};
      manualCatalogClient = null;
    }
    const region = effectiveRegionFor(
      next.client,
      normalizeWgRegion(manualRegion ?? preferences.region),
      null,
    );
    startSessionStats('manual', next, region);
    void ensureCatalog('manual', next.client);
  }

  function statsTasks(
    current: Roster,
    region: Region,
  ): ScheduledTask<Stats>[] {
    const client = current.client;
    return current.players
      .filter((player) => !isBotPlayer(player))
      .map((player) => ({
        key: lookupKey(client, region, player),
        run: () =>
          playerStats(
            region,
            player.name,
            numericId(player.accountId),
            numericId(player.shipId),
          ),
      }));
  }

  function numericId(value: string | null): string | null {
    if (value === null) {
      return null;
    }
    if (!/^\d{1,20}$/.test(value) || /^0+$/.test(value)) {
      return null;
    }
    return value;
  }

  function startSessionStats(
    kind: 'live' | 'manual',
    current: Roster,
    region: Region,
  ) {
    const scheduler = schedulerFor(kind);
    scheduler.reset();
    if (kind === 'live') {
      liveLookups = {};
    } else {
      manualLookups = {};
    }
    scheduler.setEnabled(preferences.networkEnabled);
    if (!preferences.networkEnabled) {
      return;
    }
    scheduler.update(statsTasks(current, region));
  }

  function refreshSessionStats(
    kind: 'live' | 'manual',
    current: Roster,
    region: Region,
  ) {
    if (!preferences.networkEnabled) {
      return;
    }
    const scheduler = schedulerFor(kind);
    const tasks = statsTasks(current, region);
    const existing = sessionLookups(kind);
    const relevant = new Set(tasks.map((task) => task.key));
    if (Object.keys(existing).some((key) => !relevant.has(key))) {
      const kept: Record<string, Lookup> = {};
      for (const [key, lookup] of Object.entries(existing)) {
        if (relevant.has(key)) {
          kept[key] = lookup;
        }
      }
      if (kind === 'live') {
        liveLookups = kept;
      } else {
        manualLookups = kept;
      }
    }
    scheduler.retain(relevant);
    scheduler.update(tasks);
  }

  function retryFailed() {
    if (!currentRoster || !preferences.networkEnabled) {
      return;
    }
    const kind = view === 'manual' ? 'manual' : 'live';
    const region =
      kind === 'manual'
        ? manualEffectiveRegion
        : effectiveRegionFor(
            currentRoster.client,
            liveFallbackRegion,
            liveRegion,
          );
    schedulerFor(kind).retry(statsTasks(currentRoster, region));
  }

  async function openFile() {
    if (openBusy || pendingOpen) {
      return;
    }
    openBusy = true;
    try {
      const path = await pickReplayFile(locale);
      if (!path) {
        return;
      }
      const next = await openReplay(path, monitorClient);
      if (next.client === 'wargaming') {
        // The file is parsed but no statistics are requested until the user
        // confirms a region. The dialog suspends the manual viewer only; live
        // monitoring and its region keep running in the background.
        regionReturnFocus = rememberFocus();
        pendingOpen = { roster: next };
        regionChoice = normalizeWgRegion(preferences.region);
        return;
      }
      completeManualOpen(next, null);
    } catch (error) {
      setError(error, 'readFailed');
    } finally {
      openBusy = false;
    }
  }

  function completeManualOpen(next: Roster, region: Region | null) {
    // A confirmed region belongs to the manual session. The live session
    // keeps its own fallback and detected region untouched.
    if (region !== null) {
      preferences.region = normalizeWgRegion(region);
      preferences.regionSelected = true;
      manualRegion = normalizeWgRegion(region);
    } else {
      manualRegion = null;
    }
    applyManualRoster(next);
    view = 'manual';
    void persist();
  }

  function confirmRegion() {
    const pending = pendingOpen;
    if (!pending) {
      return;
    }
    pendingOpen = null;
    const target = regionReturnFocus;
    regionReturnFocus = null;
    completeManualOpen(pending.roster, regionChoice);
    void restoreFocus(target);
  }

  function cancelRegion() {
    const pending = pendingOpen;
    if (!pending) {
      return;
    }
    pendingOpen = null;
    const target = regionReturnFocus;
    regionReturnFocus = null;
    // Return to the exact previous view. Monitoring was never paused, so it
    // continues in the state it had before the dialog opened.
    void restoreFocus(target);
  }

  function closeManual() {
    if (!manualRoster) {
      return;
    }
    manualScheduler.reset();
    manualScheduler.setEnabled(false);
    manualRoster = null;
    manualLookups = {};
    manualSort = { key: 'default', direction: 'desc' };
    manualCatalog = {};
    manualCatalogClient = null;
    manualRegion = null;
    if (view === 'manual') {
      view = 'home';
    }
  }

  /** Drops a live session that belonged to the previous folder or client. */
  function resetLiveSession() {
    liveScheduler.reset();
    liveScheduler.setEnabled(false);
    liveRoster = null;
    liveLookups = {};
    liveSort = { key: 'default', direction: 'desc' };
    liveCatalog = {};
    liveCatalogClient = null;
    liveStatsRegion = null;
    liveRegion = null;
    monitorLiveRegion = null;
    signature = null;
    monitorEpoch += 1;
    if (view === 'live') {
      view = 'home';
    }
  }

  function chooseDirectory(start: boolean) {
    if (!ready || directoryDialog) return;
    directoryRequest += 1;
    directoryReturnFocus = rememberFocus();
    directoryDialog = { start };
  }

  function closeDirectories() {
    directoryDialog = null;
    void restoreFocus(directoryReturnFocus);
    directoryReturnFocus = null;
  }

  async function applyDirectories(path: string | null, saved: string[]) {
    const enableMonitor = directoryDialog?.start;
    closeDirectories();
    if (!path) {
      preferences.savedGameRoots = saved;
      clearDirectory();
      return;
    }
    try {
      const request = directoryRequest + 1;
      directoryRequest = request;
      const previousRoot = preferences.gameRoot;
      const detected = await detectClient(path);
      if (request !== directoryRequest) {
        return;
      }
      const previousClient = monitorClient;
      const nextClient = monitoringClientFor(detected, preferences.client);
      const sourceChanged =
        path !== previousRoot || nextClient !== previousClient;
      preferences.savedGameRoots = saved;
      if (sourceChanged) clearGameTextCache();
      preferences.gameRoot = path;
      detectedClient = detected;
      if (sourceChanged) {
        resetLiveSession();
      }
      if (enableMonitor) {
        const wasRunning = preferences.monitorEnabled && !monitorPaused;
        preferences.monitorEnabled = true;
        monitorPaused = false;
        if (!sourceChanged && !wasRunning) {
          signature = null;
          monitorEpoch += 1;
        }
      }
      await persist();
      if (detected && sourceChanged) {
        void maybePromptGameTextDownload(detected);
      }
    } catch (error) {
      setError(error, 'pickerDirectory');
    }
  }

  /** Inspects a folder for install markers without failing the selection. */
  async function detectClient(path: string): Promise<Client | null> {
    try {
      const inspection = await inspectGameDirectory(path);
      return inspection.client;
    } catch {
      return null;
    }
  }

  function clearDirectory() {
    directoryRequest += 1;
    const hadSource =
      preferences.gameRoot !== null ||
      detectedClient !== null ||
      liveRoster !== null;
    clearGameTextCache();
    preferences.gameRoot = null;
    preferences.monitorEnabled = false;
    monitorPaused = false;
    detectedClient = null;
    if (hadSource) {
      resetLiveSession();
    }
    void persist();
  }

  function enableMonitor() {
    if (!preferences.gameRoot) {
      chooseDirectory(true);
      return;
    }
    preferences.monitorEnabled = true;
    monitorPaused = false;
    signature = null;
    monitorEpoch += 1;
    void persist();
  }

  function disableMonitor() {
    preferences.monitorEnabled = false;
    monitorPaused = false;
    void persist();
  }

  function pauseMonitor() {
    monitorPaused = true;
  }

  function resumeMonitor() {
    monitorPaused = false;
    signature = null;
    monitorEpoch += 1;
  }

  function toggleMonitorSetting() {
    if (preferences.monitorEnabled) {
      disableMonitor();
    } else {
      enableMonitor();
    }
  }

  function monitorTileAction() {
    if (liveRoster) {
      view = 'live';
      return;
    }
    if (preferences.monitorEnabled) {
      if (monitorPaused) {
        resumeMonitor();
      } else {
        pauseMonitor();
      }
      return;
    }
    enableMonitor();
  }

  function monitorToggleAction() {
    if (preferences.monitorEnabled) {
      if (monitorPaused) {
        resumeMonitor();
      } else {
        pauseMonitor();
      }
      return;
    }
    enableMonitor();
  }

  function monitorCommand() {
    monitorToggleAction();
  }

  function selectClient(client: Client) {
    if (preferences.client === client) {
      return;
    }
    const previousClient = monitoringClientFor(
      detectedClient,
      preferences.client,
    );
    preferences.client = client;
    const nextClient = monitoringClientFor(detectedClient, preferences.client);
    if (nextClient !== previousClient) {
      resetLiveSession();
    }
    void persist();
  }

  function selectTheme(theme: Theme) {
    if (preferences.theme === theme) {
      return;
    }
    preferences.theme = theme;
    void persist();
  }

  function selectLanguage(language: Language) {
    if (preferences.language === language) {
      return;
    }
    preferences.language = language;
    void persist();
  }

  function selectGameLanguage(language: Language) {
    if (preferences.gameLanguage === language) {
      return;
    }
    preferences.gameLanguage = language;
    void persist();
  }

  function selectRegion(region: Region) {
    if (!isWgRegion(region)) {
      return;
    }
    const normalized = normalizeWgRegion(region);
    preferences.region = normalized;
    preferences.regionSelected = true;
    liveFallbackRegion = normalized;
    liveRegionSelected = true;
    void persist();
    // The manual WoWs session follows an explicit settings change.
    if (manualRoster && manualRoster.client === 'wargaming') {
      manualRegion = null;
      if (preferences.networkEnabled) {
        startSessionStats('manual', manualRoster, normalized);
      } else {
        manualScheduler.setEnabled(false);
        manualLookups = {};
      }
    }
    // A detected live region keeps priority until it is cleared or automatic
    // detection is disabled, so a fallback edit must not requery that battle.
    if (
      liveRoster &&
      liveRoster.client === 'wargaming' &&
      (liveRegion === null || !preferences.autoRegion)
    ) {
      const next = normalizeWgRegion(normalized);
      if (liveStatsRegion !== next) {
        liveStatsRegion = next;
        if (preferences.networkEnabled) {
          startSessionStats('live', liveRoster, next);
        } else {
          liveScheduler.setEnabled(false);
          liveLookups = {};
        }
      }
    }
  }

  function toggleAutoRegion() {
    preferences.autoRegion = !preferences.autoRegion;
    if (!preferences.autoRegion) {
      liveRegion = null;
      monitorLiveRegion = null;
    }
    signature = null;
    monitorEpoch += 1;
    void persist();
    // Automatic detection only affects the live session. A manual replay
    // keeps the region the user chose for it.
    if (liveRoster && liveRoster.client === 'wargaming') {
      const next = effectiveRegionFor(
        liveRoster.client,
        liveFallbackRegion,
        liveRegion,
      );
      if (next !== liveStatsRegion) {
        liveStatsRegion = next;
        if (preferences.networkEnabled) {
          startSessionStats('live', liveRoster, next);
        } else {
          liveScheduler.setEnabled(false);
          liveLookups = {};
        }
      }
    }
  }

  function requestNetwork() {
    networkErrorState = null;
    optInOpen = true;
  }

  function cancelNetwork() {
    if (networkSaving) {
      return;
    }
    networkErrorState = null;
    optInOpen = false;
  }

  async function confirmNetwork() {
    if (networkSaving) {
      return;
    }
    const candidate: Preferences = {
      ...$state.snapshot(preferences),
      region: normalizeWgRegion(preferences.region),
      networkEnabled: true,
    };
    networkSaving = true;
    networkErrorState = null;
    try {
      await savePreferences(candidate);
      preferences.networkEnabled = true;
      optInOpen = false;
      if (liveRoster) {
        startSessionStats(
          'live',
          liveRoster,
          liveEffectiveRegion ??
            effectiveRegionFor(liveRoster.client, liveFallbackRegion, liveRegion),
        );
      }
      if (manualRoster) {
        startSessionStats('manual', manualRoster, manualEffectiveRegion);
      }
    } catch (error) {
      networkErrorState = { error, fallback: 'saveSettings' };
    } finally {
      networkSaving = false;
    }
  }

  function disableNetwork() {
    networkErrorState = null;
    preferences.networkEnabled = false;
    void persist();
    liveScheduler.setEnabled(false);
    manualScheduler.setEnabled(false);
    liveLookups = {};
    manualLookups = {};
  }

  function updateFailureCode(error: unknown): string {
    if (typeof error === 'string') {
      return error;
    }
    return error instanceof Error ? error.message : '';
  }

  function failUpdateCheck(code: string) {
    const keepOffer =
      updateView.phase === 'available' && updateView.version !== null;
    updateView = {
      ...updateView,
      phase: keepOffer ? 'available' : 'idle',
      version: keepOffer ? updateView.version : null,
      notes: keepOffer ? updateView.notes : null,
      checking: false,
      error: { kind: 'check', code },
    };
  }

  async function checkForUpdates() {
    if (storeManaged !== false || updateCheckInFlight || updateInstallInFlight) {
      return;
    }
    if (!canCheckUpdate(updateView)) {
      return;
    }
    updateCheckInFlight = true;
    updateView = { ...updateView, checking: true, error: null };
    try {
      const result = normalizeUpdateCheck(await checkUpdate());
      if (result?.status === 'available' && result.version !== null) {
        updateView = {
          ...updateView,
          phase: 'available',
          version: result.version,
          notes: result.notes,
          checking: false,
          installing: false,
          error: null,
        };
      } else if (result?.status === 'current') {
        updateView = {
          ...updateView,
          phase: 'current',
          version: result.version,
          notes: null,
          checking: false,
          installing: false,
          error: null,
        };
      } else if (result?.status === 'unconfigured') {
        updateView = {
          ...updateView,
          phase: 'unconfigured',
          version: null,
          notes: null,
          checking: false,
          installing: false,
          error: null,
        };
      } else {
        failUpdateCheck('UPDATE_CHECK_FAILED');
      }
    } catch (error) {
      failUpdateCheck(updateFailureCode(error));
    } finally {
      updateCheckInFlight = false;
    }
  }

  async function installOfferedUpdate() {
    if (
      storeManaged !== false ||
      !ready ||
      updateInstallInFlight ||
      updateCheckInFlight ||
      !canInstallUpdate(updateView) ||
      updateView.version === null
    ) {
      return;
    }
    const version = updateView.version;
    updateInstallInFlight = true;
    updateView = { ...updateView, installing: true, error: null };
    updateProgress = null;
    let active = true;
    try {
      await installUpdate(version, (event) => {
        if (!active || event.kind !== 'appUpdate') {
          return;
        }
        if (event.state === 'running') {
          updateProgress = event;
        } else {
          active = false;
          updateProgress = null;
        }
      });
      active = false;
      updateProgress = null;
      updateView = {
        ...updateView,
        phase: 'current',
        version: null,
        notes: null,
        checking: false,
        installing: false,
        error: null,
      };
    } catch (error) {
      updateView = {
        ...updateView,
        installing: false,
        error: { kind: 'install', code: updateFailureCode(error) },
      };
    } finally {
      active = false;
      updateProgress = null;
      updateInstallInFlight = false;
    }
  }

  function toggleAutoCheckUpdates() {
    preferences.autoCheckUpdates = !preferences.autoCheckUpdates;
    void persist();
  }

  function selectCloseBehavior(behavior: CloseBehavior) {
    if (preferences.closeBehavior === behavior) {
      return;
    }
    preferences.closeBehavior = behavior;
    void persist();
  }

  function handleCloseRequested(payload: ClosePromptPayload | undefined) {
    // Duplicate close requests never stack prompts or replace an open one.
    if (closePrompt) {
      return;
    }
    closePromptReturnFocus = rememberFocus();
    closePromptBusy = false;
    closePromptError = '';
    closePrompt = { trayAvailable: payload?.trayAvailable !== false };
  }

  function cancelClosePrompt() {
    if (closePromptBusy) {
      return;
    }
    closePrompt = null;
    closePromptError = '';
    const target = closePromptReturnFocus;
    closePromptReturnFocus = null;
    void restoreFocus(target);
  }

  async function chooseCloseAction(action: 'exit' | 'tray', remember: boolean) {
    if (!closePrompt || closePromptBusy) {
      return;
    }
    closePromptBusy = true;
    closePromptError = '';
    try {
      if (remember) {
        const candidate: Preferences = {
          ...$state.snapshot(preferences),
          closeBehavior: action,
        };
        try {
          await savePreferences(candidate);
          preferences.closeBehavior = action;
        } catch {
          closePromptError = t(locale, 'close.saveError');
          return;
        }
      }
      if (action === 'tray') {
        if (!closePrompt.trayAvailable) {
          closePromptError = t(locale, 'close.trayUnavailable');
          return;
        }
        try {
          await hideMainWindow();
        } catch (error) {
          if (errorMessage(error) === 'tray-unavailable') {
            closePrompt = { ...closePrompt, trayAvailable: false };
            closePromptError = t(locale, 'close.trayUnavailable');
          } else {
            closePromptError = t(locale, 'close.hideError');
          }
          return;
        }
        closePrompt = null;
        closePromptError = '';
        closePromptReturnFocus = null;
        return;
      }
      try {
        await quitApplication();
      } catch {
        closePromptError = t(locale, 'close.quitError');
        return;
      }
      closePrompt = null;
      closePromptError = '';
      closePromptReturnFocus = null;
    } finally {
      closePromptBusy = false;
    }
  }

  async function trayToggleMonitor() {
    if (!ready) {
      return;
    }
    if (!preferences.gameRoot) {
      // Show the shared directory list even when launched from the tray.
      try {
        await showMainWindow();
      } catch {
        // The native tray already restores the window on its own click.
      }
      chooseDirectory(true);
      return;
    }
    if (!preferences.monitorEnabled) {
      enableMonitor();
      return;
    }
    if (monitorPaused) {
      resumeMonitor();
      return;
    }
    disableMonitor();
  }

  async function trayOpenReplay() {
    try {
      await showMainWindow();
    } catch {
      // The native side already restored the window before emitting this.
    }
    if (!ready) {
      return;
    }
    await openFile();
  }

  function handleMonitorTick() {
    if (
      !ready ||
      pollBusy ||
      !preferences.monitorEnabled ||
      monitorPaused ||
      preferences.gameRoot === null
    ) {
      return;
    }
    void runPoll(
      preferences.gameRoot,
      monitorClient,
      preferences.autoRegion,
      monitorEpoch,
      'tick',
    );
  }

  function handleSort(key: SortKey) {
    const kind = view === 'manual' ? 'manual' : 'live';
    const current = kind === 'manual' ? manualSort : liveSort;
    const next = nextSortState(current, key);
    if (kind === 'manual') {
      manualSort = next;
    } else {
      liveSort = next;
    }
  }

  function rememberFocus(): HTMLElement | null {
    return document.activeElement instanceof HTMLElement
      ? document.activeElement
      : null;
  }

  async function restoreFocus(target: HTMLElement | null) {
    if (!target) {
      return;
    }
    await tick();
    if (target.isConnected) {
      target.focus();
    }
  }

  function openSettings() {
    settingsReturnFocus = rememberFocus();
    settingsOpen = true;
  }

  async function closeSettings() {
    settingsOpen = false;
    const target = settingsReturnFocus;
    settingsReturnFocus = null;
    await restoreFocus(target);
  }

  function openAbout() {
    aboutReturnFocus = rememberFocus();
    aboutOpen = true;
  }

  async function closeAbout() {
    aboutOpen = false;
    const target = aboutReturnFocus;
    aboutReturnFocus = null;
    await restoreFocus(target);
  }

  function toggleCatalogUpdates() {
    preferences.catalogUpdates = !preferences.catalogUpdates;
    void persist();
  }

  function toggleFadeByBattles() {
    preferences.fadeByBattles = !preferences.fadeByBattles;
    void persist();
  }

  function togglePreferGameShipNames() {
    preferences.preferGameShipNames = !preferences.preferGameShipNames;
    void persist();
  }

  /**
   * Refreshes game text after a managed file changed. Only the text lookup is
   * repeated for active rosters; statistics, sorting and session identity stay
   * untouched.
   */
  function reloadGameTextAfterChange() {
    clearGameTextCache();
    if (liveRoster) {
      liveGameTextKey = '';
      refreshGameText('live', liveRoster, liveCatalog);
    }
    if (manualRoster) {
      manualGameTextKey = '';
      refreshGameText('manual', manualRoster, manualCatalog);
    }
  }

  function toggleGameTextAutoUpdate() {
    preferences.gameTextAutoUpdate = !preferences.gameTextAutoUpdate;
    void persist();
  }

  function openGameTextManager() {
    gameTextReturnFocus = rememberFocus();
    gameTextManagerOpen = true;
  }

  async function closeGameTextManager() {
    gameTextManagerOpen = false;
    const target = gameTextReturnFocus;
    gameTextReturnFocus = null;
    await restoreFocus(target);
  }

  function rawErrorCode(error: unknown): string {
    if (typeof error === 'string') {
      return error;
    }
    return error instanceof Error ? error.message : '';
  }

  function closeGameTextPrompt() {
    if (gameTextPromptBusy) {
      return;
    }
    gameTextPromptOpen = false;
    gameTextPromptTarget = null;
    gameTextPromptError = '';
  }

  function dismissGameTextPromptForever() {
    if (gameTextPromptBusy) {
      return;
    }
    preferences.gameTextPromptDismissed = true;
    void persist();
    gameTextPromptOpen = false;
    gameTextPromptTarget = null;
    gameTextPromptError = '';
  }

  async function downloadPromptGameText() {
    const target = gameTextPromptTarget;
    if (!target || gameTextPromptBusy) {
      return;
    }
    gameTextPromptBusy = true;
    gameTextPromptError = '';
    gameTextPromptProgress = null;
    let active = true;
    try {
      const outcome = await downloadGameText(
        target.client,
        target.language,
        'auto',
        (event) => {
          if (
            !active ||
            event.kind !== 'gameText' ||
            event.scope !== `game-text:${target.client}:${target.language}`
          ) {
            return;
          }
          if (event.state === 'running') {
            gameTextPromptProgress = event;
          } else {
            gameTextPromptProgress = null;
          }
        },
      );
      if (outcome.updated) {
        reloadGameTextAfterChange();
      }
      gameTextPromptOpen = false;
      gameTextPromptTarget = null;
    } catch (error) {
      gameTextPromptError = rawErrorCode(error);
    } finally {
      active = false;
      gameTextPromptProgress = null;
      gameTextPromptBusy = false;
    }
  }

  /**
   * Asks once after a directory selection succeeds and the detected client's
   * selected game language has no local or managed full MO. Ordinary startup,
   * failed detection and already available languages never open this prompt.
   */
  async function maybePromptGameTextDownload(client: Client) {
    if (preferences.gameTextPromptDismissed) {
      return;
    }
    try {
      const overview = await gameTextStatus();
      const language = gameLocale;
      const status = overview.clients
        .find((entry) => entry.client === client)
        ?.languages.find((entry) => entry.language === language);
      if (!status || isGameTextAvailable(status)) {
        return;
      }
      gameTextPromptTarget = { client, language };
      gameTextPromptError = '';
      gameTextPromptOpen = true;
    } catch {
      // A failed status read never starts a download and never blocks the
      // directory selection.
    }
  }

  async function runGameTextAutoUpdate() {
    let active = true;
    gameTextAutoProgress = null;
    try {
      const summary = await autoUpdateGameText((event) => {
        if (!active || event.kind !== 'gameText') {
          return;
        }
        if (event.state === 'running') {
          gameTextAutoProgress = event;
        } else if (gameTextAutoProgress?.scope === event.scope) {
          gameTextAutoProgress = null;
        }
      });
      if (summary.updated > 0) {
        reloadGameTextAfterChange();
      }
    } catch {
      // Automatic updates keep the previous usable copies on failure and stay
      // silent; a manual check reports errors in the manager.
    } finally {
      active = false;
      gameTextAutoProgress = null;
    }
  }

  function setStableBattles(kind: 'account' | 'ship', value: number) {
    const fallback =
      kind === 'account' ? DEFAULT_ACCOUNT_STABLE : DEFAULT_SHIP_STABLE;
    const normalized = normalizeStableBattles(value, fallback);
    const current =
      kind === 'account'
        ? preferences.accountStableBattles
        : preferences.shipStableBattles;
    if (normalized === current) {
      return;
    }
    if (kind === 'account') {
      preferences.accountStableBattles = normalized;
    } else {
      preferences.shipStableBattles = normalized;
    }
    void persist();
  }

  function setStatsRetryCount(value: number) {
    const normalized = normalizeStatsRetryCount(value, DEFAULT_STATS_RETRY_COUNT);
    if (normalized === preferences.statsRetryCount) {
      return;
    }
    preferences.statsRetryCount = normalized;
    void persist();
  }

  function pushLanSnapshotNow() {
    if (!ready || !lanShareStatus?.running) {
      return;
    }
    const useManual = view === 'manual' && manualRoster !== null;
    const activeRoster = useManual ? manualRoster : liveRoster;
    const activeSource = useManual ? 'manual' : liveRoster ? 'live' : 'idle';
    const activeLookups = useManual ? manualLookups : liveLookups;
    const activeCatalog = useManual ? manualCatalog : liveCatalog;
    const activeGameText = useManual ? manualGameText : liveGameText;
    const activeClient = activeRoster ? activeRoster.client : monitorClient;
    const activeRegion = useManual
      ? manualEffectiveRegion
      : liveRoster
        ? (liveEffectiveRegion ??
          effectiveRegionFor(liveRoster.client, liveFallbackRegion, liveRegion))
        : displayRegion;
    const tracked = activeRoster
      ? activeRoster.players.filter((player) => !isBotPlayer(player)).length
      : 0;
    const loading = Object.values(activeLookups).filter(
      (lookup) => lookup.state === 'loading',
    ).length;
    const done = Object.values(activeLookups).filter(
      (lookup) => lookup.state === 'done',
    ).length;

    const snapshot = buildLanSnapshot({
      source: activeSource,
      locale,
      gameLocale,
      theme: preferences.theme,
      networkEnabled: preferences.networkEnabled,
      monitorState,
      client: activeClient,
      region: activeRegion,
      roster: activeRoster,
      lookups: activeLookups,
      catalog: activeCatalog,
      gameText: activeGameText,
      loadingCount: loading,
      doneCount: done,
      totalTracked: tracked,
      accountStableBattles: preferences.accountStableBattles,
      shipStableBattles: preferences.shipStableBattles,
      fadeByBattles: preferences.fadeByBattles,
    });
    void lanShareUpdateSnapshot(JSON.stringify(snapshot)).catch(() => {
      // Companion snapshot sync is best-effort and never blocks the desktop UI.
    });
  }

  function scheduleLanSnapshotPush() {
    if (!ready || !lanShareStatus?.running) {
      return;
    }
    if (lanShareSnapshotTimer !== undefined) {
      return;
    }
    lanShareSnapshotTimer = window.setTimeout(() => {
      lanShareSnapshotTimer = undefined;
      pushLanSnapshotNow();
    }, 150);
  }

  async function syncLanShare(
    enabled: boolean,
    port: number,
    token: string | null,
  ) {
    if (lanShareBusy) {
      return;
    }
    const normalizedPort = normalizeLanSharePort(port, DEFAULT_LAN_SHARE_PORT);
    const normalizedToken = normalizeLanShareToken(token);
    lanShareBusy = true;
    lanShareError = '';
    try {
      const next = await lanShareConfigure(
        enabled,
        normalizedPort,
        normalizedToken,
      );
      lanShareStatus = next;
      const nextToken = normalizeLanShareToken(next.token) ?? normalizedToken;
      const changed =
        preferences.lanShareEnabled !== enabled ||
        preferences.lanSharePort !== normalizedPort ||
        preferences.lanShareToken !== nextToken;
      preferences.lanShareEnabled = enabled;
      preferences.lanSharePort = normalizedPort;
      preferences.lanShareToken = nextToken;
      if (next.error) {
        lanShareError = next.error;
      }
      if (changed) {
        void persist();
      }
      if (next.running) {
        pushLanSnapshotNow();
      }
    } catch (error) {
      lanShareError = errorMessage(error);
    } finally {
      lanShareBusy = false;
    }
  }

  function toggleLanShare() {
    void syncLanShare(
      !preferences.lanShareEnabled,
      preferences.lanSharePort,
      preferences.lanShareToken,
    );
  }

  function setLanSharePort(port: number) {
    const normalized = normalizeLanSharePort(port, DEFAULT_LAN_SHARE_PORT);
    if (normalized === preferences.lanSharePort && !lanShareStatus?.error) {
      return;
    }
    void syncLanShare(
      preferences.lanShareEnabled,
      normalized,
      preferences.lanShareToken,
    );
  }

  async function rotateLanShareToken() {
    if (lanShareBusy) {
      return;
    }
    lanShareBusy = true;
    lanShareError = '';
    try {
      const next = await lanShareRotateToken();
      lanShareStatus = next;
      const nextToken = normalizeLanShareToken(next.token);
      if (nextToken && nextToken !== preferences.lanShareToken) {
        preferences.lanShareToken = nextToken;
        void persist();
      }
    } catch (error) {
      lanShareError = errorMessage(error);
    } finally {
      lanShareBusy = false;
    }
  }

  function openLanShare() {
    lanShareReturnFocus = rememberFocus();
    lanShareOpen = true;
    void fetchLanShareStatus()
      .then((next) => {
        lanShareStatus = next;
      })
      .catch(() => {});
  }

  async function closeLanShare() {
    lanShareOpen = false;
    const target = lanShareReturnFocus;
    lanShareReturnFocus = null;
    await restoreFocus(target);
  }

  async function loadCatalogSummary(client: Client) {
    const request = catalogRequest[client] ?? 0;
    try {
      const info = await catalogInfo(client);
      if ((catalogRequest[client] ?? 0) !== request) {
        return;
      }
      catalogInfos = { ...catalogInfos, [client]: info };
    } catch {
      // A missing summary leaves the bundled date out of the tile; the
      // catalog itself is still loaded lazily when a roster appears.
    }
  }

  async function updateCatalog(client: Client) {
    const request = (catalogRequest[client] ?? 0) + 1;
    catalogRequest[client] = request;
    catalogBusy = { ...catalogBusy, [client]: true };
    catalogErrors = { ...catalogErrors, [client]: '' };
    catalogNotices = { ...catalogNotices, [client]: undefined };
    const nextProgress = { ...catalogProgress };
    delete nextProgress[client];
    catalogProgress = nextProgress;
    try {
      const previous =
        catalogInfos[client] ??
        (await catalogInfo(client).catch(() => undefined));
      if ((catalogRequest[client] ?? 0) !== request) {
        return;
      }
      const scope = `catalog:${client}`;
      const info = await refreshCatalog(client, (event) => {
        if (
          (catalogRequest[client] ?? 0) !== request ||
          event.kind !== 'catalog' ||
          event.scope !== scope
        ) {
          return;
        }
        if (event.state === 'running') {
          catalogProgress = { ...catalogProgress, [client]: event };
        } else {
          const next = { ...catalogProgress };
          delete next[client];
          catalogProgress = next;
        }
      });
      if ((catalogRequest[client] ?? 0) !== request) {
        return;
      }
      const loaded = await loadShips(client);
      if ((catalogRequest[client] ?? 0) !== request) {
        return;
      }
      catalogInfos = { ...catalogInfos, [client]: info };
      const unchanged =
        previous !== undefined &&
        previous.version === info.version &&
        previous.date === info.date &&
        previous.count === info.count &&
        previous.source === info.source &&
        previous.digest === info.digest;
      catalogNotices = {
        ...catalogNotices,
        [client]: unchanged
          ? { kind: 'current', version: info.version }
          : { kind: 'updated', version: info.version, date: info.date },
      };
      if (liveRoster?.client === client) {
        liveCatalog = loaded;
        liveCatalogClient = client;
      }
      if (manualRoster?.client === client) {
        manualCatalog = loaded;
        manualCatalogClient = client;
      }
    } catch (error) {
      if ((catalogRequest[client] ?? 0) !== request) {
        return;
      }
      catalogErrors = {
        ...catalogErrors,
        [client]: errorMessage(error),
      };
    } finally {
      if ((catalogRequest[client] ?? 0) === request) {
        catalogBusy = { ...catalogBusy, [client]: false };
        if (client in catalogProgress) {
          const next = { ...catalogProgress };
          delete next[client];
          catalogProgress = next;
        }
      }
    }
  }

  function onKeydown(event: KeyboardEvent) {
    if (closePrompt) {
      if (event.key === 'Escape' && !event.defaultPrevented) {
        event.preventDefault();
        cancelClosePrompt();
      }
      return;
    }
    if (directoryDialog) {
      if (event.key === 'Escape') {
        event.preventDefault();
        closeDirectories();
      }
      return;
    }
    if (event.key === 'Escape') {
      if (gameTextPromptOpen) {
        closeGameTextPrompt();
        return;
      }
      if (gameTextManagerOpen) {
        void closeGameTextManager();
        return;
      }
      if (pendingOpen) {
        cancelRegion();
        return;
      }
      if (optInOpen) {
        if (!networkSaving) {
          networkErrorState = null;
          optInOpen = false;
        }
        return;
      }
      if (lanShareOpen) {
        void closeLanShare();
        return;
      }
      if (aboutOpen) {
        void closeAbout();
        return;
      }
      if (settingsOpen) {
        void closeSettings();
      }
      return;
    }
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'o') {
      event.preventDefault();
      void openFile();
    }
  }

  async function runPoll(
    root: string,
    client: Client,
    autoRegion: boolean,
    epoch: number,
    source: 'immediate' | 'timer' | 'tick' = 'immediate',
  ) {
    if (pollBusy) {
      return;
    }
    const startedAt = Date.now();
    if (source !== 'immediate' && startedAt - lastPollStartedAt < 1500) {
      return;
    }
    lastPollStartedAt = startedAt;
    pollBusy = true;
    try {
      const previous =
        signature === null ? null : livePollKey(signature, liveRegion);
      const result = await pollLive(root, client, previous, autoRegion);
      if (
        epoch !== monitorEpoch ||
        monitorPaused ||
        !preferences.monitorEnabled ||
        client !== monitorClient ||
        autoRegion !== preferences.autoRegion
      ) {
        return;
      }
      if (result) {
        signature = result.signature;
        applyLiveRoster(result.roster, result.region);
      }
    } catch (error) {
      if (epoch === monitorEpoch && preferences.monitorEnabled) {
        setError(error, 'monitorDirectory');
      }
    } finally {
      pollBusy = false;
    }
  }

  $effect(() => {
    const enabled =
      ready &&
      preferences.monitorEnabled &&
      preferences.gameRoot !== null &&
      !monitorPaused;
    if (!enabled) {
      return;
    }
    const root = preferences.gameRoot;
    const client = monitorClient;
    const autoRegion = preferences.autoRegion;
    if (!root) {
      return;
    }
    const epoch = monitorEpoch;
    const timer = window.setInterval(() => {
      // While WebView2 reports the page hidden, the native tray ticker owns
      // the guarded poll so both loops never poll the same battle twice.
      if (document.visibilityState === 'visible') {
        void runPoll(root, client, autoRegion, epoch, 'timer');
      }
    }, 2000);
    void runPoll(root, client, autoRegion, epoch);
    return () => window.clearInterval(timer);
  });

  $effect(() => {
    if (!ready || !liveRoster) {
      if (liveGameTextKey !== '') {
        clearSessionGameText('live');
      }
      return;
    }
    refreshGameText('live', liveRoster, liveCatalog);
  });

  $effect(() => {
    if (!manualRoster) {
      if (manualGameTextKey !== '') {
        clearSessionGameText('manual');
      }
      return;
    }
    refreshGameText('manual', manualRoster, manualCatalog);
  });

  onMount(() => {
    systemLanguages = [
      ...(typeof navigator !== 'undefined' && navigator.languages
        ? Array.from(navigator.languages)
        : []),
      ...(typeof navigator !== 'undefined' && navigator.language
        ? [navigator.language]
        : []),
    ];
    void applicationVersion().then((value) => {
      appVersion = value;
    });
    void (async () => {
      storeManaged = await storeManagedUpdates().catch(() => null);
      try {
        const loaded = await loadPreferences();
        preferences = {
          ...loaded,
          savedGameRoots: loaded.savedGameRoots ?? (loaded.gameRoot ? [loaded.gameRoot] : []),
          region: normalizeWgRegion(loaded.region),
          autoRegion: loaded.autoRegion !== false,
          fadeByBattles: loaded.fadeByBattles !== false,
          accountStableBattles: normalizeStableBattles(
            loaded.accountStableBattles,
            DEFAULT_PREFERENCES.accountStableBattles,
          ),
          shipStableBattles: normalizeStableBattles(
            loaded.shipStableBattles,
            DEFAULT_PREFERENCES.shipStableBattles,
          ),
          theme: loaded.theme === 'light' ? 'light' : 'dark',
          language: normalizeLanguagePreference(loaded.language),
          gameLanguage: normalizeLanguagePreference(loaded.gameLanguage),
          preferGameShipNames: normalizePreferGameShipNamesPreference(
            loaded.preferGameShipNames,
          ),
          gameTextAutoUpdate: normalizeGameTextAutoUpdatePreference(
            loaded.gameTextAutoUpdate,
          ),
          gameTextPromptDismissed: normalizeGameTextPromptDismissedPreference(
            loaded.gameTextPromptDismissed,
          ),
          networkEnabled: normalizeNetworkPreference(loaded.networkEnabled),
          autoCheckUpdates: normalizeAutoCheckPreference(
            loaded.autoCheckUpdates,
          ),
          catalogUpdates: normalizeCatalogUpdatesPreference(
            loaded.catalogUpdates,
          ),
          regionSelected: normalizeRegionSelectedPreference(
            loaded.regionSelected,
          ),
          closeBehavior: normalizeCloseBehaviorPreference(loaded.closeBehavior),
          statsRetryCount: normalizeStatsRetryCount(
            loaded.statsRetryCount,
            DEFAULT_PREFERENCES.statsRetryCount,
          ),
          lanShareEnabled: normalizeLanShareEnabled(loaded.lanShareEnabled),
          lanSharePort: normalizeLanSharePort(
            loaded.lanSharePort,
            DEFAULT_PREFERENCES.lanSharePort,
          ),
          lanShareToken: normalizeLanShareToken(loaded.lanShareToken),
        };
      } catch (error) {
        setError(error, 'loadSettings');
        // A failed preference read must not grant network access. The backend
        // already returns offline defaults for a corrupt file.
        preferences = {
          ...preferences,
          networkEnabled: false,
          catalogUpdates: false,
          gameTextAutoUpdate: false,
          regionSelected: false,
          closeBehavior: 'ask',
          lanShareEnabled: false,
        };
      }
      void fetchLanShareStatus()
        .then(async (status) => {
          lanShareStatus = status;
          const serverToken = normalizeLanShareToken(status.token);
          if (
            preferences.lanShareEnabled &&
            !preferences.lanShareToken &&
            serverToken
          ) {
            preferences.lanShareToken = serverToken;
            void savePreferences($state.snapshot(preferences)).catch(() => {});
          }
          if (status.running) {
            pushLanSnapshotNow();
          }
        })
        .catch(() => {});
      if (storeManaged === false && !autoUpdateCheckStarted && preferences.autoCheckUpdates) {
        autoUpdateCheckStarted = true;
        void checkForUpdates();
      }
      // Resolve the install marker before monitoring can start, so a stale
      // saved client never chooses the wrong parser on a restored folder.
      if (preferences.gameRoot) {
        detectedClient = await detectClient(preferences.gameRoot);
      }
      liveFallbackRegion = normalizeWgRegion(preferences.region);
      liveRegionSelected = preferences.regionSelected;
      ready = true;
      void loadCatalogSummary('wargaming');
      void loadCatalogSummary('lesta');
      if (preferences.catalogUpdates) {
        void updateCatalog('wargaming');
        void updateCatalog('lesta');
      }
      if (preferences.gameTextAutoUpdate) {
        void runGameTextAutoUpdate();
      }
    })();
  });

  $effect(() => {
    if (!ready || !lanShareOpen) {
      return;
    }
    let cancelled = false;
    const poll = async () => {
      try {
        const next = await fetchLanShareStatus();
        if (!cancelled) {
          lanShareStatus = next;
        }
      } catch {
        // Ignore transient status refresh errors while the flyout is visible.
      }
    };
    const timer = window.setInterval(() => {
      void poll();
    }, 3000);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  });

  $effect(() => {
    if (!ready || !lanShareStatus?.running) {
      return;
    }
    void view;
    void liveRoster;
    void liveLookups;
    void liveCatalog;
    void liveGameText;
    void liveEffectiveRegion;
    void manualRoster;
    void manualLookups;
    void manualCatalog;
    void manualGameText;
    void manualEffectiveRegion;
    void locale;
    void gameLocale;
    void preferences.theme;
    void preferences.networkEnabled;
    void preferences.accountStableBattles;
    void preferences.shipStableBattles;
    void preferences.fadeByBattles;
    void monitorState;
    void displayRegion;
    scheduleLanSnapshotPush();
  });

  $effect(() => {
    document.documentElement.dataset.theme =
      preferences.theme === 'light' ? 'light' : 'dark';
  });

  $effect(() => {
    document.documentElement.lang = locale;
    const title = t(locale, 'app.windowTitle');
    document.title = title;
    void setWindowTitle(title);
  });

  $effect(() => {
    if (!ready) {
      return;
    }
    void syncTray(locale, monitorMode === 'running').catch(() => {
      // The tray is optional; a failed sync never affects the interface.
    });
  });

  onMount(() => {
    // A native picker can return focus to WebView2 with :focus-visible set
    // even when the dialog was opened with the mouse.
    const root = document.documentElement;
    const keyboard = (event: KeyboardEvent) => {
      if (['Alt', 'Control', 'Meta', 'Shift'].includes(event.key)) return;
      root.toggleAttribute('data-keyboard-nav', true);
    };
    const pointer = () => root.removeAttribute('data-keyboard-nav');
    window.addEventListener('keydown', keyboard, true);
    window.addEventListener('pointerdown', pointer, true);
    return () => {
      if (lanShareSnapshotTimer !== undefined) {
        window.clearTimeout(lanShareSnapshotTimer);
        lanShareSnapshotTimer = undefined;
      }
      window.removeEventListener('keydown', keyboard, true);
      window.removeEventListener('pointerdown', pointer, true);
      pointer();
    };
  });

  onMount(() => {
    let disposed = false;
    const cleanups: (() => void)[] = [];
    const keep = (off: () => void) => {
      if (disposed) {
        off();
      } else {
        cleanups.push(off);
      }
    };
    void listenDesktop<ClosePromptPayload>('close-requested', (payload) => {
      handleCloseRequested(payload);
    }).then(keep);
    void listenDesktop<null>('tray-toggle-monitor', () => {
      void trayToggleMonitor();
    }).then(keep);
    void listenDesktop<null>('tray-open-replay', () => {
      void trayOpenReplay();
    }).then(keep);
    void listenDesktop<null>('monitor-tick', () => {
      handleMonitorTick();
    }).then(keep);
    return () => {
      disposed = true;
      for (const off of cleanups.splice(0)) {
        off();
      }
    };
  });
</script>

<svelte:window onkeydown={onKeydown} />

<div class="app-shell">
  <TitleBar {locale} />

  <div class="screen-layer">
    {#if !ready}
      <div class="boot">{t(locale, 'app.boot')}</div>
    {:else if view !== 'home' && currentRoster && currentSplit}
      <MatchView
        {locale}
        {gameLocale}
        gameText={view === 'manual' ? manualGameText : liveGameText}
        roster={currentRoster}
        {preferences}
        lookups={currentLookups}
        catalog={currentCatalog}
        sort={currentSort}
        {metric}
        {chartMode}
        {chartVisible}
        statsRegion={currentRegion}
        {monitorPaused}
        {failedCount}
        {loadingCount}
        {doneCount}
        {totalTracked}
        error={errorText}
        {openBusy}
        {canCloseMatch}
        lanShareActive={lanShareStatus?.running === true}
        onSort={handleSort}
        onMetric={(next) => {
          metric = next;
        }}
        onChartMode={(next) => {
          chartMode = next;
        }}
        onToggleChart={() => {
          chartVisible = !chartVisible;
        }}
        onHome={() => {
          view = 'home';
        }}
        onCloseMatch={closeManual}
        onOpen={openFile}
        onToggleMonitor={monitorCommand}
        onRetry={retryFailed}
        onSettings={() => openSettings()}
        onOpenLanShare={openLanShare}
        onRequestNetwork={requestNetwork}
        onDismissError={() => setError('')}
        onProfileError={(error) => setError(error, 'profileOpen')}
      />
    {:else}
      <div class="home">
        <header class="home-head">
          <h1 class="wordmark">{t(locale, 'app.name')}</h1>
          <div class="home-aside">
            <div class="home-status" data-testid="home-status">
              <span class="net-state" class:online={preferences.networkEnabled}>
                <span class="dot" aria-hidden="true"></span>
                {preferences.networkEnabled
                  ? t(locale, 'home.networkState', {
                      region: regionLabel(displayRegion, locale),
                    })
                  : t(locale, 'home.offline')}
              </span>
            </div>
            <button
              class="home-lan-btn metro-button metro-compact"
              class:metro-primary={lanShareStatus?.running === true}
              type="button"
              onclick={openLanShare}
              data-testid="home-lan-share"
            >
              <Icon name="qrcode" size={14} />
              <span>
                {lanShareStatus?.running
                  ? t(locale, 'lanShare.homeButtonActive')
                  : t(locale, 'lanShare.homeButton')}
              </span>
            </button>
            {#if updateView.phase === 'available' && updateView.version}
              <button
                class="update-notice metro-button metro-compact"
                type="button"
                onclick={openAbout}
                data-testid="home-update"
              >
                <span class="update-mark" aria-hidden="true"></span>
                <span
                  >{t(locale, 'update.homeAvailable', {
                    version: updateView.version ?? '',
                  })}</span
                >
              </button>
            {/if}
            {#if gameTextAutoProgress && gameTextAutoProgress.state === 'running'}
              <div class="home-progress">
                <ProgressBar
                  {locale}
                  label={t(locale, 'gameText.autoUpdating')}
                  progress={gameTextAutoProgress}
                  testid="home-game-text-progress"
                />
              </div>
            {/if}
          </div>
        </header>

        {#if errorText}
          <div class="home-error" role="alert">
            <span>{errorText}</span>
            <button
              type="button"
              class="metro-icon-button metro-compact"
              onclick={() => setError('')}
              aria-label={t(locale, 'app.closeNotice')}
            >×</button>
          </div>
        {/if}

        <div class="tile-grid">
          <div
            class="tile tile-monitor"
            class:live={liveRoster !== null}
            class:running={monitorMode === 'running'}
            class:paused={monitorMode === 'paused'}
            class:off={monitorMode === 'off'}
          >
            {#if liveRoster}
              <LiveTile
                {locale}
                {gameLocale}
                gameText={liveGameText}
                roster={liveRoster}
                lookups={liveLookups}
                catalog={liveCatalog}
                region={liveEffectiveRegion ??
                  effectiveRegionFor(liveRoster.client, liveFallbackRegion, liveRegion)}
                displayRegion={liveDisplayRegion}
                networkEnabled={preferences.networkEnabled}
                monitorState={monitorMode}
                monitorEnabled={preferences.monitorEnabled}
                {monitorPaused}
                onEnter={() => {
                  view = 'live';
                }}
                onToggleMonitor={monitorToggleAction}
                onDirectory={() => chooseDirectory(false)}
              />
            {:else}
              <button
                class="monitor-main"
                type="button"
                onclick={monitorTileAction}
                data-testid="tile-monitor"
              >
                <span class="monitor-title">{t(locale, 'home.monitor')}</span>
                <span class="monitor-glyph"
                  ><Icon name={monitorPaused ? 'pause' : 'monitor'} size={96} /></span
                >
                <span class="monitor-copy">
                  <span class="tile-state monitor-state" data-testid="tile-state"
                    >{monitorState}</span
                  >
                  {#if preferences.gameRoot}
                    <span
                      class="monitor-client"
                      data-testid="tile-client"
                      data-client={monitorClient}
                      aria-label={t(locale, 'home.detectedClient', {
                        client: clientLabel(monitorClient),
                      })}
                      >{clientLabel(monitorClient)}</span
                    >
                    {#if monitorRegionShown}
                      <span class="monitor-region" data-testid="tile-region"
                        >{regionLabel(monitorRegionShown, locale)}</span
                      >
                    {/if}
                    <span
                      class="monitor-path"
                      data-testid="tile-path"
                      title={preferences.gameRoot}
                      aria-hidden="true">{monitorPathDisplay}</span
                    >
                    <span class="sr-only" data-testid="tile-path-full"
                      >{preferences.gameRoot}</span
                    >
                  {:else}
                    <span class="monitor-prompt" data-testid="tile-prompt"
                      >{t(locale, 'home.monitorPrompt')}</span
                    >
                  {/if}
                </span>
              </button>
              <button
                class="tile-aux"
                type="button"
                onclick={() => chooseDirectory(false)}
                aria-label={t(locale, 'home.chooseDirectory')}
                title={t(locale, 'home.chooseDirectory')}
                data-testid="tile-directory"
              >
                <Icon name="folder" size={20} />
              </button>
            {/if}
          </div>

          <button
            class="tile tile-open"
            type="button"
            onclick={openFile}
            disabled={openBusy}
            data-testid="tile-open"
          >
            <span class="tile-icon"><Icon name="open" size={125} /></span>
            <span class="tile-label"
              >{openBusy
                ? t(locale, 'home.openBusy')
                : t(locale, 'home.openReplay')}</span
            >
          </button>

          <button
            class="tile tile-settings"
            type="button"
            onclick={() => openSettings()}
            data-testid="tile-settings"
          >
            <span class="tile-icon"><Icon name="settings" size={70} /></span>
            <span class="tile-label">{t(locale, 'home.settings')}</span>
          </button>

          <button
            class="tile tile-about"
            type="button"
            onclick={openAbout}
            data-testid="tile-about"
          >
            <span class="tile-icon"><Icon name="info" size={70} /></span>
            <span class="tile-label">{t(locale, 'home.about')}</span>
          </button>

          {#if manualRoster}
            <button
              class="tile tile-resume"
              type="button"
              onclick={() => {
                view = 'manual';
              }}
              data-testid="tile-resume"
            >
              <span class="resume-mark"><Icon name="resume" size={26} /></span>
              <span class="resume-copy">
                <span class="tile-label">{t(locale, 'home.resume')}</span>
                <span class="tile-state"
                  >{tPlural(
                    locale,
                    manualRoster.players.length,
                    'home.resumeMetaOne',
                    'home.resumeMeta',
                    {
                      map: gameMapLabel(
                        manualGameText,
                        manualRoster.mapName,
                        gameLocale,
                      ),
                      count: formatNumber(manualRoster.players.length, locale),
                    },
                  )}</span
                >
              </span>
            </button>
          {/if}
        </div>
      </div>
    {/if}
  </div>
</div>

{#if directoryDialog}
  <DirectoryDialog
    {locale}
    active={preferences.gameRoot}
    saved={preferences.savedGameRoots}
    start={directoryDialog.start}
    onCancel={closeDirectories}
    onApply={applyDirectories}
  />
{/if}

{#if settingsOpen}
  <SettingsFlyout
    {locale}
    {preferences}
    effectiveRegion={settingsEffectiveRegion}
    statsClient={settingsStatsClient}
    {detectedClient}
    monitoringClient={monitorClient}
    hasRoster={settingsHasRoster}
    {catalogInfos}
    {catalogBusy}
    {catalogErrors}
    {catalogNotices}
    {catalogProgress}
    onClose={closeSettings}
    onSelectClient={selectClient}
    onSelectRegion={selectRegion}
    onToggleAutoRegion={toggleAutoRegion}
    onPickDirectory={() => chooseDirectory(false)}
    onClearDirectory={clearDirectory}
    onToggleMonitor={toggleMonitorSetting}
    onRequestNetwork={requestNetwork}
    onDisableNetwork={disableNetwork}
    onStatsRetryCount={setStatsRetryCount}
    onToggleLanShare={toggleLanShare}
    onOpenLanShare={openLanShare}
    onToggleCatalogUpdates={toggleCatalogUpdates}
    onUpdateCatalog={(client) => void updateCatalog(client)}
    onToggleFade={toggleFadeByBattles}
    onTogglePreferGameShipNames={togglePreferGameShipNames}
    onOpenGameText={openGameTextManager}
    onStableBattles={setStableBattles}
    onSelectTheme={selectTheme}
    onSelectLanguage={selectLanguage}
    onSelectGameLanguage={selectGameLanguage}
    onSelectCloseBehavior={selectCloseBehavior}
  />
{/if}

{#if gameTextManagerOpen}
  <GameTextManager
    {locale}
    initialClient={monitorClient}
    autoUpdate={preferences.gameTextAutoUpdate}
    autoProgress={gameTextAutoProgress}
    onToggleAutoUpdate={toggleGameTextAutoUpdate}
    onChanged={reloadGameTextAfterChange}
    onClose={() => void closeGameTextManager()}
  />
{/if}

{#if gameTextPromptOpen && gameTextPromptTarget}
  <GameTextPromptDialog
    {locale}
    languageName={LANGUAGE_ENDONYMS[gameTextPromptTarget.language]}
    busy={gameTextPromptBusy}
    error={gameTextPromptError}
    progress={gameTextPromptProgress}
    onDownload={() => void downloadPromptGameText()}
    onLater={closeGameTextPrompt}
    onDontAsk={dismissGameTextPromptForever}
  />
{/if}

{#if pendingOpen}
  <RegionDialog
    {locale}
    client={pendingOpen.roster.client}
    selected={regionChoice}
    onSelect={(region) => {
      regionChoice = region;
    }}
    onCancel={cancelRegion}
    onConfirm={confirmRegion}
  />
{/if}

{#if aboutOpen}
  <AboutFlyout
    {locale}
    version={appVersion}
    {storeManaged}
    update={updateView}
    progress={updateProgress}
    autoCheckUpdates={preferences.autoCheckUpdates}
    onToggleAutoCheck={toggleAutoCheckUpdates}
    onCheckUpdate={() => void checkForUpdates()}
    onInstallUpdate={() => void installOfferedUpdate()}
    onOpenFeedback={openFeedback}
    onOpenAboutLink={openAboutLink}
    onClose={closeAbout}
  />
{/if}

{#if lanShareOpen}
  <LanShareFlyout
    {locale}
    {preferences}
    status={lanShareStatus}
    busy={lanShareBusy}
    error={lanShareError}
    onClose={closeLanShare}
    onToggleEnabled={toggleLanShare}
    onPortChange={setLanSharePort}
    onRotateToken={() => void rotateLanShareToken()}
    onRetry={() =>
      void syncLanShare(
        true,
        preferences.lanSharePort,
        preferences.lanShareToken,
      )}
  />
{/if}

{#if optInOpen}
  <OptInDialog
    {locale}
    region={displayRegion}
    busy={networkSaving}
    error={networkError}
    onCancel={cancelNetwork}
    onConfirm={confirmNetwork}
  />
{/if}

{#if closePrompt}
  <CloseDialog
    {locale}
    trayAvailable={closePrompt.trayAvailable}
    busy={closePromptBusy}
    error={closePromptError}
    onExit={(remember) => void chooseCloseAction('exit', remember)}
    onTray={(remember) => void chooseCloseAction('tray', remember)}
    onCancel={cancelClosePrompt}
  />
{/if}

<style>
  .app-shell {
    position: relative;
    display: flex;
    flex-direction: column;
    width: 100%;
    height: 100vh;
    overflow: hidden;
    background: var(--app-bg);
    color: var(--text);
  }

  .screen-layer {
    position: relative;
    z-index: 1;
    flex: 1;
    min-height: 0;
  }

  .boot {
    display: grid;
    place-items: center;
    height: 100%;
    color: var(--text-muted);
    font-size: 12px;
    letter-spacing: 0.12em;
  }

  .home {
    display: flex;
    flex-direction: column;
    height: 100%;
    padding: clamp(26px, 5.2vh, 44px) var(--inset) clamp(18px, 3.4vh, 32px);
    --inset: max(30px, 5.8vw);
    --cell: clamp(116px, 13.4vw, 172px);
    --gap: 10px;
  }

  .home-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 28px;
    flex: none;
  }

  .wordmark {
    margin: 0;
    color: var(--text);
    font-family: 'Segoe UI Light', 'Microsoft YaHei Light', 'Microsoft YaHei', sans-serif;
    font-size: clamp(42px, 5.2vw, 68px);
    font-weight: 300;
    letter-spacing: 0.09em;
    line-height: 1;
  }

  .home-aside {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 10px;
    flex: none;
    padding-top: 4px;
  }

  .home-progress {
    display: flex;
    width: min(220px, 36vw);
  }

  .home-status {
    display: flex;
    align-items: center;
    gap: 12px;
    color: var(--text-secondary);
    font-size: 11.5px;
  }

  .net-state {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .net-state .dot {
    width: 6px;
    height: 6px;
    background: var(--text-faint);
  }

  .net-state.online {
    color: var(--status-ok);
  }

  .net-state.online .dot {
    background: var(--status-ok);
  }

  .update-mark {
    width: 6px;
    height: 6px;
    flex: none;
    background: var(--info);
  }

  .home-error {
    display: flex;
    align-items: center;
    gap: 12px;
    flex: none;
    max-width: 680px;
    margin-top: 14px;
    padding: 6px 10px;
    border-left: 4px solid var(--error-border);
    background: var(--error-bg);
    color: var(--error-text);
    font-size: 11.5px;
  }

  .home-error span {
    flex: 1;
    min-width: 0;
  }

  .home-error .metro-icon-button {
    flex: none;
  }

  .tile-grid {
    display: grid;
    grid-template-columns: repeat(4, var(--cell));
    grid-template-rows: repeat(2, var(--cell));
    grid-auto-rows: 52px;
    gap: var(--gap);
    align-self: flex-start;
    margin-top: clamp(30px, 7.6vh, 70px);
  }

  .tile {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    justify-content: flex-end;
    min-width: 0;
    padding: 13px;
    border: 0;
    background: var(--tile);
    color: var(--tile-ink, #ffffff);
    text-align: left;
    cursor: pointer;
    --tile-ink: #ffffff;
    --tile-focus: #ffffff;
  }

  .tile:hover {
    background: var(--tile-hover);
  }

  .tile:active {
    background: var(--tile-press);
  }

  .tile:focus-visible {
    outline: 3px solid var(--tile-focus);
    outline-offset: -4px;
  }

  .tile:disabled {
    opacity: 0.6;
    cursor: wait;
  }

  .tile-icon {
    position: absolute;
    top: 0;
    right: 0;
    bottom: 40px;
    left: 0;
    display: grid;
    place-items: center;
    color: var(--tile-ink);
    pointer-events: none;
  }

  .tile-icon :global(svg) {
    width: clamp(48px, 6vw, 70px);
    height: auto;
  }

  .tile-open .tile-icon :global(svg) {
    width: clamp(64px, 6.4vw, 84px);
    height: auto;
  }

  .tile-label {
    position: relative;
    z-index: 1;
    overflow: hidden;
    max-width: 100%;
    color: var(--tile-ink);
    font-family: 'Segoe UI Light', 'Microsoft YaHei Light', 'Microsoft YaHei', sans-serif;
    font-size: 19px;
    font-weight: 300;
    letter-spacing: 0.04em;
    line-height: 1.15;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tile-state {
    position: relative;
    z-index: 1;
    overflow: hidden;
    max-width: 100%;
    margin-top: 3px;
    color: var(--tile-ink);
    font-size: 10px;
    letter-spacing: 0.02em;
    line-height: 1.25;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tile-open {
    grid-column: span 2;
    grid-row: span 1;
    --tile: #b83a24;
    --tile-hover: #c94a30;
    --tile-press: #9e301d;
    padding: 13px 16px;
  }

  .tile-open .tile-icon {
    bottom: 42px;
  }

  .tile-open .tile-label {
    font-size: clamp(18px, 2vw, 24px);
  }

  .tile-monitor {
    grid-column: span 2;
    grid-row: span 2;
    padding: 0;
    overflow: hidden;
    --tile: #00707e;
    --tile-hover: #008392;
    --tile-press: #005d69;
  }

  .tile-monitor.running {
    --tile: #008638;
    --tile-hover: #007a32;
    --tile-press: #00682a;
  }

  .tile-monitor.paused {
    --tile: #ffb900;
    --tile-hover: #f0ae00;
    --tile-press: #d99c00;
    --tile-ink: #1a1a1a;
    --tile-focus: #1a1a1a;
  }

  .tile-monitor.live {
    --tile: #1c2225;
    --tile-hover: #232b2f;
    --tile-press: #151a1d;
    --tile-ink: #ffffff;
    --tile-focus: #ffffff;
  }

  .monitor-main {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    justify-content: flex-start;
    width: 100%;
    min-height: 0;
    min-width: 0;
    padding: 18px 20px 17px;
    border: 0;
    background: transparent;
    color: var(--tile-ink);
    text-align: left;
    cursor: pointer;
  }

  .monitor-title {
    position: relative;
    z-index: 1;
    display: block;
    overflow: hidden;
    max-width: calc(100% - 42px);
    color: var(--tile-ink);
    font-family: 'Segoe UI Semibold', 'Microsoft YaHei UI', sans-serif;
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.12em;
    line-height: 1.2;
    text-overflow: ellipsis;
    text-transform: uppercase;
    white-space: nowrap;
  }

  .monitor-glyph {
    display: grid;
    flex: 1;
    place-items: center;
    width: 100%;
    min-height: 0;
    margin: 4px 0;
    color: var(--tile-ink);
    pointer-events: none;
  }

  .monitor-glyph :global(svg) {
    width: clamp(72px, 8vw, 108px);
    height: auto;
  }

  .monitor-copy {
    position: relative;
    z-index: 1;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    width: 100%;
    min-width: 0;
    color: var(--tile-ink);
  }

  .monitor-state {
    max-width: 100%;
    margin-top: 0;
    overflow: hidden;
    color: var(--tile-ink);
    font-family: 'Segoe UI Light', 'Microsoft YaHei Light', 'Microsoft YaHei', sans-serif;
    font-size: clamp(24px, 2.4vw, 32px);
    font-weight: 300;
    letter-spacing: 0.04em;
    line-height: 1.1;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .monitor-client {
    max-width: 100%;
    margin-top: 6px;
    overflow: hidden;
    color: var(--tile-ink);
    font-size: clamp(12px, 1.1vw, 14px);
    font-weight: 600;
    letter-spacing: 0.04em;
    line-height: 1.25;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .monitor-region {
    max-width: 100%;
    margin-top: 1px;
    overflow: hidden;
    color: var(--tile-ink);
    font-size: clamp(10.5px, 1vw, 12px);
    line-height: 1.25;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .monitor-path {
    display: block;
    width: 100%;
    margin-top: 5px;
    overflow: hidden;
    color: var(--tile-ink);
    font-family: 'Cascadia Mono', 'Consolas', monospace;
    font-size: clamp(9.5px, 0.85vw, 10.5px);
    line-height: 1.3;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .monitor-prompt {
    max-width: 100%;
    margin-top: 6px;
    color: var(--tile-ink);
    font-size: clamp(11px, 1vw, 12.5px);
    line-height: 1.35;
  }

  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    margin: -1px;
    padding: 0;
    overflow: hidden;
    border: 0;
    clip: rect(0, 0, 0, 0);
    white-space: nowrap;
  }

  .monitor-main:focus-visible {
    outline: 3px solid var(--tile-focus);
    outline-offset: -4px;
  }

  .tile-settings {
    --tile: #5a47a8;
    --tile-hover: #6955bb;
    --tile-press: #4c3b8f;
  }

  .tile-about {
    --tile: #256178;
    --tile-hover: #2d718a;
    --tile-press: #1e5265;
  }

  .tile-resume {
    grid-column: 1 / -1;
    flex-direction: row;
    align-items: center;
    justify-content: flex-start;
    gap: 13px;
    padding: 0 18px;
    --tile: #1d4fa3;
    --tile-hover: #245cba;
    --tile-press: #173f85;
  }

  .resume-mark {
    position: relative;
    z-index: 1;
    display: grid;
    place-items: center;
    flex: none;
    width: 30px;
    height: 30px;
    border: 1.5px solid rgba(255, 255, 255, 0.62);
    border-radius: 50%;
  }

  .resume-copy {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .tile-resume .tile-label {
    font-size: 16px;
    letter-spacing: 0.06em;
  }

  .tile-resume .tile-state {
    margin-top: 2px;
  }

  .tile-aux {
    position: absolute;
    top: 13px;
    right: 13px;
    z-index: 2;
    display: grid;
    place-items: center;
    flex: none;
    width: 28px;
    height: 28px;
    padding: 0;
    border: 1.5px solid var(--tile-ink);
    background: transparent;
    color: var(--tile-ink);
    cursor: pointer;
  }

  .tile-aux:hover {
    background: rgba(0, 0, 0, 0.18);
  }

  .tile-aux:focus-visible {
    outline: 2px solid var(--tile-focus);
    outline-offset: 2px;
  }

  .tile-aux :global(svg) {
    width: 20px;
    height: 20px;
  }

  @media (max-width: 1000px) {
    .home {
      padding: 26px var(--inset) 20px;
      --cell: clamp(112px, 14.4vw, 144px);
      --gap: 8px;
    }

    .monitor-main {
      padding: 14px 14px 12px;
    }

    .tile-aux {
      top: 10px;
      right: 10px;
      width: 24px;
      height: 24px;
    }

    .tile-aux :global(svg) {
      width: 16px;
      height: 16px;
    }

    .wordmark {
      font-size: 45px;
    }

    .tile-grid {
      margin-top: 34px;
    }

    .tile-open .tile-label {
      font-size: 20px;
    }

    .tile-label {
      font-size: 16px;
    }

    .tile-resume .tile-state {
      font-size: 9.5px;
    }
  }

  @media (max-width: 700px) {
    .home-head {
      flex-direction: column;
      gap: 14px;
    }

    .home-aside {
      align-items: flex-start;
    }

    .tile-grid {
      grid-template-columns: repeat(3, var(--cell));
    }

    .tile-monitor,
    .tile-open {
      grid-column: span 2;
    }

  }
</style>
