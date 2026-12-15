<script lang="ts">
  import ClanTag from './ClanTag.svelte';
  import { innerHeight, innerWidth } from 'svelte/reactivity/window';
  import type { Client, GameTextResponse, ProfileSite, Region } from '../api';
  import {
    gameClassLabel,
    gamePlayerLabel,
    gameShipLabel,
  } from '../game-text';
  import { tierLabel } from '../format';
  import { t, type Locale, type MessageKey } from '../i18n';
  import {
    placeFloating,
    profileAccountId,
    profileSites,
    type AnchorRect,
  } from '../profile';
  import type { Row } from '../stats';

  let {
    locale,
    gameLocale,
    gameText,
    row,
    client,
    region,
    anchor,
    footer,
    onClose,
    onSite,
  }: {
    locale: Locale;
    gameLocale: Locale;
    gameText: GameTextResponse;
    row: Row;
    client: Client;
    region: Region;
    anchor: AnchorRect;
    footer: number;
    onClose: (restoreFocus: boolean) => void;
    onSite: (site: ProfileSite) => void;
  } = $props();

  const SITE_KEYS: Record<ProfileSite, MessageKey> = {
    official: 'profile.official',
    wowsNumbers: 'profile.wowsNumbers',
    proships: 'profile.proships',
    cryships: 'profile.cryships',
  };

  let element = $state<HTMLElement | null>(null);
  let position = $state<{ left: number; top: number } | null>(null);
  let focused = false;

  const accountId = $derived(profileAccountId(row));
  const sites = $derived(profileSites(client, region));
  const shipName = $derived(
    gameShipLabel(gameText, row.ship, row.player.shipId, gameLocale) ??
      row.player.shipId ??
      t(locale, 'match.unknownShip'),
  );
  const shipMeta = $derived(
    row.ship
      ? `${gameClassLabel(gameText, gameLocale, row.ship.class)} · ${tierLabel(locale, row.ship.tier)}`
      : '',
  );

  function menuItems(): HTMLButtonElement[] {
    return element
      ? Array.from(
          element.querySelectorAll<HTMLButtonElement>('.item:not([disabled])'),
        )
      : [];
  }

  $effect(() => {
    const node = element;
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
      2,
      6,
    );
  });

  $effect(() => {
    const node = element;
    if (focused || !node) {
      return;
    }
    focused = true;
    const first = menuItems()[0] ?? node.querySelector<HTMLButtonElement>('.close');
    first?.focus();
  });

  function onKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      onClose(true);
      return;
    }
    const items = menuItems();
    if (items.length === 0) {
      return;
    }
    const current = items.indexOf(document.activeElement as HTMLButtonElement);
    let next = -1;
    if (event.key === 'ArrowDown') {
      next = current < 0 ? 0 : (current + 1) % items.length;
    } else if (event.key === 'ArrowUp') {
      next = current <= 0 ? items.length - 1 : current - 1;
    } else if (event.key === 'Home') {
      next = 0;
    } else if (event.key === 'End') {
      next = items.length - 1;
    }
    if (next >= 0) {
      event.preventDefault();
      items[next].focus();
    }
  }

  function onFocusOut(event: FocusEvent) {
    const node = element;
    const next = event.relatedTarget;
    // Losing focus without a new target means the window or page left the
    // foreground, which must not silently close an open menu.
    if (!node || !(next instanceof Node) || node.contains(next)) {
      return;
    }
    onClose(false);
  }
</script>

<div
  class="menu metro-dialog"
  class:placed={position !== null}
  data-testid="player-menu"
  role="menu"
  aria-label={t(locale, 'profile.menuAria', {
    name: gamePlayerLabel(gameText, row.player.name, row.bot),
  })}
  style:left="{position?.left ?? 0}px"
  style:top="{position?.top ?? 0}px"
  bind:this={element}
  onkeydown={onKeydown}
  onfocusout={onFocusOut}
  tabindex="-1"
>
  <div class="head">
    <span class="menu-name" data-testid="menu-name"
      ><ClanTag {row} />{gamePlayerLabel(gameText, row.player.name, row.bot)}</span
    >
    <button
      type="button"
      class="close metro-icon-button metro-compact"
      aria-label={t(locale, 'profile.closeMenu')}
      data-testid="menu-close"
      onclick={() => onClose(false)}
      ><span aria-hidden="true">×</span></button
    >
  </div>
  <div class="ship" data-testid="menu-ship">
    <span class="ship-name">{shipName}</span>
    {#if shipMeta}<span class="ship-meta">{shipMeta}</span>{/if}
  </div>

  {#if accountId === null}
    <p class="note" data-testid="menu-note"
      >{row.bot ? t(locale, 'profile.aiNoProfile') : t(locale, 'profile.noAccount')}</p
    >
  {/if}

  <div class="items">
    {#each sites as site (site)}
      <button
        type="button"
        role="menuitem"
        class="item metro-button metro-compact"
        data-testid="menu-site-{site}"
        disabled={accountId === null}
        onclick={() => onSite(site)}
        >{t(locale, SITE_KEYS[site])}</button
      >
    {/each}
  </div>
</div>

<style>
  .menu {
    position: fixed;
    z-index: 95;
    display: flex;
    flex-direction: column;
    width: 248px;
    max-width: calc(100vw - 12px);
    padding: 4px;
    opacity: 0;
  }

  .menu.placed {
    opacity: 1;
  }

  .head {
    display: flex;
    align-items: flex-start;
    gap: 6px;
    padding: 4px 4px 3px 8px;
  }

  .menu-name {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
    font-family: 'Segoe UI Semibold', 'Microsoft YaHei UI', sans-serif;
    font-size: 13px;
    line-height: 1.3;
  }

  .ship {
    display: flex;
    align-items: baseline;
    gap: 5px;
    min-width: 0;
    padding: 0 8px 5px;
    border-bottom: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 11.5px;
  }

  .ship-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ship-meta {
    flex: none;
    color: var(--text-muted);
    font-size: 11.5px;
    white-space: nowrap;
  }

  .note {
    margin: 5px 8px 2px;
    color: var(--text-muted);
    font-size: 11.5px;
    line-height: 1.4;
  }

  .items {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding-top: 4px;
  }

  .items .item {
    justify-content: flex-start;
    text-align: left;
    line-height: 1.3;
  }
</style>
