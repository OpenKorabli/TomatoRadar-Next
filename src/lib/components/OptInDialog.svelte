<script lang="ts">
  import type { Region } from '../api';
  import { regionLabel } from '../format';
  import { t, type Locale } from '../i18n';

  let {
    locale,
    region,
    busy,
    error,
    onCancel,
    onConfirm,
  }: {
    locale: Locale;
    region: Region;
    busy: boolean;
    error: string;
    onCancel: () => void;
    onConfirm: () => void;
  } = $props();

  let cancelButton: HTMLButtonElement | undefined = $state();

  $effect(() => {
    cancelButton?.focus();
  });
</script>

<div class="band-layer">
  <div class="overlay" role="presentation" onclick={onCancel}></div>
  <div
    class="band"
    role="dialog"
    tabindex="-1"
    aria-modal="true"
    aria-labelledby="optin-title"
    data-testid="optin"
  >
    <div class="band-text">
      <h2 id="optin-title">{t(locale, 'optin.title')}</h2>
      <p>
        {t(locale, 'optin.body', { region: regionLabel(region, locale) })}
      </p>
      {#if error}
        <p class="band-error" role="alert">{error}</p>
      {/if}
    </div>
    <div class="band-actions">
      <button
        class="ghost"
        type="button"
        bind:this={cancelButton}
        onclick={onCancel}
        disabled={busy}
        data-testid="optin-cancel"
      >
        {t(locale, 'optin.cancel')}
      </button>
      <button
        class="primary"
        type="button"
        onclick={onConfirm}
        disabled={busy}
        data-testid="optin-confirm"
      >
        {busy ? t(locale, 'optin.busy') : t(locale, 'optin.confirm')}
      </button>
    </div>
  </div>
</div>

<style>
  .band-layer {
    position: fixed;
    inset: var(--titlebar-height) 0 0;
    z-index: 30;
  }

  .overlay {
    position: absolute;
    inset: 0;
    background: var(--overlay);
  }

  .band {
    position: absolute;
    right: 0;
    bottom: 0;
    left: 0;
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    gap: 32px;
    padding: 26px max(30px, 6vw) 28px;
    background: var(--surface);
    border-top: 4px solid var(--info);
    color: var(--text);
  }

  h2 {
    margin: 0 0 8px;
    color: var(--text);
    font-family: 'Segoe UI Light', 'Microsoft YaHei Light', 'Microsoft YaHei', sans-serif;
    font-size: 30px;
    font-weight: 300;
    letter-spacing: 0.05em;
  }

  .band-text {
    min-width: 0;
    max-width: 760px;
  }

  .band-text p {
    margin: 0 0 6px;
    color: var(--text-secondary);
    font-size: 11.5px;
    line-height: 1.65;
  }

  .band-error {
    margin-top: 10px !important;
    padding-left: 10px;
    border-left: 3px solid var(--error-border);
    color: var(--error-text) !important;
  }

  .band-actions {
    display: flex;
    flex: none;
    gap: 10px;
  }

  .band-actions button {
    height: 38px;
    padding: 0 20px;
    border: 1px solid;
    font: inherit;
    font-size: 12px;
    letter-spacing: 0.04em;
    cursor: pointer;
  }

  .ghost {
    border-color: var(--control-border);
    background: transparent;
    color: var(--text);
  }

  .ghost:hover:not(:disabled) {
    border-color: var(--text);
    background: var(--surface-hover);
  }

  .primary {
    border-color: var(--selected-border);
    background: var(--selected-bg);
    color: var(--selected-text);
  }

  .primary:hover:not(:disabled) {
    background: var(--selected-bg-hover);
  }

  .band-actions button:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 3px;
  }

  .band-actions button:disabled {
    opacity: 0.55;
    cursor: wait;
  }

  @media (max-width: 1000px) {
    .band {
      flex-direction: column;
      align-items: flex-start;
      gap: 18px;
      padding: 22px 24px 24px;
    }

    h2 {
      font-size: 24px;
    }

    .band-actions {
      align-self: stretch;
      justify-content: flex-end;
    }
  }
</style>
