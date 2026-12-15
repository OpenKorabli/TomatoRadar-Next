<script lang="ts">
  import ClanTag from './ClanTag.svelte';
  import {
    formatDamage,
    formatNumber,
    formatRate,
    tierNumeral,
  } from '../format';
  import type { GameTextResponse, Preferences } from '../api';
  import {
    gameClassLabel,
    gamePlayerLabel,
    gameShipLabel,
    gameSortText,
  } from '../game-text';
  import {
    damageTone,
    winRateTone,
  } from '../grade';
  import { t, type Locale } from '../i18n';
  import {
    metricBattles,
    metricDamage,
    metricRate,
    NO_RECORD_BAR,
    rowBarColor,
    rowStatus,
    shipClassKey,
    sortRows,
    statusNote,
    teamMetrics,
    type MetricSet,
    type Row,
    type RowStatus,
    type SortKey,
    type SortState,
  } from '../stats';
  import ShipClassIcon from './ShipClassIcon.svelte';

  let {
    locale,
    gameLocale,
    gameText,
    title,
    tone,
    preferences,
    rows,
    sort,
    metric,
    networkEnabled,
    onSort,
    onRowEnter,
    onRowLeave,
    onRowFocus,
    onRowContext,
  }: {
    locale: Locale;
    gameLocale: Locale;
    gameText: GameTextResponse;
    title: string;
    tone: 'ally' | 'enemy';
    preferences: Preferences;
    rows: Row[];
    sort: SortState;
    metric: MetricSet;
    networkEnabled: boolean;
    onSort: (key: SortKey) => void;
    onRowEnter: (key: string, element: HTMLElement) => void;
    onRowLeave: (key: string) => void;
    onRowFocus: (key: string, element: HTMLElement) => void;
    onRowContext: (
      key: string,
      element: HTMLElement,
      point: { x: number; y: number } | null,
    ) => void;
  } = $props();

  const offline = $derived(!networkEnabled);
  const effectiveSort = $derived<SortState>(
    offline &&
      (sort.key === 'battles' || sort.key === 'winRate' || sort.key === 'avgDamage')
      ? { key: 'default', direction: 'desc' }
      : sort,
  );
  const sorted = $derived(
    sortRows(rows, effectiveSort, metric, gameLocale, gameSortText(gameText)),
  );
  const metrics = $derived(teamMetrics(rows, metric));

  function ariaSort(key: SortKey): 'ascending' | 'descending' | 'none' {
    if (effectiveSort.key !== key) {
      return 'none';
    }
    return effectiveSort.direction === 'asc' ? 'ascending' : 'descending';
  }

  function marker(key: SortKey): 'asc' | 'desc' | null {
    if (effectiveSort.key !== key) {
      return null;
    }
    return effectiveSort.direction === 'asc' ? 'asc' : 'desc';
  }

  function headerTitle(base: string, key: SortKey): string {
    if (key === 'battles') {
      return t(
        locale,
        metric === 'account' ? 'table.accountBattles' : 'table.shipBattles',
      );
    }
    if (key === 'winRate') {
      return t(
        locale,
        metric === 'account' ? 'table.accountWinRate' : 'table.shipWinRate',
      );
    }
    if (key === 'avgDamage') {
      return t(
        locale,
        metric === 'account' ? 'table.accountDamage' : 'table.shipDamage',
      );
    }
    return base;
  }

  function shipLabel(row: Row): string {
    return (
      gameShipLabel(gameText, row.ship, row.player.shipId, gameLocale) ??
      row.player.shipId ??
      t(locale, 'match.unknownShip')
    );
  }

  function rowPoint(event: MouseEvent): { x: number; y: number } | null {
    if (event.clientX === 0 && event.clientY === 0) {
      return null;
    }
    return { x: event.clientX, y: event.clientY };
  }

  function onRowKeydown(event: KeyboardEvent, key: string, element: HTMLElement) {
    if (event.key === 'ContextMenu' || (event.shiftKey && event.key === 'F10')) {
      event.preventDefault();
      onRowContext(key, element, null);
    }
  }

  function stableFor(active: MetricSet): number {
    return active === 'account'
      ? preferences.accountStableBattles
      : preferences.shipStableBattles;
  }

  function rateColorFor(row: Row, status: RowStatus): string | null {
    if (status !== 'ok') {
      return null;
    }
    return winRateTone(metricRate(row, metric), metricBattles(row, metric), {
      theme: preferences.theme,
      fade: preferences.fadeByBattles,
      stable: stableFor(metric),
    });
  }

  function damageColorFor(row: Row, status: RowStatus): string | null {
    if (status !== 'ok') {
      return null;
    }
    return damageTone(
      metric,
      metricDamage(row, metric),
      row.ship?.tier ?? null,
      metricBattles(row, metric),
      {
        theme: preferences.theme,
        fade: preferences.fadeByBattles,
        stable: stableFor(metric),
      },
    );
  }

  function meanRateColor(): string | null {
    return winRateTone(metrics.meanWinRate, null, {
      theme: preferences.theme,
      fade: false,
      stable: preferences.accountStableBattles,
    });
  }

  function barColorFor(row: Row, status: RowStatus): string {
    return rowBarColor(row, status, metric, {
      theme: preferences.theme,
      fade: preferences.fadeByBattles,
      stable: stableFor(metric),
    });
  }
</script>

<section
  class="team team-{tone}"
  class:offline
  data-team={tone}
  data-testid="team-{tone}"
  aria-label={t(locale, 'table.rosterAria', { team: title })}
>
  <header class="team-head">
    <div class="team-name">
      <h2>{title}</h2>
      <span class="team-count">{formatNumber(rows.length, locale)}</span>
    </div>
  </header>

  {#if !offline && metrics.sample > 0}
    <div class="team-summary" data-testid="means-{tone}">
      <span class="mean"
        >{t(locale, 'table.meanWinRate')}
        <b style:color={meanRateColor() ?? undefined}
          >{formatRate(metrics.meanWinRate, locale)}</b
        ></span
      >
      <span class="mean"
        >{t(locale, 'table.meanBattles')}
        <b>{formatNumber(metrics.meanBattles, locale)}</b></span
      >
    </div>
  {/if}

  <div class="table-scroll" data-testid="scroll-{tone}">
    <table aria-label={t(locale, 'table.rosterAria', { team: title })}>
      <colgroup>
        {#if offline}
          <col class="col-player-offline" />
          <col class="col-ship-offline" />
        {:else}
          <col class="col-player" />
          <col class="col-ship" />
          <col class="col-battles" />
          <col class="col-rate" />
          <col class="col-damage" />
        {/if}
      </colgroup>
      <thead>
        <tr>
          <th scope="col" aria-sort={ariaSort('player')}>
            <button
              type="button"
              onclick={() => onSort('player')}
              title={t(locale, 'table.sortPlayer')}
            >
              {t(locale, 'table.player')}<span
                class="sort-mark"
                class:asc={marker('player') === 'asc'}
                class:desc={marker('player') === 'desc'}
                aria-hidden="true"
              ></span>
            </button>
          </th>
          <th scope="col" aria-sort={ariaSort('ship')}>
            <button
              type="button"
              onclick={() => onSort('ship')}
              title={t(locale, 'table.sortShip')}
            >
              {t(locale, 'table.ship')}<span
                class="sort-mark"
                class:asc={marker('ship') === 'asc'}
                class:desc={marker('ship') === 'desc'}
                aria-hidden="true"
              ></span>
            </button>
          </th>
          {#if !offline}
            <th scope="col" class="num" aria-sort={ariaSort('battles')}>
              <button
                type="button"
                onclick={() => onSort('battles')}
                title={headerTitle(t(locale, 'table.battles'), 'battles')}
              >
                {t(locale, 'table.battles')}<span
                  class="sort-mark"
                  class:asc={marker('battles') === 'asc'}
                  class:desc={marker('battles') === 'desc'}
                  aria-hidden="true"
                ></span>
              </button>
            </th>
            <th scope="col" class="num" aria-sort={ariaSort('winRate')}>
              <button
                type="button"
                onclick={() => onSort('winRate')}
                title={headerTitle(t(locale, 'table.winRate'), 'winRate')}
              >
                {t(locale, 'table.winRate')}<span
                  class="sort-mark"
                  class:asc={marker('winRate') === 'asc'}
                  class:desc={marker('winRate') === 'desc'}
                  aria-hidden="true"
                ></span>
              </button>
            </th>
            <th scope="col" class="num damage" aria-sort={ariaSort('avgDamage')}>
              <button
                type="button"
                onclick={() => onSort('avgDamage')}
                title={headerTitle(t(locale, 'table.damage'), 'avgDamage')}
              >
                {t(locale, 'table.damage')}<span
                  class="sort-mark"
                  class:asc={marker('avgDamage') === 'asc'}
                  class:desc={marker('avgDamage') === 'desc'}
                  aria-hidden="true"
                ></span>
              </button>
            </th>
          {/if}
        </tr>
      </thead>
      <tbody>
        {#if sorted.length === 0}
          <tr>
            <td class="empty-team" colspan={offline ? 2 : 5}
              >{t(locale, 'table.emptyTeam')}</td
            >
          </tr>
        {/if}
        {#each sorted as row (row.key)}
          {@const status = rowStatus(row, networkEnabled)}
          {@const classKey = row.ship ? shipClassKey(row.ship.class) : null}
          {@const tierMark = row.ship ? tierNumeral(row.ship.tier) : null}
          {@const barColor = barColorFor(row, status)}
          <tr
            class:self={row.self}
            class:bar-white={barColor === NO_RECORD_BAR}
            data-testid="row"
            tabindex="0"
            style:--row-bar={barColor}
            onmouseenter={(event) => onRowEnter(row.key, event.currentTarget)}
            onmouseleave={() => onRowLeave(row.key)}
            onfocus={(event) => onRowFocus(row.key, event.currentTarget)}
            onblur={() => onRowLeave(row.key)}
            oncontextmenu={(event) => {
              event.preventDefault();
              onRowContext(row.key, event.currentTarget, rowPoint(event));
            }}
            onkeydown={(event) => onRowKeydown(event, row.key, event.currentTarget)}
          >
            <td class="player-cell">
              <div class="cell-inner">
                <span class="player-name"
                  ><ClanTag {row} />{gamePlayerLabel(gameText, row.player.name, row.bot)}</span
                >
                {#if row.self}<span class="tag tag-self"
                    >{t(locale, 'table.tagSelf')}</span
                  >{/if}
                {#if row.bot}<span class="tag tag-bot"
                    >{t(locale, 'table.tagBot')}</span
                  >{/if}
              </div>
            </td>
            <td class="ship-cell">
              <div class="cell-inner">
                <span class="tier" class:unknown={tierMark === null}
                  >{tierMark ?? '?'}</span
                >
                {#if row.ship && classKey}
                  <span
                    class="ship-class-icon"
                    role="img"
                    title={gameClassLabel(gameText, gameLocale, row.ship.class)}
                    aria-label={gameClassLabel(gameText, gameLocale, row.ship.class)}
                    data-testid="ship-class-icon"
                    data-class={classKey}
                  >
                    <ShipClassIcon shipClass={classKey} {tone} />
                  </span>
                {:else}
                  <span class="ship-class-slot" aria-hidden="true"></span>
                {/if}
                <span
                  class="ship-name"
                  >{shipLabel(row)}</span
                >
                {#if !row.ship}
                  <span class="tag tag-unknown"
                    >{t(locale, 'table.tagUnknown')}</span
                  >
                {/if}
              </div>
            </td>
            {#if !offline}
              <td class="num battles" class:muted={status !== 'ok'}>
                {#if status === 'ok'}
                  {formatNumber(metricBattles(row, metric), locale)}
                {:else}
                  <span
                    class="row-note"
                    class:error={status === 'error'}
                    class:loading={status === 'loading'}
                    >{statusNote(status, locale)}</span
                  >
                {/if}
              </td>
              <td
                class="num rate"
                class:muted={status !== 'ok'}
                style:color={rateColorFor(row, status) ?? undefined}
              >
                {status === 'ok'
                  ? formatRate(metricRate(row, metric), locale)
                  : '—'}
              </td>
              <td
                class="num damage"
                class:muted={status !== 'ok'}
                style:color={damageColorFor(row, status) ?? undefined}
              >
                {status === 'ok'
                  ? formatDamage(metricDamage(row, metric), locale)
                  : '—'}
              </td>
            {/if}
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
</section>

<style>
  .team {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    background: var(--surface);
    border-top: 3px solid;
  }

  .team-ally {
    border-top-color: var(--team-ally);
  }

  .team-enemy {
    border-top-color: var(--team-enemy);
  }

  .team-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
    row-gap: 1px;
    flex: none;
    min-height: 38px;
    padding: 4px 10px 5px;
    background: var(--surface-raised);
  }

  .team-ally .team-head {
    background: var(--ally-head-bg);
  }

  .team-enemy .team-head {
    background: var(--enemy-head-bg);
  }

  .team-name {
    display: flex;
    align-items: baseline;
    gap: 7px;
    min-width: 0;
  }

  .team-name h2 {
    margin: 0;
    color: var(--text);
    font-family: 'Segoe UI Light', 'Microsoft YaHei Light', 'Microsoft YaHei', sans-serif;
    font-size: 17px;
    font-weight: 300;
    letter-spacing: 0.14em;
    white-space: nowrap;
  }

  .team-ally .team-name h2 {
    color: var(--ally-head-text);
  }

  .team-enemy .team-name h2 {
    color: var(--enemy-head-text);
  }

  .team-count {
    color: var(--text);
    font-family: 'Segoe UI Semibold', 'Microsoft YaHei UI', sans-serif;
    font-size: 17px;
    font-variant-numeric: tabular-nums;
    line-height: 1;
  }

  .team-ally .team-count {
    color: var(--ally-head-text);
  }

  .team-enemy .team-count {
    color: var(--enemy-head-text);
  }

  .team-summary {
    display: flex;
    align-items: baseline;
    gap: 10px;
    flex-wrap: wrap;
    flex: none;
    min-width: 0;
    padding: 2px 10px 3px;
    background: var(--surface);
    border-bottom: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 10px;
    white-space: normal;
  }

  .mean {
    white-space: nowrap;
  }

  .mean b {
    color: var(--text);
    font-size: 11px;
    font-variant-numeric: tabular-nums;
    font-weight: 600;
  }

  .table-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    overflow-x: hidden;
    scrollbar-color: var(--scrollbar-thumb) var(--surface);
    scrollbar-width: thin;
  }

  table {
    width: 100%;
    border-collapse: collapse;
    table-layout: fixed;
  }

  .col-player {
    width: 30%;
  }

  .col-ship {
    width: 33%;
  }

  .col-battles {
    width: 14%;
  }

  .col-rate {
    width: 11%;
  }

  .col-damage {
    width: 12%;
  }

  .col-player-offline {
    width: 42%;
  }

  .col-ship-offline {
    width: 58%;
  }

  thead th {
    position: sticky;
    top: 0;
    z-index: 2;
    height: 23px;
    padding: 0 7px;
    background: var(--surface);
    color: var(--text-muted);
    font-size: 9.5px;
    font-weight: 600;
    letter-spacing: 0.08em;
    text-align: left;
    white-space: nowrap;
  }

  .team.offline thead th {
    height: 27px;
    font-size: 10px;
  }

  thead th.num {
    text-align: right;
  }

  thead th button {
    display: inline-flex;
    align-items: center;
    justify-content: flex-start;
    gap: 3px;
    width: 100%;
    padding: 0;
    border: 0;
    background: transparent;
    color: inherit;
    font: inherit;
    letter-spacing: inherit;
    cursor: pointer;
  }

  thead th.num button {
    justify-content: flex-end;
  }

  thead th button:hover {
    color: var(--text);
  }

  thead th button:focus-visible {
    outline: 1px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .sort-mark {
    display: inline-block;
    width: 0;
    height: 0;
    border-left: 3px solid transparent;
    border-right: 3px solid transparent;
  }

  .sort-mark.asc {
    border-bottom: 4px solid var(--info);
  }

  .sort-mark.desc {
    border-top: 4px solid var(--info);
  }

  tbody td {
    height: 26px;
    padding: 0 7px;
    overflow: hidden;
    color: var(--text-secondary);
    font-size: 11.5px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .team.offline tbody td {
    height: 33px;
    padding: 0 10px;
    font-size: 12.5px;
  }

  tbody tr:nth-child(even) {
    background: var(--row-stripe);
  }

  tbody tr:hover {
    background: var(--row-hover);
  }

  tbody tr:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -2px;
  }

  tbody tr.self {
    background: var(--self-bg);
  }

  tbody tr.self:hover {
    background: var(--self-hover);
  }

  tbody tr.self td:first-child {
    position: relative;
  }

  /*
   * Every row starts with a solid win-rate bar. It sits in the first cell so
   * the column geometry never moves, and reuses the exact colour of the active
   * win-rate number through the --row-bar custom property.
   */
  tbody td:first-child {
    position: relative;
  }

  tbody td:first-child::before {
    content: '';
    position: absolute;
    top: 2px;
    bottom: 2px;
    left: 0;
    width: 4px;
    background: var(--row-bar, var(--text-muted));
  }

  /* A white no-record bar needs a thin edge to stay visible in light themes. */
  tbody tr.bar-white td:first-child::before {
    box-shadow: inset 0 0 0 1px var(--bar-white-backing);
  }

  .cell-inner {
    display: flex;
    align-items: center;
    gap: 5px;
    min-width: 0;
  }

  .player-cell {
    color: var(--text);
  }

  .player-name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tag {
    flex: none;
    padding: 0 3px;
    border: 1px solid;
    font-size: 9px;
    line-height: 12px;
  }

  .tag-self {
    border-color: var(--self-border);
    color: var(--warn-text);
  }

  .tag-bot {
    border-color: var(--border-strong);
    color: var(--text-muted);
  }

  .tag-unknown {
    border-color: var(--warn-text);
    color: var(--warn-text);
  }

  .ship-cell {
    color: var(--text-secondary);
  }

  .team.offline .ship-cell {
    font-size: 12.5px;
  }

  .tier {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    width: 24px;
    min-width: 24px;
    height: 15px;
    padding: 0;
    border: 1px solid var(--control-border);
    color: var(--text);
    font-family: 'Segoe UI', 'Microsoft YaHei UI', sans-serif;
    font-size: 9.5px;
    font-variant-numeric: tabular-nums;
    line-height: 13px;
    text-align: center;
    white-space: nowrap;
  }

  .tier.unknown {
    color: var(--text-muted);
  }

  .ship-name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ship-class-icon {
    display: grid;
    flex: none;
    place-items: center;
    width: 26px;
    height: 26px;
    --ship-class-size: 26px;
  }

  /* Reserves the icon slot for unknown ships so every label starts together. */
  .ship-class-slot {
    display: block;
    flex: none;
    width: 26px;
    height: 26px;
  }

  .num {
    font-family: 'Segoe UI', 'Microsoft YaHei UI', sans-serif;
    font-variant-numeric: tabular-nums;
    text-align: right;
  }

  .muted {
    color: var(--text-muted);
  }

  .row-note {
    display: inline-block;
    max-width: 100%;
    overflow: hidden;
    color: var(--text-muted);
    font-family: 'Segoe UI', 'Microsoft YaHei UI', sans-serif;
    font-size: 9.5px;
    text-overflow: ellipsis;
    vertical-align: 1px;
  }

  .row-note.loading {
    color: var(--info);
  }

  .row-note.error {
    color: var(--status-error);
  }

  .empty-team {
    height: 48px;
    color: var(--text-muted);
    text-align: center;
  }

  @media (max-width: 1120px) {
    .col-player {
      width: 32%;
    }

    .col-ship {
      width: 36%;
    }

    .col-battles {
      width: 17%;
    }

    .col-rate {
      width: 15%;
    }

    .col-damage {
      width: 0;
    }

    thead th.damage,
    tbody td.damage {
      display: none;
    }

  }

  @media (max-width: 1000px) {
    .team-head {
      align-items: baseline;
      min-height: 34px;
      padding: 3px 8px 4px;
    }

    .team-name h2 {
      font-size: 15px;
    }

    .team-count {
      font-size: 15px;
    }

    .team-summary {
      gap: 2px 10px;
      padding: 2px 8px 3px;
      font-size: 9px;
    }

    .mean b {
      font-size: 10px;
    }

    .ship-class-icon {
      width: 23px;
      height: 23px;
      --ship-class-size: 23px;
    }

    .ship-class-slot {
      width: 23px;
      height: 23px;
    }

    tbody td {
      padding: 0 5px;
      font-size: 10.5px;
    }

    .team.offline tbody td {
      height: 31px;
      padding: 0 8px;
      font-size: 11.5px;
    }

    thead th {
      padding: 0 5px;
      font-size: 9px;
    }

    .team.offline thead th {
      font-size: 9.5px;
    }
  }
</style>
