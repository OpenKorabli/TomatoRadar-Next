<script lang="ts">
  import { t, type Locale } from '../i18n';

  let {
    locale,
    trayAvailable,
    busy,
    error,
    onExit,
    onTray,
    onCancel,
  }: {
    locale: Locale;
    trayAvailable: boolean;
    busy: boolean;
    error: string;
    onExit: (remember: boolean) => void;
    onTray: (remember: boolean) => void;
    onCancel: () => void;
  } = $props();

  let dialog: HTMLDivElement | undefined = $state();
  let cancelButton: HTMLButtonElement | undefined = $state();
  let remember = $state(false);

  $effect(() => {
    cancelButton?.focus();
  });

  function focusable(): HTMLElement[] {
    if (!dialog) {
      return [];
    }
    return Array.from(
      dialog.querySelectorAll<HTMLElement>(
        'button:not([disabled]), input:not([disabled]), [href], [tabindex]:not([tabindex="-1"])',
      ),
    );
  }

  function onKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      event.preventDefault();
      if (!busy) {
        onCancel();
      }
      return;
    }
    if (event.key !== 'Tab') {
      return;
    }
    const items = focusable();
    if (items.length === 0) {
      return;
    }
    const first = items[0];
    const last = items[items.length - 1];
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
    aria-labelledby="close-title"
    aria-describedby="close-body"
    tabindex="-1"
    bind:this={dialog}
    onkeydown={onKeydown}
    data-testid="close-dialog"
  >
    <h2 id="close-title" class="metro-dialog-title" data-testid="close-title">{t(locale, 'close.title')}</h2>
    <p id="close-body" class="body metro-body">{t(locale, 'close.body')}</p>
    {#if !trayAvailable}
      <p class="warn" data-testid="close-tray-unavailable">
        {t(locale, 'close.trayUnavailable')}
      </p>
    {/if}
    {#if error}
      <p class="error" role="alert" data-testid="close-error">{error}</p>
    {/if}
    <div class="choices" role="group" aria-label={t(locale, 'close.aria')}>
      <button
        class="action exit metro-button metro-danger"
        type="button"
        disabled={busy}
        onclick={() => onExit(remember)}
        data-testid="close-exit"
      >
        {t(locale, 'close.exit')}
      </button>
      <button
        class="action tray metro-button metro-primary"
        type="button"
        disabled={busy || !trayAvailable}
        onclick={() => onTray(remember)}
        data-testid="close-tray"
      >
        {t(locale, 'close.tray')}
      </button>
    </div>
    <label class="remember">
      <input
        type="checkbox"
        class="metro-checkbox"
        bind:checked={remember}
        disabled={busy}
        data-testid="close-remember"
      />
      <span>{t(locale, 'close.remember')}</span>
    </label>
    <div class="actions metro-dialog-actions">
      <button
        class="action cancel metro-button"
        type="button"
        disabled={busy}
        bind:this={cancelButton}
        onclick={onCancel}
        data-testid="close-cancel"
      >
        {t(locale, 'close.cancel')}
      </button>
    </div>
  </div>
</div>

<style>
  .dialog-layer {
    position: fixed;
    inset: 0;
    z-index: 60;
    display: grid;
    place-items: center;
    padding: 18px;
  }

  .dialog {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 12px;
    width: min(430px, 100%);
    max-height: 100%;
    overflow: auto;
    padding: 20px 24px 18px;
  }

  .body {
    margin: 0;
  }

  .warn {
    margin: 0;
    color: var(--warn-text);
    font-size: 11.5px;
    line-height: 1.5;
  }

  .error {
    margin: 0;
    color: var(--danger-text);
    font-size: 11.5px;
    line-height: 1.5;
  }

  .choices {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    gap: 8px;
    margin-top: 4px;
  }

  .remember {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--text);
    font-size: 13px;
    line-height: 1.4;
    cursor: pointer;
  }

  .actions {
    margin-top: 2px;
  }

  @media (max-width: 1000px) {
    .dialog {
      width: min(390px, 100%);
      padding: 16px 18px 14px;
    }
  }
</style>
