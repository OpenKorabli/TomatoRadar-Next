<script lang="ts">
  import { innerHeight, innerWidth } from 'svelte/reactivity/window';
  import type { Client, ProfileSite, Region } from '../api';
  import { shipClassLabel, tierLabel } from '../format';
  import { t, type Locale, type MessageKey } from '../i18n';
  import {
    placeFloating,
    profileAccountId,
    profileSites,
    type AnchorRect,
  } from '../profile';
  import { shipNameFor } from '../ship-names';
  import type { Row } from '../stats';

  let {
    locale,
    row,
    client,
    region,
    anchor,
    footer,
    onClose,
    onSite,
  }: {
    locale: Locale;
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
    shipNameFor(row.ship, locale) ??
      row.player.shipId ??
      t(locale, 'match.unknownShip'),
  );
  const shipMeta = $derived(
    row.ship
      ? `${shipClassLabel(locale, row.ship.class)} · ${tierLabel(locale, row.ship.tier)}`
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
  class="menu"
  class:placed={position !== null}
  data-testid="player-menu"
  role="menu"
  aria-label={t(locale, 'profile.menuAria', { name: row.player.name })}
  style:left="{position?.left ?? 0}px"
  style:top="{position?.top ?? 0}px"
  bind:this={element}
  onkeydown={onKeydown}
  onfocusout={onFocusOut}
  tabindex="-1"
>
  <div class="head">
    <span class="menu-name" data-testid="menu-name">{row.player.name}</span>
    <button
      type="button"
      class="close"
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
        class="item"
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
    padding: 3px 0 4px;
    border: 1px solid var(--border-strong);
    background: var(--surface-raised);
    box-shadow: 0 8px 22px rgba(0, 0, 0, 0.4);
    color: var(--text);
    opacity: 0;
  }

  .menu.placed {
    opacity: 1;
  }

  .head {
    display: flex;
    align-items: flex-start;
    gap: 6px;
    padding: 4px 4px 3px 9px;
  }

  .menu-name {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
    font-family: 'Segoe UI Semibold', 'Microsoft YaHei UI', sans-serif;
    font-size: 12px;
    line-height: 1.3;
  }

  .close {
    display: grid;
    flex: none;
    place-items: center;
    width: 20px;
    height: 20px;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--text-muted);
    font-size: 14px;
    line-height: 1;
  }

  .close:hover {
    background: var(--surface-hover);
    color: var(--text);
  }

  .close:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -2px;
  }

  .ship {
    display: flex;
    align-items: baseline;
    gap: 5px;
    min-width: 0;
    padding: 0 9px 5px;
    border-bottom: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 10px;
  }

  .ship-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ship-meta {
    flex: none;
    color: var(--text-muted);
    font-size: 9px;
    white-space: nowrap;
  }

  .note {
    margin: 5px 9px 2px;
    color: var(--text-muted);
    font-size: 9.5px;
    line-height: 1.35;
  }

  .items {
    display: flex;
    flex-direction: column;
    padding-top: 3px;
  }

  .item {
    min-height: 26px;
    padding: 0 9px;
    border: 0;
    background: transparent;
    color: var(--text);
    font-family: inherit;
    font-size: 11px;
    text-align: left;
    white-space: nowrap;
  }

  .item:hover:not(:disabled) {
    background: var(--selected-bg);
    color: var(--selected-text);
  }

  .item:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -2px;
  }

  .item:disabled {
    color: var(--text-faint);
    cursor: default;
  }
</style>
