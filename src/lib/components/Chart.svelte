<script lang="ts">
  import {
    barPlot,
    kdePlot,
    linearTicks,
    linePlot,
    percentTicks,
    nicePercentDomain,
    percentAxisTicks,
    type BarOrder,
    type ChartMode,
    type LineDirection,
  } from '../chart';
  import { formatPercent, formatRate, tierNumeral } from '../format';
  import { t, type Locale } from '../i18n';
  import {
    gameClassLabel,
    gamePlayerLabel,
    gameShipLabel,
  } from '../game-text';
  import type { GameTextResponse } from '../api';
  import type { MetricSet, Row } from '../stats';

  let {
    locale,
    gameLocale,
    gameText,
    mode,
    metric,
    allies,
    enemies,
  }: {
    locale: Locale;
    gameLocale: Locale;
    gameText: GameTextResponse;
    mode: ChartMode;
    metric: MetricSet;
    allies: Row[];
    enemies: Row[];
  } = $props();

  let width = $state(0);
  let height = $state(0);
  let focused = $state<{
    x: number;
    y: number;
    row: Row;
    value: number;
    tone: 'ally' | 'enemy';
  } | null>(null);

  const allyColor = '#5edabb';
  const enemyColor = '#f25755';

  const barOrder = $derived<BarOrder>(
    mode === 'barsTierClass'
      ? 'tierClass'
      : mode === 'barsClass'
        ? 'class'
        : mode === 'barsTier'
          ? 'tier'
          : 'classTier',
  );
  const direction = $derived<LineDirection>(mode === 'lineAsc' ? 'asc' : 'desc');

  const plot = $derived.by(() => {
    if (mode === 'kde') {
      return { kind: 'kde' as const, data: kdePlot(allies, enemies, metric) };
    }
    if (mode.startsWith('bars')) {
      return {
        kind: 'bars' as const,
        allies: barPlot(allies, metric, barOrder, gameLocale, locale, (className) =>
          gameClassLabel(gameText, gameLocale, className),
        ),
        enemies: barPlot(enemies, metric, barOrder, gameLocale, locale, (className) =>
          gameClassLabel(gameText, gameLocale, className),
        ),
      };
    }
    return {
      kind: 'line' as const,
      allies: linePlot(allies, metric, direction),
      enemies: linePlot(enemies, metric, direction),
    };
  });

  const box = $derived.by(() => {
    const narrow = width > 0 && width < 230;
    const left = narrow ? 31 : 38;
    const right = narrow ? 8 : 14;
    const top = 31;
    const bottom = 22;
    return {
      left,
      top,
      innerWidth: Math.max(1, width - left - right),
      innerHeight: Math.max(1, height - top - bottom),
    };
  });

  const barTicks = $derived(percentTicks());

  /**
   * Lines share one padded percentage domain so small differences stay
   * readable without implying a 0-100 baseline. Bars keep an absolute 0-100
   * scale because their length encodes the value directly.
   */
  const lineDomain = $derived.by((): [number, number] => {
    if (plot.kind !== 'line') {
      return [0, 100];
    }
    const values = [...plot.allies, ...plot.enemies].map((point) => point.y);
    return nicePercentDomain(values);
  });

  const lineTicks = $derived(percentAxisTicks(lineDomain));

  function yPosition(value: number, max: number): number {
    return box.top + box.innerHeight * (1 - value / max);
  }

  function lineY(value: number): number {
    const [low, high] = lineDomain;
    return yPosition(value - low, high - low);
  }

  function linePoints(
    points: { x: number; y: number }[],
  ): string {
    return points
      .map(
        (point) =>
          `${(box.left + point.x * box.innerWidth).toFixed(1)},${lineY(point.y).toFixed(1)}`,
      )
      .join(' ');
  }

  function barX(index: number, slots: number): number {
    const step = box.innerWidth / Math.max(1, slots);
    return box.left + step * (index + 0.5);
  }

  function barWidth(slots: number): number {
    const step = box.innerWidth / Math.max(1, slots);
    return Math.max(2, Math.min(10, step * 0.28));
  }

  function kdeX(value: number, low: number, high: number): number {
    const span = high - low || 1;
    return box.left + ((value - low) / span) * box.innerWidth;
  }

  function kdeY(value: number, max: number): number {
    return yPosition(value, max || 1);
  }

  function showPoint(
    event: Event,
    row: Row,
    value: number,
    x: number,
    y: number,
    tone: 'ally' | 'enemy',
  ) {
    const target = event.currentTarget as Element;
    focused = {
      x,
      y,
      row,
      value,
      tone,
    };
    target.setAttribute('aria-expanded', 'true');
  }

  function hidePoint(event: Event) {
    (event.currentTarget as Element).removeAttribute('aria-expanded');
    focused = null;
  }

  function tooltipStyle(): string {
    if (!focused) {
      return '';
    }
    const below = focused.y < 86;
    const top = below
      ? Math.min(height - 46, focused.y + 16)
      : Math.max(44, focused.y - 12);
    return `top:${top}px;`;
  }

  function tooltipBelow(): boolean {
    return focused !== null && focused.y < 86;
  }

  function teamName(tone: 'ally' | 'enemy'): string {
    return t(locale, tone === 'ally' ? 'match.teamAlly' : 'match.teamEnemy');
  }

  function pointDetail(row: Row): string {
    const name = gameShipLabel(gameText, row.ship, row.player.shipId, gameLocale);
    if (!row.ship || name === null) {
      return row.player.shipId ?? t(locale, 'chart.unknownShip');
    }
    const numeral = tierNumeral(row.ship.tier);
    return numeral === null ? name : `${numeral} ${name}`;
  }
</script>

<div class="chart" bind:clientWidth={width} bind:clientHeight={height}>
  <div class="chart-head">
    <div class="legend">
      <span class="legend-item ally"
        ><span class="swatch" aria-hidden="true"></span
        >{t(locale, 'chart.legendAlly')}</span
      >
      <span class="legend-item enemy"
        ><span class="swatch" aria-hidden="true"></span
        >{t(locale, 'chart.legendEnemy')}</span
      >
    </div>
  </div>

  {#if width > 0 && height > 0}
    <svg
      class="plot"
      width={width}
      height={height}
      viewBox="0 0 {width} {height}"
      role="group"
      aria-label={plot.kind === 'line'
        ? t(locale, 'chart.ariaLine')
        : t(locale, 'chart.ariaBars')}
      data-testid="chart-svg"
      data-orientation={plot.kind === 'line' ? 'portrait' : 'horizontal'}
    >
      {#if plot.kind === 'kde'}
        {#each linearTicks(plot.data.domain, 4) as tick (tick)}
          <line
            x1={kdeX(tick, plot.data.domain[0], plot.data.domain[1])}
            x2={kdeX(tick, plot.data.domain[0], plot.data.domain[1])}
            y1={box.top}
            y2={box.top + box.innerHeight}
            class="grid"
          />
          <text
            x={kdeX(tick, plot.data.domain[0], plot.data.domain[1])}
            y={height - 5}
            class="tick"
            text-anchor="middle">{formatPercent(tick, locale)}</text
          >
        {/each}
        <line
          x1={box.left}
          x2={box.left + box.innerWidth}
          y1={box.top + box.innerHeight}
          y2={box.top + box.innerHeight}
          class="baseline"
        />
        {#if plot.data.allies.length > 1}
          <polyline
            class="curve"
            stroke={allyColor}
            points={plot.data.allies
              .map(
                (point) =>
                  `${kdeX(point.x, plot.data.domain[0], plot.data.domain[1]).toFixed(1)},${kdeY(point.y, plot.data.maxY).toFixed(1)}`,
              )
              .join(' ')}
          />
        {/if}
        {#if plot.data.enemies.length > 1}
          <polyline
            class="curve"
            stroke={enemyColor}
            points={plot.data.enemies
              .map(
                (point) =>
                  `${kdeX(point.x, plot.data.domain[0], plot.data.domain[1]).toFixed(1)},${kdeY(point.y, plot.data.maxY).toFixed(1)}`,
              )
              .join(' ')}
          />
        {/if}
      {:else if plot.kind === 'bars'}
        {@const slots = Math.max(plot.allies.slots, plot.enemies.slots, 1)}
        {#each barTicks as tick (tick)}
          <line
            x1={box.left}
            x2={box.left + box.innerWidth}
            y1={yPosition(tick, 100)}
            y2={yPosition(tick, 100)}
            class="grid"
          />
          <text x={box.left - 7} y={yPosition(tick, 100) + 3} class="tick" text-anchor="end"
            >{formatPercent(tick, locale)}</text
          >
        {/each}
        {#each plot.allies.groups as group, index (group.key)}
          {#if index % 2 === 1}
            <rect
              class="band"
              x={box.left + (box.innerWidth / slots) * group.start}
              y={box.top}
              width={(box.innerWidth / slots) * (group.end - group.start + 1)}
              height={box.innerHeight}
            />
          {/if}
        {/each}
        <line
          x1={box.left}
          x2={box.left + box.innerWidth}
          y1={box.top + box.innerHeight}
          y2={box.top + box.innerHeight}
          class="baseline"
        />
        {#each plot.allies.points as point, index (point.row.key)}
          <rect
            class="bar ally"
            x={barX(index, slots) - barWidth(slots) * 1.08}
            y={yPosition(point.y, 100)}
            width={barWidth(slots)}
            height={box.top + box.innerHeight - yPosition(point.y, 100)}
            fill={allyColor}
          />
        {/each}
        {#each plot.enemies.points as point, index (point.row.key)}
          <rect
            class="bar enemy"
            x={barX(index, slots) + barWidth(slots) * 0.08}
            y={yPosition(point.y, 100)}
            width={barWidth(slots)}
            height={box.top + box.innerHeight - yPosition(point.y, 100)}
            fill={enemyColor}
          />
        {/each}
      {:else}
        {#each lineTicks as tick (tick)}
          <line
            x1={box.left}
            x2={box.left + box.innerWidth}
            y1={lineY(tick)}
            y2={lineY(tick)}
            class={tick === lineDomain[0] ? 'baseline' : 'grid'}
          />
          <text x={box.left - 7} y={lineY(tick) + 3} class="tick" text-anchor="end"
            >{formatPercent(tick, locale)}</text
          >
        {/each}
        {#if plot.allies.length > 1}
          <polyline class="curve" stroke={allyColor} points={linePoints(plot.allies)} />
        {/if}
        {#if plot.enemies.length > 1}
          <polyline class="curve" stroke={enemyColor} points={linePoints(plot.enemies)} />
        {/if}
        {#each plot.allies as point (point.row.key)}
          <circle
            class="point ally"
            cx={box.left + point.x * box.innerWidth}
            cy={lineY(point.y)}
            r="4"
            fill={allyColor}
            data-team="ally"
            data-value={point.y}
            data-name={point.row.player.name}
            tabindex="0"
            role="button"
            aria-label={t(locale, 'chart.pointLabel', {
              team: teamName('ally'),
              name: point.row.player.name,
              value: formatRate(point.y, locale),
            })}
            onmouseenter={(event) =>
              showPoint(event, point.row, point.y, box.left + point.x * box.innerWidth, lineY(point.y), 'ally')}
            onmouseleave={hidePoint}
            onfocus={(event) =>
              showPoint(event, point.row, point.y, box.left + point.x * box.innerWidth, lineY(point.y), 'ally')}
            onblur={hidePoint}
          />
        {/each}
        {#each plot.enemies as point (point.row.key)}
          <circle
            class="point enemy"
            cx={box.left + point.x * box.innerWidth}
            cy={lineY(point.y)}
            r="4"
            fill={enemyColor}
            data-team="enemy"
            data-value={point.y}
            data-name={point.row.player.name}
            tabindex="0"
            role="button"
            aria-label={t(locale, 'chart.pointLabel', {
              team: teamName('enemy'),
              name: point.row.player.name,
              value: formatRate(point.y, locale),
            })}
            onmouseenter={(event) =>
              showPoint(event, point.row, point.y, box.left + point.x * box.innerWidth, lineY(point.y), 'enemy')}
            onmouseleave={hidePoint}
            onfocus={(event) =>
              showPoint(event, point.row, point.y, box.left + point.x * box.innerWidth, lineY(point.y), 'enemy')}
            onblur={hidePoint}
          />
        {/each}
        <text
          x={box.left + box.innerWidth / 2}
          y={height - 4}
          class="axis-title"
          text-anchor="middle">{t(locale, 'chart.axisRank')}</text
        >
      {/if}
    </svg>
  {/if}

  {#if focused}
    {@const focusedTeam = teamName(focused.tone)}
    <div
      class="tip"
      class:ally={focused.tone === 'ally'}
      class:enemy={focused.tone === 'enemy'}
      class:below={tooltipBelow()}
      style={tooltipStyle()}
      role="status"
      data-testid="chart-tip"
    >
      <span class="tip-title"
        >{t(locale, 'chart.tipTitle', {
          team: focusedTeam,
          name: gamePlayerLabel(gameText, focused.row.player.name, focused.row.bot),
        })}</span
      >
      <span class="tip-detail">{pointDetail(focused.row)}</span>
      <span class="tip-value">{formatRate(focused.value, locale)}</span>
    </div>
  {/if}
</div>

<style>
  .chart {
    position: relative;
    width: 100%;
    height: 100%;
    min-height: 0;
  }

  .chart-head {
    position: absolute;
    top: 0;
    right: 0;
    left: 0;
    z-index: 2;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    height: 22px;
    padding: 0 2px;
  }

  .legend {
    display: flex;
    align-items: center;
    gap: 16px;
    min-width: 0;
    font-size: 11px;
    color: var(--text-secondary);
    letter-spacing: 0.03em;
  }

  .legend-item {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    white-space: nowrap;
  }

  .swatch {
    width: 16px;
    height: 4px;
    background: currentColor;
  }

  .legend-item.ally {
    color: var(--ally-text);
  }

  .legend-item.enemy {
    color: var(--enemy-text);
  }

  .legend-item.ally .swatch {
    background: var(--team-ally);
  }

  .legend-item.enemy .swatch {
    background: var(--team-enemy);
  }

  .plot {
    display: block;
  }

  .grid {
    stroke: var(--grid-line);
    stroke-width: 1;
  }

  .baseline {
    stroke: var(--baseline);
    stroke-width: 1;
  }

  .tick {
    fill: var(--text-muted);
    font-family: 'Segoe UI', 'Microsoft YaHei UI', sans-serif;
    font-size: 9.5px;
    font-variant-numeric: tabular-nums;
  }

  .axis-title {
    fill: var(--text-muted);
    font-family: 'Segoe UI', 'Microsoft YaHei UI', sans-serif;
    font-size: 9px;
    letter-spacing: 0.12em;
  }

  .curve {
    fill: none;
    stroke-width: 2.2;
    stroke-linejoin: round;
    stroke-linecap: round;
  }

  .band {
    fill: var(--text);
    fill-opacity: 0.035;
  }

  .point {
    stroke: var(--point-ring);
    stroke-width: 1.6;
  }

  .point:hover,
  .point:focus-visible {
    stroke: var(--focus-ring);
    stroke-width: 2.4;
    outline: none;
  }

  .tip {
    position: absolute;
    left: 50%;
    z-index: 3;
    display: grid;
    gap: 1px;
    min-width: 132px;
    max-width: min(220px, calc(100% - 12px));
    padding: 7px 9px;
    border-left: 3px solid;
    border-top: 1px solid var(--tooltip-border);
    border-right: 1px solid var(--tooltip-border);
    border-bottom: 1px solid var(--tooltip-border);
    background: var(--tooltip-bg);
    color: var(--tooltip-text);
    pointer-events: none;
    transform: translate(-50%, -100%);
  }

  .tip.below {
    transform: translate(-50%, 0);
  }

  .tip.ally {
    border-left-color: var(--team-ally);
  }

  .tip.enemy {
    border-left-color: var(--team-enemy);
  }

  .tip-title {
    overflow: hidden;
    font-size: 11px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tip-detail {
    overflow: hidden;
    color: var(--text-muted);
    font-size: 10px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tip-value {
    color: var(--tooltip-text);
    font-size: 14px;
    font-variant-numeric: tabular-nums;
    letter-spacing: 0.02em;
  }
</style>
