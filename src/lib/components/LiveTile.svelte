<script lang="ts">
  import { onMount } from 'svelte';
  import type { GameTextResponse, Region, Roster, ShipInfo } from '../api';
  import {
    clientLabel,
    formatNumber,
    formatRate,
    regionLabel,
  } from '../format';
  import { gameMapLabel, gameModeLabel } from '../game-text';
  import { t, type Locale } from '../i18n';
  import {
    nicePercentDomain,
    percentAxisTicks,
    type PlotPoint,
  } from '../chart';
  import { liveChartData } from '../live-tile';
  import { splitTeams } from '../match';
  import type { Lookup } from '../stats';
  import Icon from './Icon.svelte';

  let {
    locale,
    gameLocale,
    gameText,
    roster,
    lookups,
    catalog,
    region,
    displayRegion,
    networkEnabled,
    monitorState,
    monitorEnabled,
    monitorPaused,
    onEnter,
    onToggleMonitor,
    onDirectory,
  }: {
    locale: Locale;
    gameLocale: Locale;
    gameText: GameTextResponse;
    roster: Roster;
    lookups: Record<string, Lookup>;
    catalog: Record<string, ShipInfo>;
    region: Region;
    displayRegion: Region | null;
    networkEnabled: boolean;
    monitorState: 'running' | 'paused' | 'off';
    monitorEnabled: boolean;
    monitorPaused: boolean;
    onEnter: () => void;
    onToggleMonitor: () => void;
    onDirectory: () => void;
  } = $props();

  const ROTATION_MS = 6000;

  const split = $derived(splitTeams(roster));
  const chart = $derived(
    liveChartData(roster, lookups, catalog, region, networkEnabled),
  );
  const map = $derived(gameMapLabel(gameText, roster.mapName, gameLocale));
  const mode = $derived(gameModeLabel(gameText, roster.matchGroup, gameLocale));
  const running = $derived(monitorState === 'running');
  const allyLabel = $derived(t(locale, 'match.teamAlly'));
  const enemyLabel = $derived(t(locale, 'match.teamEnemy'));
  const allyMean = $derived(formatRate(chart.allyMetrics.meanWinRate, locale));
  const enemyMean = $derived(formatRate(chart.enemyMetrics.meanWinRate, locale));
  const chartAria = $derived(
    `${t(locale, 'home.liveChart')}: ${allyLabel} ${allyMean}, ${enemyLabel} ${enemyMean}`,
  );
  const lineDomain = $derived(
    nicePercentDomain([
      ...chart.allies.map((point) => point.y),
      ...chart.enemies.map((point) => point.y),
    ]),
  );
  const lineTicks = $derived(percentAxisTicks(lineDomain));
  const mainLabel = $derived(
    chart.ready
      ? `${t(locale, 'home.liveOpen', { map })} · ${chartAria}`
      : t(locale, 'home.liveOpen', { map }),
  );
  const toggleLabel = $derived(
    !monitorEnabled
      ? t(locale, 'match.monitorAuto')
      : monitorPaused
        ? t(locale, 'match.monitorResume')
        : t(locale, 'match.monitorPause'),
  );
  const toggleIcon = $derived(
    monitorEnabled && !monitorPaused ? 'pause' : 'play',
  );

  let page = $state<'overview' | 'chart'>('overview');
  let hovered = $state(false);
  let focused = $state(false);
  let reduced = $state(false);

  const battleKey = $derived(
    [
      roster.client,
      roster.dateTime ?? '',
      roster.mapName ?? '',
      roster.playerName ?? '',
      roster.players.length,
      region,
    ].join('|'),
  );
  const showChart = $derived(chart.ready && page === 'chart');
  const rotationPaused = $derived(
    hovered || focused || reduced || !chart.ready,
  );
  const teams = $derived([
    {
      tone: 'ally' as const,
      points: chart.allies,
      metrics: chart.allyMetrics,
      total: chart.allyTotal,
      label: allyLabel,
      mean: allyMean,
    },
    {
      tone: 'enemy' as const,
      points: chart.enemies,
      metrics: chart.enemyMetrics,
      total: chart.enemyTotal,
      label: enemyLabel,
      mean: enemyMean,
    },
  ]);

  // A new battle, a grown roster, a region switch or a reset returns to the
  // overview. The chart page is never shown while the stats are still pending.
  $effect(() => {
    void battleKey;
    page = 'overview';
  });

  $effect(() => {
    if (!chart.ready) {
      page = 'overview';
    }
  });

  $effect(() => {
    if (rotationPaused) {
      return;
    }
    const timer = window.setInterval(() => {
      page = page === 'overview' ? 'chart' : 'overview';
    }, ROTATION_MS);
    return () => window.clearInterval(timer);
  });

  onMount(() => {
    if (
      typeof window === 'undefined' ||
      typeof window.matchMedia !== 'function'
    ) {
      return;
    }
    const query = window.matchMedia('(prefers-reduced-motion: reduce)');
    const update = () => {
      reduced = query.matches;
    };
    update();
    query.addEventListener?.('change', update);
    return () => {
      query.removeEventListener?.('change', update);
    };
  });

  function onFocusOut(event: FocusEvent) {
    const current = event.currentTarget as HTMLElement | null;
    const next = event.relatedTarget;
    if (!current || !(next instanceof Node) || !current.contains(next)) {
      focused = false;
    }
  }

  const PLOT_LEFT = 4;
  const PLOT_RIGHT = 96;
  const PLOT_TOP = 5;
  const PLOT_BOTTOM = 95;

  function xPosition(value: number): number {
    const ratio = Math.max(0, Math.min(1, value));
    return PLOT_LEFT + ratio * (PLOT_RIGHT - PLOT_LEFT);
  }

  function yPosition(
    value: number,
    domain: readonly [number, number],
  ): number {
    const span = domain[1] - domain[0];
    const ratio = span > 0 ? (value - domain[0]) / span : 0.5;
    return (
      PLOT_BOTTOM - Math.max(0, Math.min(1, ratio)) * (PLOT_BOTTOM - PLOT_TOP)
    );
  }

  function linePoints(
    points: PlotPoint[],
    domain: readonly [number, number],
  ): string {
    return points
      .map(
        (point) =>
          `${xPosition(point.x).toFixed(2)},${yPosition(point.y, domain).toFixed(2)}`,
      )
      .join(' ');
  }
</script>

<div
  class="live-tile"
  role="group"
  aria-label={t(locale, 'home.monitor')}
  data-testid="tile-live"
  data-page={showChart ? 'chart' : 'overview'}
  data-ready={chart.ready}
  data-monitor={monitorState}
  onmouseenter={() => (hovered = true)}
  onmouseleave={() => (hovered = false)}
  onfocusin={() => (focused = true)}
  onfocusout={onFocusOut}
>
  <span
    class="live-strip"
    class:paused={!running}
    data-testid="tile-live-strip"
    data-strip={running ? 'running' : 'paused'}
    aria-hidden="true"
  ></span>

  <button
    class="monitor-main live-main"
    type="button"
    onclick={onEnter}
    aria-label={mainLabel}
    data-testid="tile-monitor"
  >
    <span class="live-pages" class:shifted={showChart}>
      <span
        class="live-page live-overview"
        data-testid="tile-live-page-overview"
        aria-hidden={showChart}
      >
        <span class="live-kicker">{t(locale, 'home.liveMatch')}</span>
        <span class="live-map" data-testid="tile-live-map" title={map}
          >{map}</span
        >
        <span class="live-mode" data-testid="tile-live-mode">{mode}</span>
        <span class="live-teams" data-testid="tile-live-teams"
          >{allyLabel} {formatNumber(split.allies.length, locale)} ·
          {enemyLabel} {formatNumber(split.enemies.length, locale)}</span
        >
        <span class="live-foot">
          <span
            class="live-client"
            data-testid="tile-live-client"
            data-client={roster.client}>{clientLabel(roster.client)}</span
          >
          {#if roster.client === 'wargaming' && displayRegion}
            <span class="live-region" data-testid="tile-live-region"
              >{regionLabel(displayRegion, locale)}</span
            >
          {/if}
        </span>
      </span>

      {#if chart.ready}
        <span
          class="live-page live-chart"
          data-testid="tile-live-page-chart"
          aria-hidden={!showChart}
        >
          <span class="live-kicker">{t(locale, 'home.liveChart')}</span>
          <span class="live-line-frame" role="img" aria-label={chartAria}>
            <svg
              class="live-line-plot"
              data-testid="tile-live-chart"
              viewBox="0 0 100 100"
              preserveAspectRatio="none"
              aria-hidden="true"
            >
              {#each lineTicks as tick (tick)}
                <line
                  class="live-grid"
                  x1={PLOT_LEFT}
                  y1={yPosition(tick, lineDomain)}
                  x2={PLOT_RIGHT}
                  y2={yPosition(tick, lineDomain)}
                  vector-effect="non-scaling-stroke"
                />
              {/each}
              {#each teams as team (team.tone)}
                {#if team.points.length > 0}
                  <polyline
                    class="live-line {team.tone}-line"
                    points={linePoints(team.points, lineDomain)}
                    vector-effect="non-scaling-stroke"
                  />
                {/if}
              {/each}
              {#each teams as team (team.tone)}
                {#each team.points as point (point.row.key)}
                  <circle
                    class="live-point {team.tone}-point"
                    cx={xPosition(point.x)}
                    cy={yPosition(point.y, lineDomain)}
                    r="1.45"
                  />
                {/each}
              {/each}
            </svg>
          </span>
          <span class="live-means" data-testid="tile-live-means">
            {#each teams as team (team.tone)}
              <span
                class="mini-team"
                class:ally={team.tone === 'ally'}
                class:enemy={team.tone === 'enemy'}
              >
                <span class="mini-name">{team.label}</span>
                <b class="mini-rate">{team.mean}</b>
                <span class="mini-sample"
                  >{t(locale, 'home.liveSample', {
                    usable: formatNumber(team.metrics.sample, locale),
                    total: formatNumber(team.total, locale),
                  })}</span
                >
              </span>
            {/each}
          </span>
        </span>
      {/if}
    </span>
  </button>

  <span class="live-actions">
    <button
      class="tile-aux live-aux"
      type="button"
      onclick={onToggleMonitor}
      aria-label={toggleLabel}
      title={toggleLabel}
      data-testid="tile-monitor-toggle"
    >
      <Icon name={toggleIcon} size={18} />
    </button>
    <button
      class="tile-aux live-aux"
      type="button"
      onclick={onDirectory}
      aria-label={t(locale, 'home.chooseDirectory')}
      title={t(locale, 'home.chooseDirectory')}
      data-testid="tile-directory"
    >
      <Icon name="folder" size={18} />
    </button>
  </span>
</div>

<style>
  .live-tile {
    position: absolute;
    inset: 0;
    display: block;
    min-width: 0;
    color: #ffffff;
    --live-ink: #ffffff;
    --live-muted: #d5dde0;
    --live-running: #5edabb;
    --live-ally: #5edabb;
    --live-enemy-bar: #f25755;
    --live-enemy-text: #ffaaa8;
  }

  .live-strip {
    position: absolute;
    top: 0;
    right: 0;
    left: 0;
    z-index: 3;
    display: block;
    height: 5px;
    background: var(--live-running);
  }

  .live-strip.paused {
    background: #ffb900;
  }

  .live-main {
    position: absolute;
    inset: 0;
    display: block;
    width: 100%;
    height: 100%;
    padding: 0;
    overflow: hidden;
    border: 0;
    background: transparent;
    color: var(--live-ink);
    text-align: left;
    cursor: pointer;
  }

  .live-main:focus-visible {
    outline: 3px solid #ffffff;
    outline-offset: -4px;
  }

  .live-pages {
    position: absolute;
    inset: 0;
    display: block;
    height: 100%;
    transform: translateY(0);
    transition: transform 420ms cubic-bezier(0.1, 0.9, 0.2, 1);
    will-change: transform;
  }

  .live-pages.shifted {
    transform: translateY(-100%);
  }

  .live-page {
    display: flex;
    flex-direction: column;
    align-items: stretch;
    width: 100%;
    height: 100%;
    min-height: 0;
    padding: 48px 20px 16px;
    overflow: hidden;
  }

  .live-kicker {
    position: relative;
    z-index: 1;
    display: block;
    max-width: calc(100% - 70px);
    overflow: hidden;
    color: var(--live-muted);
    font-family: 'Segoe UI Semibold', 'Microsoft YaHei UI', sans-serif;
    font-size: 10.5px;
    font-weight: 600;
    letter-spacing: 0.12em;
    line-height: 1.2;
    text-overflow: ellipsis;
    text-transform: uppercase;
    white-space: nowrap;
  }

  .live-overview .live-map {
    display: -webkit-box;
    margin-top: 5px;
    overflow: hidden;
    color: #ffffff;
    font-family: 'Segoe UI Light', 'Microsoft YaHei Light', 'Microsoft YaHei', sans-serif;
    font-size: clamp(22px, 2.2vw, 30px);
    font-weight: 300;
    letter-spacing: 0.03em;
    line-height: 1.12;
    word-break: break-word;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  .live-mode {
    display: block;
    margin-top: 8px;
    overflow: hidden;
    color: var(--live-muted);
    font-size: clamp(11px, 0.95vw, 13px);
    letter-spacing: 0.03em;
    line-height: 1.3;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .live-teams {
    display: block;
    margin-top: 2px;
    overflow: hidden;
    color: #ffffff;
    font-size: clamp(12px, 1.05vw, 14px);
    font-weight: 600;
    line-height: 1.3;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .live-foot {
    display: flex;
    flex-direction: column;
    gap: 1px;
    margin-top: auto;
    min-width: 0;
  }

  .live-client,
  .live-region {
    display: block;
    overflow: hidden;
    padding-top: 2px;
    color: #ffffff;
    font-size: clamp(10.5px, 0.9vw, 12px);
    line-height: 1.3;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .live-region {
    color: var(--live-muted);
  }

  .live-chart .live-kicker {
    max-width: calc(100% - 70px);
  }

  .live-line-frame {
    position: relative;
    display: block;
    flex: 1;
    min-height: 0;
    width: 100%;
    margin-top: 4px;
  }

  .live-line-plot {
    display: block;
    width: 100%;
    height: 100%;
    overflow: visible;
  }

  .live-grid {
    stroke: rgba(255, 255, 255, 0.16);
    stroke-width: 1;
    stroke-dasharray: 2 3;
  }

  .live-line {
    fill: none;
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .live-line.ally-line {
    stroke: var(--live-ally);
  }

  .live-line.enemy-line {
    stroke: var(--live-enemy-bar);
  }

  .live-point {
    stroke: #1c2225;
    stroke-width: 1;
  }

  .live-point.ally-point {
    fill: var(--live-ally);
  }

  .live-point.enemy-point {
    fill: var(--live-enemy-bar);
  }

  .live-means {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    justify-content: space-between;
    gap: 3px 10px;
    flex: none;
    min-width: 0;
    padding-top: 5px;
  }

  .mini-team {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 2px 4px;
    min-width: 0;
    line-height: 1.2;
  }

  .mini-name {
    color: var(--live-ally);
    font-size: clamp(9.5px, 0.82vw, 11px);
    font-weight: 600;
    letter-spacing: 0.02em;
    white-space: nowrap;
  }

  .mini-team.enemy .mini-name {
    color: var(--live-enemy-text);
  }

  .mini-rate {
    color: #ffffff;
    font-size: clamp(11px, 0.95vw, 13px);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .mini-sample {
    color: var(--live-muted);
    font-size: clamp(8.5px, 0.72vw, 10px);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .live-actions {
    position: absolute;
    top: 13px;
    right: 13px;
    z-index: 4;
    display: flex;
    gap: 6px;
  }

  .live-aux {
    position: static;
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    padding: 0;
    border: 1.5px solid rgba(255, 255, 255, 0.86);
    background: rgba(0, 0, 0, 0.22);
    color: #ffffff;
    cursor: pointer;
  }

  .live-aux:hover {
    background: rgba(0, 0, 0, 0.44);
  }

  .tile-aux:focus-visible {
    outline: 2px solid #ffffff;
    outline-offset: 2px;
  }

  .live-aux :global(svg) {
    width: 16px;
    height: 16px;
  }

  @media (max-width: 1000px) {
    .live-page {
      padding: 42px 14px 12px;
    }

    .live-kicker {
      max-width: calc(100% - 58px);
      font-size: 9.5px;
    }

    .live-chart .live-kicker {
      max-width: calc(100% - 58px);
    }

    .live-actions {
      top: 10px;
      right: 10px;
      gap: 4px;
    }

    .live-aux {
      width: 24px;
      height: 24px;
    }

    .live-aux :global(svg) {
      width: 14px;
      height: 14px;
    }

    .live-means {
      gap: 3px 7px;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .live-pages {
      transition: none;
    }
  }
</style>
