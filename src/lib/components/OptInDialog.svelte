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
  <div class="overlay metro-overlay" role="presentation" onclick={onCancel}></div>
  <div
    class="band metro-panel"
    role="dialog"
    tabindex="-1"
    aria-modal="true"
    aria-labelledby="optin-title"
    data-testid="optin"
  >
    <div class="band-text">
      <h2 id="optin-title" class="metro-dialog-title">{t(locale, 'optin.title')}</h2>
      <p>
        {t(locale, 'optin.body', { region: regionLabel(region, locale) })}
      </p>
      {#if error}
        <p class="band-error" role="alert">{error}</p>
      {/if}
    </div>
    <div class="band-actions metro-dialog-actions">
      <button
        class="ghost metro-button"
        type="button"
        bind:this={cancelButton}
        onclick={onCancel}
        disabled={busy}
        data-testid="optin-cancel"
      >
        {t(locale, 'optin.cancel')}
      </button>
      <button
        class="primary metro-button metro-primary"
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

  .band {
    position: absolute;
    right: 0;
    bottom: 0;
    left: 0;
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    gap: 32px;
    padding: 22px max(30px, 6vw) 24px;
    border-top: 4px solid var(--info);
  }

  .band h2 {
    margin: 0 0 8px;
  }

  .band-text {
    min-width: 0;
    max-width: 760px;
  }

  .band-text p {
    margin: 0 0 6px;
    color: var(--text-secondary);
    font-size: 13px;
    line-height: 1.6;
  }

  .band-text .band-error {
    margin-top: 10px;
    padding-left: 10px;
    border-left: 3px solid var(--error-border);
    color: var(--error-text);
  }

  .band-actions {
    flex: none;
  }

  @media (max-width: 1000px) {
    .band {
      flex-direction: column;
      align-items: flex-start;
      gap: 18px;
      padding: 22px 24px 24px;
    }

    .band-actions {
      align-self: stretch;
    }
  }
</style>
