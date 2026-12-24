<script lang="ts">
  import { innerHeight, innerWidth } from 'svelte/reactivity/window';
  import { openPlayerProfile } from '../api';
  import type {
    GameTextResponse,
    Preferences,
    ProfileSite,
    Region,
    Roster,
    ShipInfo,
  } from '../api';
  import {
    formatNumber,
    formatRate,
    regionLabel,
    timeLabel,
  } from '../format';
  import {
    gameMapLabel,
    gameModeLabel,
    gameShipLabel,
    gameSortText,
  } from '../game-text';
  import {
    buildRows,
    metricRate,
    rowStatus,
    sortRows,
    statusNote,
    usableRows,
    type Lookup,
    type MetricSet,
    type Row,
    type SortKey,
    type SortState,
  } from '../stats';
  import { splitTeams } from '../match';
  import { pointAnchor, profileAccountId, type AnchorRect } from '../profile';
  import type { ChartMode } from '../chart';
  import { t, tPlural, type Locale } from '../i18n';
  import Chart from './Chart.svelte';
  import Icon from './Icon.svelte';
  import PlayerDetail from './PlayerDetail.svelte';
  import PlayerMenu from './PlayerMenu.svelte';
  import TeamTable from './TeamTable.svelte';

  let {
    locale,
    gameLocale,
    gameText,
    roster,
    preferences,
    lookups,
    catalog,
    sort,
    metric,
    chartMode,
    chartVisible,
    statsRegion,
    monitorPaused,
    failedCount,
    loadingCount,
    doneCount,
    totalTracked,
    error,
    openBusy,
    canCloseMatch,
    lanShareActive,
    onSort,
    onMetric,
    onChartMode,
    onToggleChart,
    onHome,
    onCloseMatch,
    onOpen,
    onToggleMonitor,
    onRetry,
    onSettings,
    onOpenLanShare,
    onRequestNetwork,
    onDismissError,
    onProfileError,
  }: {
    locale: Locale;
    gameLocale: Locale;
    gameText: GameTextResponse;
    roster: Roster;
    preferences: Preferences;
    lookups: Record<string, Lookup>;
    catalog: Record<string, ShipInfo>;
    sort: SortState;
    metric: MetricSet;
    chartMode: ChartMode;
    chartVisible: boolean;
    statsRegion: Region;
    monitorPaused: boolean;
    failedCount: number;
    loadingCount: number;
    doneCount: number;
    totalTracked: number;
    error: string;
    openBusy: boolean;
    canCloseMatch: boolean;
    lanShareActive: boolean;
    onSort: (key: SortKey) => void;
    onMetric: (metric: MetricSet) => void;
    onChartMode: (mode: ChartMode) => void;
    onToggleChart: () => void;
    onHome: () => void;
    onCloseMatch: () => void;
    onOpen: () => void;
    onToggleMonitor: () => void;
    onRetry: () => void;
    onSettings: () => void;
    onOpenLanShare: () => void;
    onRequestNetwork: () => void;
    onDismissError: () => void;
    onProfileError: (error: unknown) => void;
  } = $props();

  const split = $derived(splitTeams(roster));
  const context = $derived({
    client: roster.client,
    region: statsRegion,
    roster,
    lookups,
    catalog,
  });
  const allyRows = $derived(buildRows(split.allies, context));
  const enemyRows = $derived(buildRows(split.enemies, context));
  const unknownRows = $derived(buildRows(split.unknown, context));
  // The rail has no headers of its own, so it only follows the default
  // humans-first, ship-class/tier rule and keeps its roster order under explicit table sorts.
  const unknownSorted = $derived(
    sort.key === 'default'
      ? sortRows(
          unknownRows,
          sort,
          metric,
          gameLocale,
          gameSortText(gameText),
        )
      : unknownRows,
  );

  const hasChartData = $derived(
    usableRows(allyRows, metric).length + usableRows(enemyRows, metric).length > 0,
  );
  const monitorOn = $derived(preferences.monitorEnabled && !monitorPaused);
  const online = $derived(preferences.networkEnabled);
  const HOVER_DELAY = 320;
  const FOOTER_HEIGHT = 58;

  type RowTeam = 'ally' | 'enemy' | 'unknown';

  interface RowRef {
    team: RowTeam;
    key: string;
    anchor: AnchorRect;
  }

  let hoverRef = $state<RowRef | null>(null);
  let menuRef = $state<RowRef | null>(null);
  let hoverTimer: ReturnType<typeof setTimeout> | undefined;
  let hoverElement: HTMLElement | null = null;
  let menuTrigger: HTMLElement | null = null;

  const teamRows = $derived<{ team: RowTeam; row: Row }[]>([
    ...allyRows.map((row) => ({ team: 'ally' as const, row })),
    ...enemyRows.map((row) => ({ team: 'enemy' as const, row })),
    ...unknownRows.map((row) => ({ team: 'unknown' as const, row })),
  ]);

  function findRow(ref: RowRef): Row | null {
    return (
      teamRows.find((entry) => entry.team === ref.team && entry.row.key === ref.key)
        ?.row ?? null
    );
  }

  const hoverRow = $derived(hoverRef ? findRow(hoverRef) : null);
  const menuRow = $derived(menuRef ? findRow(menuRef) : null);

  function rowAnchor(element: HTMLElement): AnchorRect {
    const rect = element.getBoundingClientRect();
    return {
      top: rect.top,
      left: rect.left,
      right: rect.right,
      bottom: rect.bottom,
    };
  }

  function cancelHoverTimer() {
    if (hoverTimer !== undefined) {
      window.clearTimeout(hoverTimer);
      hoverTimer = undefined;
    }
  }

  function hideHover() {
    cancelHoverTimer();
    hoverElement = null;
    hoverRef = null;
  }

  function scheduleHover(team: RowTeam, key: string, element: HTMLElement) {
    if (menuRef) {
      return;
    }
    cancelHoverTimer();
    hoverTimer = window.setTimeout(() => {
      hoverTimer = undefined;
      if (menuRef || !element.isConnected) {
        return;
      }
      hoverElement = element;
      hoverRef = { team, key, anchor: rowAnchor(element) };
    }, HOVER_DELAY);
  }

  function showHoverNow(team: RowTeam, key: string, element: HTMLElement) {
    if (menuRef) {
      return;
    }
    cancelHoverTimer();
    hoverElement = element;
    hoverRef = { team, key, anchor: rowAnchor(element) };
  }

  function openMenu(
    team: RowTeam,
    key: string,
    element: HTMLElement,
    point: { x: number; y: number } | null,
  ) {
    hideHover();
    menuTrigger = element;
    menuRef = {
      team,
      key,
      anchor: point === null ? rowAnchor(element) : pointAnchor(point.x, point.y),
    };
  }

  function closeMenu(restoreFocus: boolean) {
    menuRef = null;
    const target = menuTrigger;
    menuTrigger = null;
    if (restoreFocus && target?.isConnected) {
      target.focus();
    }
  }

  async function activateSite(site: ProfileSite) {
    const ref = menuRef;
    const row = ref ? findRow(ref) : null;
    const target = menuTrigger;
    closeMenu(false);
    if (!ref || !row) {
      return;
    }
    const accountId = profileAccountId(row);
    if (accountId === null) {
      return;
    }
    try {
      await openPlayerProfile(
        roster.client,
        statsRegion,
        site,
        accountId,
        row.player.name,
      );
    } catch (error) {
      onProfileError(error);
    }
    if (target?.isConnected) {
      target.focus();
    }
  }

  function toneOf(team: RowTeam): 'ally' | 'enemy' | 'unknown' {
    return team;
  }

  const battleKey = $derived(
    [roster.client, roster.dateTime ?? '', roster.mapName ?? '', roster.playerName ?? ''].join(
      '|',
    ),
  );

  // A different battle or region invalidates an open menu immediately. A live
  // roster that grows keeps both the battle and the row keys.
  $effect(() => {
    void battleKey;
    hideHover();
    closeMenu(false);
  });

  $effect(() => {
    void statsRegion;
    closeMenu(false);
  });

  // A row can disappear without a new battle, for example when a live roster
  // is rewritten. Invisible state must never keep blocking the interactions.
  $effect(() => {
    if (hoverRef !== null && hoverRow === null) {
      hoverRef = null;
    }
    if (menuRef !== null && menuRow === null) {
      closeMenu(false);
    }
  });

  // A live sort or a window resize can move the row while its detail is open.
  $effect(() => {
    const element = hoverElement;
    const ref = hoverRef;
    void teamRows;
    if (!element || !ref || !element.isConnected) {
      return;
    }
    void innerWidth.current;
    void innerHeight.current;
    const anchor = rowAnchor(element);
    if (
      anchor.top !== ref.anchor.top ||
      anchor.left !== ref.anchor.left ||
      anchor.bottom !== ref.anchor.bottom
    ) {
      hoverRef = { ...ref, anchor };
    }
  });

  $effect(() => {
    return () => {
      cancelHoverTimer();
    };
  });

  $effect(() => {
    if (!menuRef) {
      return;
    }
    function onPointerDown(event: PointerEvent) {
      const target = event.target;
      if (target instanceof Element && target.closest('[data-testid="player-menu"]')) {
        return;
      }
      closeMenu(false);
    }
    function onScroll() {
      closeMenu(false);
    }
    function onKeydown(event: KeyboardEvent) {
      if (event.key === 'Escape') {
        closeMenu(true);
      }
    }
    document.addEventListener('pointerdown', onPointerDown, true);
    window.addEventListener('scroll', onScroll, true);
    window.addEventListener('keydown', onKeydown);
    return () => {
      document.removeEventListener('pointerdown', onPointerDown, true);
      window.removeEventListener('scroll', onScroll, true);
      window.removeEventListener('keydown', onKeydown);
    };
  });
  const lineMode = $derived(chartMode === 'lineDesc' || chartMode === 'lineAsc');
  const showLineChart = $derived(
    online && chartVisible && hasChartData && lineMode,
  );
  const showStripChart = $derived(
    online && chartVisible && hasChartData && !lineMode,
  );
  const monitorLabel = $derived(
    !preferences.monitorEnabled
      ? t(locale, 'match.cmdMonitor')
      : monitorPaused
        ? t(locale, 'match.cmdMonitorResume')
        : t(locale, 'match.cmdMonitorPause'),
  );
  const monitorTitle = $derived(
    !preferences.monitorEnabled
      ? t(locale, 'match.monitorAuto')
      : monitorPaused
        ? t(locale, 'match.monitorResume')
        : t(locale, 'match.monitorPause'),
  );

  function unknownDetail(row: Row): string {
    if (!preferences.networkEnabled) {
      return '';
    }
    const status = rowStatus(row, preferences.networkEnabled);
    if (status === 'ok') {
      return formatRate(metricRate(row, metric), locale);
    }
    return statusNote(status, locale);
  }

  function unknownShip(row: Row): string {
    return (
      gameShipLabel(gameText, row.ship, row.player.shipId, gameLocale) ??
      row.player.shipId ??
      t(locale, 'match.unknownShip')
    );
  }
</script>

{#snippet allyTable()}
  <TeamTable
    {locale}
    {gameLocale}
    {gameText}
    title={t(locale, 'match.teamAlly')}
    tone="ally"
    {preferences}
    rows={allyRows}
    {sort}
    {metric}
    networkEnabled={preferences.networkEnabled}
    {onSort}
    onRowEnter={(key, element) => scheduleHover('ally', key, element)}
    onRowLeave={() => hideHover()}
    onRowFocus={(key, element) => showHoverNow('ally', key, element)}
    onRowContext={(key, element, point) => openMenu('ally', key, element, point)}
  />
{/snippet}

{#snippet enemyTable()}
  <TeamTable
    {locale}
    {gameLocale}
    {gameText}
    title={t(locale, 'match.teamEnemy')}
    tone="enemy"
    {preferences}
    rows={enemyRows}
    {sort}
    {metric}
    networkEnabled={preferences.networkEnabled}
    {onSort}
    onRowEnter={(key, element) => scheduleHover('enemy', key, element)}
    onRowLeave={() => hideHover()}
    onRowFocus={(key, element) => showHoverNow('enemy', key, element)}
    onRowContext={(key, element, point) => openMenu('enemy', key, element, point)}
  />
{/snippet}

<div class="match">
  <div class="match-top">
    <header class="match-head">
      <button
        class="circle-back metro-circle-back"
        type="button"
        onclick={onHome}
        aria-label={t(locale, 'match.back')}
        title={t(locale, 'match.backTitle')}
        data-testid="match-back"
      >
        <Icon name="back" size={19} />
      </button>
      <div class="title-block">
        <h1 data-testid="map-title"
          >{gameMapLabel(gameText, roster.mapName, gameLocale)}</h1
        >
        <div class="match-meta" data-testid="match-meta">
          <span>{gameModeLabel(gameText, roster.matchGroup, gameLocale)}</span>
          {#if timeLabel(roster.dateTime)}<span class="sep">·</span><span>{timeLabel(roster.dateTime)}</span>{/if}
          <span class="sep">·</span><span
            >{tPlural(
              locale,
              roster.players.length,
              'match.playersOne',
              'match.players',
              {
                count: formatNumber(roster.players.length, locale),
              },
            )}</span
          >
          <span class="sep">·</span><span>{regionLabel(statsRegion, locale)}</span>
        </div>
      </div>
      {#if online && loadingCount > 0 && totalTracked > 0}
        <span class="progress" data-testid="match-progress">
          {t(locale, 'match.progress', {
            done: formatNumber(doneCount, locale),
            total: formatNumber(totalTracked, locale),
          })}
        </span>
      {/if}
    </header>

    {#if error}
      <div class="error-band" role="alert">
        <span>{error}</span>
        <button
          type="button"
          class="dismiss metro-icon-button metro-compact"
          onclick={onDismissError}
          aria-label={t(locale, 'app.closeNotice')}
        >×</button>
      </div>
    {/if}

    {#if !online}
      <div class="offline-bar" data-testid="offline-bar">
        <span class="offline-title">{t(locale, 'match.offline')}</span>
        <button
          type="button"
          class="text-action metro-button metro-primary"
          onclick={onRequestNetwork}
          data-testid="offline-network"
        >
          {t(locale, 'match.enableNetwork')}
        </button>
      </div>
    {:else}
      <div class="chart-bar">
        <div
          class="pivot"
          role="group"
          aria-label={t(locale, 'match.metricAria')}
        >
          <button
            type="button"
            class="metro-choice metro-compact"
            class:active={metric === 'account'}
            aria-pressed={metric === 'account'}
            onclick={() => onMetric('account')}
            title={t(locale, 'match.metricAccountTitle')}
            data-testid="pivot-account"
          >
            {t(locale, 'match.metricAccount')}
          </button>
          <button
            type="button"
            class="metro-choice metro-compact"
            class:active={metric === 'ship'}
            aria-pressed={metric === 'ship'}
            onclick={() => onMetric('ship')}
            title={t(locale, 'match.metricShipTitle')}
            data-testid="pivot-ship"
          >
            {t(locale, 'match.metricShip')}
          </button>
        </div>
        {#if chartVisible && hasChartData}
          <label class="mode-field">
            <select
              class="metro-select metro-compact"
              value={chartMode}
              onchange={(event) => onChartMode((event.currentTarget as HTMLSelectElement).value as ChartMode)}
              aria-label={t(locale, 'match.chartModeAria')}
              data-testid="chart-mode"
            >
              <option value="lineDesc">{t(locale, 'chart.modeLineDesc')}</option>
              <option value="lineAsc">{t(locale, 'chart.modeLineAsc')}</option>
              <option value="barsClassTier"
                >{t(locale, 'chart.modeBarsClassTier')}</option
              >
              <option value="barsTierClass"
                >{t(locale, 'chart.modeBarsTierClass')}</option
              >
              <option value="barsClass">{t(locale, 'chart.modeBarsClass')}</option>
              <option value="barsTier">{t(locale, 'chart.modeBarsTier')}</option>
              <option value="kde">{t(locale, 'chart.modeKde')}</option>
            </select>
          </label>
        {/if}
      </div>
    {/if}

    {#if online && chartVisible && !hasChartData}
      <div class="chart-empty" data-testid="chart-empty">
        <span class="empty-chart-title">
          {loadingCount > 0
            ? t(locale, 'match.chartLoading')
            : t(locale, 'match.chartEmpty')}
        </span>
        {#if loadingCount === 0 && failedCount > 0}
          <button
            type="button"
            class="text-action metro-button"
            onclick={onRetry}
            title={t(locale, 'match.retryTitle')}
            aria-label={t(locale, 'match.retryTitle')}
            >{t(locale, 'match.retryFailed')}</button
          >
        {/if}
      </div>
    {/if}

    {#if showLineChart}
      <div class="line-layout" data-testid="line-layout">
        {@render allyTable()}
        <div class="chart-center" data-testid="chart">
          <Chart
            {locale}
            {gameLocale}
            {gameText}
            mode={chartMode}
            {metric}
            allies={allyRows}
            enemies={enemyRows}
          />
        </div>
        {@render enemyTable()}
      </div>
    {:else}
      {#if showStripChart}
        <div class="chart-strip" data-testid="chart">
          <Chart
            {locale}
            {gameLocale}
            {gameText}
            mode={chartMode}
            {metric}
            allies={allyRows}
            enemies={enemyRows}
          />
        </div>
      {/if}
      <div class="teams" class:offline-teams={!online}>
        {@render allyTable()}
        {@render enemyTable()}
      </div>
    {/if}

    {#if unknownSorted.length > 0}
      <div
        class="unknown-rail"
        data-testid="unknown-rail"
        aria-label={t(locale, 'match.unknownTeamAria')}
      >
        <span class="unknown-label"
          >{t(locale, 'match.unknownTeam', {
            count: formatNumber(unknownSorted.length, locale),
          })}</span
        >
        <div class="unknown-scroll" data-testid="unknown-scroll">
          {#each unknownSorted as row (row.key)}
            <button
              type="button"
              class="unknown-item"
              data-testid="unknown-item"
              onclick={(event) =>
                openMenu('unknown', row.key, event.currentTarget, null)}
              onmouseenter={(event) =>
                scheduleHover('unknown', row.key, event.currentTarget)}
              onmouseleave={() => hideHover()}
              onfocus={(event) =>
                showHoverNow('unknown', row.key, event.currentTarget)}
              onblur={() => hideHover()}
              oncontextmenu={(event) => {
                event.preventDefault();
                openMenu(
                  'unknown',
                  row.key,
                  event.currentTarget,
                  event.clientX === 0 && event.clientY === 0
                    ? null
                    : { x: event.clientX, y: event.clientY },
                );
              }}
              onkeydown={(event) => {
                if (
                  event.key === 'ContextMenu' ||
                  (event.shiftKey && event.key === 'F10')
                ) {
                  event.preventDefault();
                  openMenu('unknown', row.key, event.currentTarget, null);
                }
              }}
            >
              <span class="unknown-name">{row.player.name}</span>
              <span class="unknown-ship">{unknownShip(row)}</span>
              {#if online}
                <span class="unknown-stat">{unknownDetail(row)}</span>
              {/if}
            </button>
          {/each}
        </div>
      </div>
    {/if}
  </div>

  <nav class="appbar" aria-label={t(locale, 'match.commandsAria')}>
    <button class="app-cmd" type="button" onclick={onOpen} disabled={openBusy} data-testid="cmd-open">
      <span class="cmd-circle"><Icon name="open" size={18} /></span>
      <span class="cmd-label"
        >{openBusy ? t(locale, 'match.reading') : t(locale, 'match.openReplay')}</span
      >
    </button>
    <button
      class="app-cmd"
      class:active={monitorOn}
      type="button"
      onclick={onToggleMonitor}
      title={monitorTitle}
      data-testid="cmd-monitor"
    >
      <span class="cmd-circle"><Icon name={monitorPaused ? 'play' : 'monitor'} size={18} /></span>
      <span class="cmd-label" title={monitorLabel}>{monitorLabel}</span>
    </button>
    {#if online}
      <button
        class="app-cmd"
        class:active={!chartVisible}
        type="button"
        onclick={onToggleChart}
        title={chartVisible
          ? t(locale, 'match.chartHide')
          : t(locale, 'match.chartShow')}
        data-testid="cmd-chart"
      >
        <span class="cmd-circle"><Icon name={chartVisible ? 'chart' : 'chart-off'} size={18} /></span>
      <span class="cmd-label"
          >{chartVisible
            ? t(locale, 'match.cmdChartHide')
            : t(locale, 'match.cmdChartShow')}</span
        >
      </button>
    {/if}
    <button class="app-cmd" type="button" onclick={onSettings} data-testid="cmd-settings">
      <span class="cmd-circle"><Icon name="settings" size={18} /></span>
      <span class="cmd-label">{t(locale, 'match.settings')}</span>
    </button>
    <button
      class="app-cmd"
      class:active={lanShareActive}
      type="button"
      onclick={onOpenLanShare}
      title={t(locale, 'lanShare.matchCmdTitle')}
      data-testid="cmd-lan-share"
    >
      <span class="cmd-circle"><Icon name="qrcode" size={18} /></span>
      <span class="cmd-label">{t(locale, 'lanShare.matchCmd')}</span>
    </button>
    {#if failedCount > 0}
      <button
        class="app-cmd"
        type="button"
        onclick={onRetry}
        title={t(locale, 'match.retryTitle')}
        aria-label={t(locale, 'match.retryTitle')}
        data-testid="cmd-retry"
      >
        <span class="cmd-circle"><Icon name="retry" size={18} /></span>
        <span class="cmd-label">{t(locale, 'match.retry')}</span>
      </button>
    {/if}
    {#if canCloseMatch}
      <button
        class="app-cmd close-cmd"
        type="button"
        onclick={onCloseMatch}
        title={t(locale, 'match.closeMatchTitle')}
        data-testid="cmd-close-match"
      >
        <span class="cmd-circle"><Icon name="close" size={18} /></span>
        <span class="cmd-label">{t(locale, 'match.closeMatch')}</span>
      </button>
    {/if}
  </nav>

  {#if hoverRow && hoverRef}
    <PlayerDetail
      {locale}
      {gameLocale}
      {gameText}
      row={hoverRow}
      {preferences}
      anchor={hoverRef.anchor}
      footer={FOOTER_HEIGHT}
      networkEnabled={preferences.networkEnabled}
      tone={toneOf(hoverRef.team)}
    />
  {/if}

  {#if menuRow && menuRef}
    <PlayerMenu
      {locale}
      {gameLocale}
      {gameText}
      row={menuRow}
      client={roster.client}
      region={statsRegion}
      anchor={menuRef.anchor}
      footer={FOOTER_HEIGHT}
      onClose={closeMenu}
      onSite={activateSite}
    />
  {/if}
</div>

<style>
  .match {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }

  .match-top {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
    padding: 16px 30px 10px;
  }

  .match-head {
    display: flex;
    align-items: center;
    gap: 14px;
    flex: none;
    min-height: 58px;
    margin-bottom: 4px;
  }

  .match-head .circle-back {
    width: 38px;
    height: 38px;
  }

  .title-block {
    min-width: 0;
  }

  .title-block h1 {
    margin: 0;
    padding-bottom: 3px;
    overflow: hidden;
    color: var(--text);
    font-family: 'Segoe UI Light', 'Microsoft YaHei Light', 'Microsoft YaHei', sans-serif;
    font-size: 32px;
    font-weight: 300;
    letter-spacing: 0.05em;
    line-height: 1.32;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .match-meta {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: 1px;
    overflow: hidden;
    color: var(--text-muted);
    font-size: 10.5px;
    white-space: nowrap;
  }

  .match-meta .sep {
    color: var(--text-faint);
  }

  .progress {
    margin-left: auto;
    flex: none;
    color: var(--text-muted);
    font-size: 10px;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .error-band {
    display: flex;
    align-items: center;
    gap: 12px;
    flex: none;
    margin: 0 0 4px;
    padding: 5px 10px;
    border-left: 4px solid var(--error-border);
    background: var(--error-bg);
    color: var(--error-text);
    font-size: 11.5px;
  }

  .error-band span {
    flex: 1;
    min-width: 0;
  }

  .error-band .dismiss {
    flex: none;
  }

  .chart-bar {
    display: flex;
    align-items: center;
    gap: 14px;
    flex: none;
    height: 28px;
    margin: 2px 0 3px;
  }

  .pivot {
    display: flex;
    flex: none;
    gap: 2px;
  }

  .mode-field {
    display: flex;
    align-items: center;
    gap: 7px;
    flex: none;
    min-width: 0;
  }

  .mode-field select.metro-select {
    max-width: 360px;
  }

  .chart-strip {
    flex: none;
    height: 172px;
    margin-bottom: 8px;
  }

  .line-layout {
    --chart-col: clamp(250px, 21.5vw, 300px);
    display: grid;
    grid-template-columns: minmax(0, 1fr) var(--chart-col) minmax(0, 1fr);
    gap: 10px;
    flex: 1;
    min-height: 0;
    padding-bottom: 10px;
  }

  .chart-center {
    display: flex;
    min-width: 0;
    min-height: 0;
  }

  .chart-empty {
    display: flex;
    align-items: center;
    gap: 14px;
    flex: none;
    min-height: 58px;
    margin-bottom: 8px;
    padding: 0 14px;
    border-left: 4px solid var(--info);
    background: var(--surface-sunken);
  }

  .empty-chart-title {
    flex: none;
    color: var(--text);
    font-size: 13px;
  }

  .offline-bar {
    display: flex;
    align-items: center;
    gap: 14px;
    flex: none;
    min-height: 58px;
    margin-bottom: 8px;
    padding: 0 14px;
    border-left: 4px solid var(--info);
    background: var(--surface-sunken);
  }

  .offline-title {
    color: var(--text);
    font-size: 13px;
  }

  .text-action {
    flex: none;
    margin-left: auto;
  }

  .teams {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    gap: 10px;
    flex: 1;
    min-height: 0;
  }

  .unknown-rail {
    display: flex;
    align-items: center;
    gap: 10px;
    flex: none;
    min-height: 24px;
    margin-top: 6px;
    padding: 2px 0;
    border-top: 1px solid var(--border-subtle);
    color: var(--text-muted);
    font-size: 10px;
  }

  .unknown-label {
    flex: none;
    color: var(--warn-text);
    white-space: nowrap;
  }

  .unknown-scroll {
    display: flex;
    min-width: 0;
    overflow-x: auto;
    scrollbar-width: thin;
    white-space: nowrap;
  }

  .unknown-item {
    display: inline-flex;
    align-items: baseline;
    gap: 5px;
    padding: 0 9px;
    border: 0;
    border-right: 1px solid var(--border-subtle);
    background: transparent;
    color: inherit;
    font: inherit;
    cursor: default;
  }

  .unknown-item:hover {
    background: var(--row-hover);
  }

  .unknown-item:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -2px;
  }

  .unknown-name {
    color: var(--text);
  }

  .unknown-ship {
    color: var(--text-muted);
  }

  .unknown-stat {
    color: var(--warn-text);
    font-variant-numeric: tabular-nums;
  }

  .appbar {
    display: flex;
    align-items: center;
    gap: 4px;
    flex: none;
    height: 58px;
    padding: 0 26px;
    background: var(--surface-raised);
    border-top: 1px solid var(--border-subtle);
  }

  .app-cmd {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 3px;
    width: 84px;
    padding: 3px 6px;
    border: 0;
    background: transparent;
    color: var(--text-secondary);
    font: inherit;
    cursor: pointer;
  }

  .cmd-circle {
    display: grid;
    place-items: center;
    width: 30px;
    height: 30px;
    border: 1.5px solid var(--border-strong);
    border-radius: 50%;
    color: var(--text);
  }

  .cmd-label {
    color: var(--text-muted);
    font-size: 10px;
    letter-spacing: 0.03em;
    white-space: nowrap;
  }

  .app-cmd:hover .cmd-circle {
    border-color: var(--text);
    background: var(--surface-hover);
  }

  .app-cmd:active .cmd-circle {
    background: var(--surface-active);
  }

  .app-cmd.active .cmd-circle {
    border-color: var(--selected-border);
    background: var(--selected-bg);
    color: var(--selected-text);
  }

  .app-cmd:focus-visible {
    outline: none;
  }

  .app-cmd:focus-visible .cmd-circle {
    outline: 2px solid var(--focus-ring);
    outline-offset: 3px;
  }

  .app-cmd:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .close-cmd {
    width: auto;
    min-width: 84px;
    padding-left: 9px;
    padding-right: 9px;
    margin-left: auto;
  }

  @media (max-width: 1000px) {
    .match-top {
      padding: 10px 16px 6px;
    }

    .match-head {
      min-height: 48px;
      gap: 10px;
    }

    .title-block h1 {
      font-size: 24px;
    }

    .match-meta {
      font-size: 9.5px;
    }

    .chart-strip {
      height: 136px;
      margin-bottom: 6px;
    }

    .line-layout {
      --chart-col: clamp(180px, 20vw, 205px);
      gap: 7px;
      padding-bottom: 6px;
    }

    .chart-bar {
      gap: 9px;
    }

    .mode-field select.metro-select {
      max-width: 320px;
    }

    .teams {
      gap: 7px;
    }

    .appbar {
      height: 58px;
      padding: 0 14px;
    }

    .app-cmd {
      width: 78px;
    }

    .chart-empty {
      margin-bottom: 6px;
      padding: 0 10px;
    }

    .offline-bar {
      margin-bottom: 6px;
      padding: 0 10px;
    }
  }
</style>
