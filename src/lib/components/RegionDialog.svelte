<script lang="ts">
  import type { Client, Region } from '../api';
  import { clientLabel, regionLabel } from '../format';
  import { t, type Locale } from '../i18n';

  let {
    locale,
    client,
    selected,
    onSelect,
    onCancel,
    onConfirm,
  }: {
    locale: Locale;
    client: Client;
    selected: Region;
    onSelect: (region: Region) => void;
    onCancel: () => void;
    onConfirm: () => void;
  } = $props();

  const REGIONS: Region[] = ['asia', 'na', 'eu'];

  let dialog: HTMLDivElement | undefined = $state();

  $effect(() => {
    const active = dialog?.querySelector<HTMLElement>(
      '[data-region-option][aria-checked="true"]',
    );
    active?.focus();
  });

  function move(event: KeyboardEvent, index: number) {
    let step = 0;
    if (event.key === 'ArrowDown' || event.key === 'ArrowRight') {
      step = 1;
    } else if (event.key === 'ArrowUp' || event.key === 'ArrowLeft') {
      step = -1;
    } else if (event.key === 'Home') {
      step = -index;
    } else if (event.key === 'End') {
      step = REGIONS.length - 1 - index;
    } else {
      return;
    }
    event.preventDefault();
    const next = REGIONS[(index + step + REGIONS.length) % REGIONS.length];
    onSelect(next);
    const option = dialog?.querySelector<HTMLElement>(
      `[data-region-option="${next}"]`,
    );
    option?.focus();
  }

  function onKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      event.preventDefault();
      onCancel();
      return;
    }
    if (event.key !== 'Tab' || !dialog) {
      return;
    }
    const focusable = Array.from(
      dialog.querySelectorAll<HTMLElement>('button:not([disabled])'),
    );
    if (focusable.length === 0) {
      return;
    }
    const first = focusable[0];
    const last = focusable[focusable.length - 1];
    if (event.shiftKey && document.activeElement === first) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && document.activeElement === last) {
      event.preventDefault();
      first.focus();
    }
  }
</script>

<div class="dialog-layer">
  <div class="overlay metro-overlay" role="presentation"></div>
  <div
    class="dialog metro-dialog"
    role="dialog"
    aria-modal="true"
    aria-labelledby="region-title"
    tabindex="-1"
    bind:this={dialog}
    onkeydown={onKeydown}
    data-testid="region-dialog"
  >
    <h2 id="region-title" class="metro-dialog-title">{t(locale, 'regionDialog.title')}</h2>
    <p class="client metro-help">{clientLabel(client)}</p>
    <p class="body metro-body">{t(locale, 'regionDialog.body')}</p>
    <div
      class="options"
      role="radiogroup"
      aria-label={t(locale, 'regionDialog.aria')}
    >
      {#each REGIONS as region, index (region)}
        <button
          type="button"
          class="option metro-choice"
          role="radio"
          aria-checked={selected === region}
          data-region-option={region}
          data-testid={`region-${region}`}
          onclick={() => onSelect(region)}
          onkeydown={(event) => move(event, index)}
        >
          {regionLabel(region, locale)}
        </button>
      {/each}
    </div>
    <div class="actions metro-dialog-actions">
      <button
        type="button"
        class="action metro-button"
        onclick={onCancel}
        data-testid="region-cancel"
      >
        {t(locale, 'regionDialog.cancel')}
      </button>
      <button
        type="button"
        class="action primary metro-button metro-primary"
        onclick={onConfirm}
        data-testid="region-confirm"
      >
        {t(locale, 'regionDialog.confirm')}
      </button>
    </div>
  </div>
</div>

<style>
  .dialog-layer {
    position: fixed;
    inset: var(--titlebar-height) 0 0;
    z-index: 24;
    display: grid;
    place-items: center;
    padding: 18px;
  }

  .dialog {
    position: relative;
    width: min(430px, 100%);
    max-height: 100%;
    overflow: auto;
    padding: 20px 24px 18px;
  }

  .client {
    margin: 4px 0 0;
    letter-spacing: 0.05em;
  }

  .body {
    margin: 10px 0 12px;
  }

  .options {
    display: grid;
    gap: 4px;
  }

  .options .option {
    min-height: 44px;
    padding: 10px 14px;
    justify-content: flex-start;
    text-align: left;
  }

  .actions {
    margin-top: 14px;
  }
</style>
