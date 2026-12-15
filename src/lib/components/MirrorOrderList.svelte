<script lang="ts">
  import type { Mirror } from '../api';
  import { mirrorMessageKey } from '../game-text-manager';
  import { t, type Locale } from '../i18n';

  let {
    locale,
    order,
    testidPrefix,
    disabled = false,
    readonly = false,
    onMove,
  }: {
    locale: Locale;
    order: readonly Mirror[];
    testidPrefix: string;
    disabled?: boolean;
    readonly?: boolean;
    onMove?: (mirror: Mirror, direction: -1 | 1) => void;
  } = $props();
</script>

<ol
  class="mirror-list"
  aria-label={t(locale, 'gameText.mirrorOrderAria')}
  data-testid={`${testidPrefix}-list`}
>
  {#each order as mirror, index (mirror)}
    {@const name = t(locale, mirrorMessageKey(mirror))}
    <li
      class="mirror-item"
      data-mirror={mirror}
      data-testid={`${testidPrefix}-item-${mirror}`}
    >
      <span class="mirror-rank" aria-hidden="true">{index + 1}</span>
      <span
        class="mirror-name"
        data-testid={`${testidPrefix}-name-${mirror}`}
      >
        {name}
      </span>
      {#if !readonly}
        <span class="mirror-actions">
          <button
            type="button"
            class="mini metro-button metro-compact"
            disabled={disabled || index <= 0}
            aria-label={t(locale, 'gameText.moveUp', { source: name })}
            title={t(locale, 'gameText.moveUp', { source: name })}
            onclick={() => onMove?.(mirror, -1)}
            data-testid={`${testidPrefix}-up-${mirror}`}
          >
            ↑
          </button>
          <button
            type="button"
            class="mini metro-button metro-compact"
            disabled={disabled || index >= order.length - 1}
            aria-label={t(locale, 'gameText.moveDown', { source: name })}
            title={t(locale, 'gameText.moveDown', { source: name })}
            onclick={() => onMove?.(mirror, 1)}
            data-testid={`${testidPrefix}-down-${mirror}`}
          >
            ↓
          </button>
        </span>
      {/if}
    </li>
  {/each}
</ol>

<style>
  .mirror-list {
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: 4px;
    margin: 0;
    padding: 0;
    min-width: 0;
  }

  .mirror-item {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 7px;
    min-width: 0;
    padding: 4px 7px;
    border: 1px solid var(--border-subtle);
    background: var(--surface);
  }

  .mirror-rank {
    flex: none;
    min-width: 14px;
    color: var(--text-muted);
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
    text-align: right;
  }

  .mirror-name {
    flex: 1 1 90px;
    min-width: 0;
    color: var(--text);
    font-size: 13px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }

  .mirror-actions {
    display: flex;
    align-items: center;
    flex: 0 1 auto;
    flex-wrap: wrap;
    gap: 4px;
    min-width: 0;
    margin-left: auto;
  }

  .mini.metro-button {
    min-width: 28px;
    padding-left: 8px;
    padding-right: 8px;
  }
</style>
