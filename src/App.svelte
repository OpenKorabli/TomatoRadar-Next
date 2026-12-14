<script lang="ts">
  import { onMount, tick } from 'svelte';
  import {
    DEFAULT_PREFERENCES,
    checkUpdate,
    errorMessage,
    inspectGameDirectory,
    installUpdate,
    loadPreferences,
    normalizeNetworkPreference,
    openReplay,
    pickDirectory,
    pickReplayFile,
    playerStats,
    pollLive,
    savePreferences,
    type CatalogInfo,
    type CatalogNotice,
    type Client,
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
    mapTitle,
    regionLabel,
    truncatePath,
  } from './lib/format';
  import {
    normalizeLanguagePreference,
    resolveLanguage,
    t,
    tPlural,
  } from './lib/i18n';
  import { localizeError, type ErrorCategory } from './lib/errors';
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
    DEFAULT_SHIP_STABLE,
    normalizeAutoCheckPreference,
    normalizeCatalogUpdatesPreference,
    normalizeRegionSelectedPreference,
    normalizeStableBattles,
  } from './lib/preferences';
  import {
    StatsScheduler,
    type ScheduledTask,
  } from './lib/stats-scheduler';
  import type { Lookup, MetricSet, SortKey, SortState } from './lib/stats';
  import { applicationVersion, setWindowTitle } from './lib/desktop';
  import {
    INITIAL_UPDATE_VIEW,
    canCheckUpdate,
    canInstallUpdate,
    normalizeUpdateCheck,
    type UpdateView,
  } from './lib/update';
  import AboutFlyout from './lib/components/AboutFlyout.svelte';
  import Icon from './lib/components/Icon.svelte';
  import LiveTile from './lib/components/LiveTile.svelte';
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
  let liveStatsRegion = $state<Region | null>(null);
  // The manual session owns the replay the user opened. Polls and live region
  // detection never overwrite it.
  let manualRoster = $state<Roster | null>(null);
  let manualLookups = $state<Record<string, Lookup>>({});
  let manualSort = $state<SortState>({ key: 'default', direction: 'desc' });
  let manualCatalog = $state<Record<string, ShipInfo>>({});
  let manualCatalogClient = $state<Client | null>(null);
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
  let aboutOpen = $state(false);
  let optInOpen = $state(false);
  let appVersion = $state<string | null>(null);
  let networkSaving = $state(false);
  let catalogInfos = $state<Partial<Record<Client, CatalogInfo>>>({});
  let catalogBusy = $state<Partial<Record<Client, boolean>>>({});
  let catalogErrors = $state<Partial<Record<Client, string>>>({});
  let catalogNotices = $state<Partial<Record<Client, CatalogNotice>>>({});
  let systemLanguages = $state<string[]>([]);
  let errorState = $state<{ error: unknown; fallback: ErrorCategory } | null>(null);
  let networkErrorState = $state<{
    error: unknown;
    fallback: ErrorCategory;
  } | null>(null);
  let updateView = $state<UpdateView>({ ...INITIAL_UPDATE_VIEW });

  let errorTimer: number | undefined;
  let monitorEpoch = $state(0);
  let directoryRequest = 0;
  let pollBusy = false;
  let catalogRequest: Partial<Record<Client, number>> = {};
  let updateCheckInFlight = false;
  let updateInstallInFlight = false;
  let autoUpdateCheckStarted = false;
  let settingsReturnFocus: HTMLElement | null = null;
  let aboutReturnFocus: HTMLElement | null = null;

  const locale = $derived(resolveLanguage(preferences.language, systemLanguages));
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

  async function chooseDirectory(enableMonitor: boolean) {
    try {
      const path = await pickDirectory(locale);
      if (!path) {
        return;
      }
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
      void chooseDirectory(true);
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
    if (updateCheckInFlight || updateInstallInFlight) {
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
    try {
      await installUpdate(version);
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
      updateInstallInFlight = false;
    }
  }

  function toggleAutoCheckUpdates() {
    preferences.autoCheckUpdates = !preferences.autoCheckUpdates;
    void persist();
  }

  function handleSort(key: SortKey) {
    const kind = view === 'manual' ? 'manual' : 'live';
    const current = kind === 'manual' ? manualSort : liveSort;
    let next: SortState;
    if (current.key === key) {
      next = {
        key,
        direction: current.direction === 'asc' ? 'desc' : 'asc',
      };
    } else {
      next = {
        key,
        direction: key === 'player' || key === 'ship' ? 'asc' : 'desc',
      };
    }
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
    try {
      const previous =
        catalogInfos[client] ??
        (await catalogInfo(client).catch(() => undefined));
      if ((catalogRequest[client] ?? 0) !== request) {
        return;
      }
      const info = await refreshCatalog(client);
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
      }
    }
  }

  function onKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape') {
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
  ) {
    if (pollBusy) {
      return;
    }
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
      void runPoll(root, client, autoRegion, epoch);
    }, 2000);
    void runPoll(root, client, autoRegion, epoch);
    return () => window.clearInterval(timer);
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
      try {
        const loaded = await loadPreferences();
        preferences = {
          ...loaded,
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
        };
      } catch (error) {
        setError(error, 'loadSettings');
        // A failed preference read must not grant network access. The backend
        // already returns offline defaults for a corrupt file.
        preferences = {
          ...preferences,
          networkEnabled: false,
          catalogUpdates: false,
          regionSelected: false,
        };
      }
      if (!autoUpdateCheckStarted && preferences.autoCheckUpdates) {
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
    })();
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
            {#if updateView.phase === 'available' && updateView.version}
              <button
                class="update-notice"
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
          </div>
        </header>

        {#if errorText}
          <div class="home-error" role="alert">
            <span>{errorText}</span>
            <button
              type="button"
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
                onDirectory={() => void chooseDirectory(false)}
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
                onclick={() => void chooseDirectory(false)}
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
                      map: mapTitle(manualRoster.mapName, locale),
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
    onClose={closeSettings}
    onSelectClient={selectClient}
    onSelectRegion={selectRegion}
    onToggleAutoRegion={toggleAutoRegion}
    onPickDirectory={() => void chooseDirectory(false)}
    onClearDirectory={clearDirectory}
    onToggleMonitor={toggleMonitorSetting}
    onRequestNetwork={requestNetwork}
    onDisableNetwork={disableNetwork}
    onToggleCatalogUpdates={toggleCatalogUpdates}
    onUpdateCatalog={(client) => void updateCatalog(client)}
    onToggleFade={toggleFadeByBattles}
    onStableBattles={setStableBattles}
    onSelectTheme={selectTheme}
    onSelectLanguage={selectLanguage}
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
    update={updateView}
    autoCheckUpdates={preferences.autoCheckUpdates}
    onToggleAutoCheck={toggleAutoCheckUpdates}
    onCheckUpdate={() => void checkForUpdates()}
    onInstallUpdate={() => void installOfferedUpdate()}
    onClose={closeAbout}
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

  .update-notice {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    min-height: 26px;
    padding: 0 10px;
    border: 0;
    border-left: 4px solid var(--info);
    background: var(--selected-bg);
    color: var(--selected-text);
    font: inherit;
    font-size: 11px;
    letter-spacing: 0.03em;
    cursor: pointer;
  }

  .update-notice:hover {
    background: var(--selected-bg-hover);
  }

  .update-notice:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 2px;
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
    font-size: 11px;
  }

  .home-error span {
    flex: 1;
    min-width: 0;
  }

  .home-error button {
    flex: none;
    width: 20px;
    height: 20px;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--error-text);
    font-size: 15px;
    line-height: 1;
    cursor: pointer;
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
