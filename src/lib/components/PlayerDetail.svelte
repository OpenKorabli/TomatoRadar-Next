<script lang="ts">
  import ClanTag from './ClanTag.svelte';
  import { innerHeight, innerWidth } from 'svelte/reactivity/window';
  import type { GameTextResponse, Preferences } from '../api';
  import {
    gameClassLabel,
    gamePlayerLabel,
    gameShipLabel,
  } from '../game-text';
  import {
    formatDamage,
    formatNumber,
    formatRate,
    tierLabel,
  } from '../format';
  import { damageTone, winRateTone } from '../grade';
  import { t, type Locale } from '../i18n';
  import { placeFloating, playerDetail, type AnchorRect } from '../profile';
  import type { Row } from '../stats';
  import { statusNote } from '../stats';

  let {
    locale,
    gameLocale,
    gameText,
    row,
    preferences,
    anchor,
    footer,
    networkEnabled,
    tone,
  }: {
    locale: Locale;
    gameLocale: Locale;
    gameText: GameTextResponse;
    row: Row;
    preferences: Preferences;
    anchor: AnchorRect;
    footer: number;
    networkEnabled: boolean;
    tone: 'ally' | 'enemy' | 'unknown';
  } = $props();

  let element = $state<HTMLElement | null>(null);
  let position = $state<{ left: number; top: number } | null>(null);

  const detail = $derived(playerDetail(row, networkEnabled));
  const shipName = $derived(
    gameShipLabel(gameText, row.ship, row.player.shipId, gameLocale) ??
      (row.player.shipId === null
        ? t(locale, 'match.unknownShip')
        : t(locale, 'table.shipIdTitle', { id: row.player.shipId })),
  );
  const shipMeta = $derived(
    row.ship
      ? `${gameClassLabel(gameText, gameLocale, row.ship.class)} · ${tierLabel(locale, row.ship.tier)}`
      : '',
  );

  const accountRateColor = $derived(
    winRateTone(detail.account.winRate, detail.account.battles, {
      theme: preferences.theme,
      fade: preferences.fadeByBattles,
      stable: preferences.accountStableBattles,
    }),
  );
  const accountDamageColor = $derived(
    damageTone(
      'account',
      detail.account.avgDamage,
      row.ship?.tier ?? null,
      detail.account.battles,
      {
        theme: preferences.theme,
        fade: preferences.fadeByBattles,
        stable: preferences.accountStableBattles,
      },
    ),
  );
  const shipRateColor = $derived(
    winRateTone(detail.ship.winRate, detail.ship.battles, {
      theme: preferences.theme,
      fade: preferences.fadeByBattles,
      stable: preferences.shipStableBattles,
    }),
  );
  const shipDamageColor = $derived(
    damageTone(
      'ship',
      detail.ship.avgDamage,
      row.ship?.tier ?? null,
      detail.ship.battles,
      {
        theme: preferences.theme,
        fade: preferences.fadeByBattles,
        stable: preferences.shipStableBattles,
      },
    ),
  );

  $effect(() => {
    const node = element;
    // Content changes move the panel, so re-place it whenever the row or the
    // active language changes. Async statistics replace the row object.
    void row;
    void locale;
    void gameLocale;
    void gameText;
    void anchor;
    if (!node) {
      return;
    }
    const rect = node.getBoundingClientRect();
    position = placeFloating(
      anchor,
      { width: rect.width, height: rect.height },
      {
        width: innerWidth.current ?? window.innerWidth,
        height: innerHeight.current ?? window.innerHeight,
        footer,
      },
    );
  });
</script>

<div
  class="detail tone-{tone}"
  class:placed={position !== null}
  data-testid="player-detail"
  role="tooltip"
  aria-label={t(locale, 'profile.detailsAria', {
    name: gamePlayerLabel(gameText, row.player.name, row.bot),
  })}
  style:left="{position?.left ?? 0}px"
  style:top="{position?.top ?? 0}px"
  bind:this={element}
>
  <div class="identity">
    <span class="detail-name" data-testid="detail-name"
      ><ClanTag {row} />{gamePlayerLabel(gameText, row.player.name, row.bot)}</span
    >
    <span class="detail-ship" data-testid="detail-ship">
      <span class="ship-name">{shipName}</span>
      <span class="ship-meta">{shipMeta}</span>
    </span>
  </div>

  {#if detail.status !== 'ok'}
    <p class="note" data-testid="detail-status"
      >{statusNote(detail.status, locale)}</p
    >
  {:else}
    <table class="sets" data-testid="detail-sets">
      <thead>
        <tr>
          <th scope="col" class="scope" aria-hidden="true"></th>
          <th scope="col">{t(locale, 'table.battles')}</th>
          <th scope="col">{t(locale, 'table.winRate')}</th>
          <th scope="col">{t(locale, 'table.damage')}</th>
        </tr>
      </thead>
      <tbody>
        <tr data-testid="detail-account">
          <th scope="row" class="scope">{t(locale, 'table.accountScope')}</th>
          <td class="num" data-testid="detail-account-battles"
            >{formatNumber(detail.account.battles, locale)}</td
          >
          <td
            class="num"
            style:color={accountRateColor ?? undefined}
            data-testid="detail-account-rate"
            >{formatRate(detail.account.winRate, locale)}</td
          >
          <td
            class="num"
            style:color={accountDamageColor ?? undefined}
            data-testid="detail-account-damage"
            >{formatDamage(detail.account.avgDamage, locale)}</td
          >
        </tr>
        <tr data-testid="detail-ship-stats">
          <th scope="row" class="scope">{t(locale, 'table.shipScope')}</th>
          <td class="num" data-testid="detail-ship-battles"
            >{formatNumber(detail.ship.battles, locale)}</td
          >
          <td
            class="num"
            style:color={shipRateColor ?? undefined}
            data-testid="detail-ship-rate"
            >{formatRate(detail.ship.winRate, locale)}</td
          >
          <td
            class="num"
            style:color={shipDamageColor ?? undefined}
            data-testid="detail-ship-damage"
            >{formatDamage(detail.ship.avgDamage, locale)}</td
          >
        </tr>
      </tbody>
    </table>
    {#if detail.accountEmpty}
      <p class="note" data-testid="detail-account-empty"
        >{t(locale, 'profile.noAccountBattles')}</p
      >
    {/if}
    {#if !detail.hasShip}
      <p class="note" data-testid="detail-no-ship">{t(locale, 'profile.noShip')}</p>
    {:else if detail.shipEmpty}
      <p class="note" data-testid="detail-ship-empty"
        >{t(locale, 'profile.noShipBattles')}</p
      >
    {/if}
  {/if}
</div>

<style>
  .detail {
    position: fixed;
    z-index: 90;
    width: 300px;
    max-width: calc(100vw - 16px);
    padding: 7px 9px 8px;
    border: 1px solid var(--border-strong);
    border-top: 3px solid var(--border-strong);
    background: var(--surface-raised);
    box-shadow: 0 8px 20px rgba(0, 0, 0, 0.34);
    color: var(--text);
    font-size: 11px;
    opacity: 0;
    pointer-events: none;
  }

  .detail.placed {
    opacity: 1;
  }

  .tone-ally {
    border-top-color: var(--team-ally);
  }

  .tone-enemy {
    border-top-color: var(--team-enemy);
  }

  .tone-unknown {
    border-top-color: var(--warn-text);
  }

  .identity {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    padding-bottom: 5px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .detail-name {
    overflow-wrap: anywhere;
    font-family: 'Segoe UI Semibold', 'Microsoft YaHei UI', sans-serif;
    font-size: 12.5px;
    line-height: 1.3;
  }

  .detail-ship {
    display: flex;
    align-items: baseline;
    gap: 5px;
    min-width: 0;
    color: var(--text-secondary);
    font-size: 10.5px;
  }

  .ship-name {
    overflow-wrap: anywhere;
  }

  .ship-meta {
    flex: none;
    color: var(--text-muted);
    font-size: 9.5px;
    white-space: nowrap;
  }

  .note {
    margin: 5px 0 0;
    color: var(--text-muted);
    font-size: 10px;
    line-height: 1.35;
  }

  .sets {
    width: 100%;
    margin-top: 4px;
    border-collapse: collapse;
    table-layout: fixed;
  }

  .sets th,
  .sets td {
    padding: 2px 0;
    font-weight: 400;
    text-align: right;
    white-space: nowrap;
  }

  .sets thead th {
    color: var(--text-muted);
    font-size: 9px;
    letter-spacing: 0.04em;
  }

  .sets tbody th,
  .sets tbody td {
    border-top: 1px solid var(--border-subtle);
    font-variant-numeric: tabular-nums;
  }

  .sets .scope {
    width: 66px;
    color: var(--text-secondary);
    font-size: 10px;
    text-align: left;
  }

  .sets .num {
    color: var(--text);
    font-size: 10.5px;
  }

</style>
