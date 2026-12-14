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
  <div class="overlay" role="presentation"></div>
  <div
    class="dialog"
    role="dialog"
    aria-modal="true"
    aria-labelledby="region-title"
    tabindex="-1"
    bind:this={dialog}
    onkeydown={onKeydown}
    data-testid="region-dialog"
  >
    <h2 id="region-title">{t(locale, 'regionDialog.title')}</h2>
    <p class="client">{clientLabel(client)}</p>
    <p class="body">{t(locale, 'regionDialog.body')}</p>
    <div
      class="options"
      role="radiogroup"
      aria-label={t(locale, 'regionDialog.aria')}
    >
      {#each REGIONS as region, index (region)}
        <button
          type="button"
          class="option"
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
    <div class="actions">
      <button
        type="button"
        class="action"
        onclick={onCancel}
        data-testid="region-cancel"
      >
        {t(locale, 'regionDialog.cancel')}
      </button>
      <button
        type="button"
        class="action primary"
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

  .overlay {
    position: absolute;
    inset: 0;
    background: var(--overlay);
  }

  .dialog {
    position: relative;
    width: min(430px, 100%);
    max-height: 100%;
    overflow: auto;
    padding: 20px 22px 18px;
    border: 1px solid var(--border);
    background: var(--surface);
    color: var(--text);
    box-shadow: 0 18px 60px rgba(0, 0, 0, 0.4);
  }

  h2 {
    margin: 0;
    color: var(--text);
    font-family: 'Segoe UI Light', 'Microsoft YaHei Light', 'Microsoft YaHei', sans-serif;
    font-size: 24px;
    font-weight: 300;
    letter-spacing: 0.05em;
    line-height: 1.2;
  }

  .client {
    margin: 4px 0 0;
    color: var(--text-muted);
    font-size: 10.5px;
    letter-spacing: 0.05em;
  }

  .body {
    margin: 10px 0 12px;
    color: var(--text-secondary);
    font-size: 11.5px;
    line-height: 1.55;
  }

  .options {
    display: grid;
    gap: 6px;
  }

  .option {
    min-height: 38px;
    padding: 0 14px;
    border: 1px solid var(--metro-block-bg);
    background: var(--metro-block-bg);
    color: var(--metro-block-text);
    font: inherit;
    font-size: 12.5px;
    text-align: left;
    cursor: pointer;
  }

  .option:hover,
  .option:focus,
  .option:focus-visible,
  .option[aria-checked='true'] {
    border-color: var(--metro-accent);
    background: var(--metro-accent);
    color: var(--metro-on-accent);
  }

  .option:active {
    border-color: var(--metro-accent-pressed);
    background: var(--metro-accent-pressed);
  }

  .option:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 2px;
  }

  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 14px;
  }

  .action {
    min-width: 88px;
    height: 32px;
    padding: 0 14px;
    border: 1px solid var(--control-border);
    background: transparent;
    color: var(--text-secondary);
    font: inherit;
    font-size: 11.5px;
    cursor: pointer;
  }

  .action:hover {
    border-color: var(--text);
    background: var(--surface-hover);
  }

  .action.primary {
    border-color: var(--metro-accent);
    background: var(--metro-accent);
    color: var(--metro-on-accent);
  }

  .action.primary:hover {
    border-color: var(--metro-accent-hover);
    background: var(--metro-accent-hover);
  }

  .action.primary:active {
    border-color: var(--metro-accent-pressed);
    background: var(--metro-accent-pressed);
  }

  .action:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 2px;
  }
</style>
