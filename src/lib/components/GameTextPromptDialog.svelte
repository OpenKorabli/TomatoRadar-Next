<script lang="ts">
  import { t, type Locale } from '../i18n';
  import { gameTextErrorMessageKey } from '../game-text-manager';
  import type { TransferProgress } from '../progress';
  import ProgressBar from './ProgressBar.svelte';

  let {
    locale,
    languageName,
    busy,
    error,
    progress,
    onDownload,
    onLater,
    onDontAsk,
  }: {
    locale: Locale;
    languageName: string;
    busy: boolean;
    error: string;
    progress: TransferProgress | null;
    onDownload: () => void;
    onLater: () => void;
    onDontAsk: () => void;
  } = $props();

  let dialog: HTMLDivElement | undefined = $state();
  let downloadButton: HTMLButtonElement | undefined = $state();

  $effect(() => {
    downloadButton?.focus();
  });

  function onKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      if (!busy) {
        onLater();
      }
      return;
    }
    if (event.key !== 'Tab' || !dialog) {
      return;
    }
    const focusable = Array.from(
      dialog.querySelectorAll<HTMLButtonElement>('button:not([disabled])'),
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

<div class="prompt-layer">
  <div class="overlay metro-overlay" role="presentation"></div>
  <div
    class="prompt metro-dialog"
    role="alertdialog"
    aria-modal="true"
    aria-labelledby="game-text-prompt-title"
    aria-describedby="game-text-prompt-body"
    tabindex="-1"
    bind:this={dialog}
    onkeydown={onKeydown}
    data-testid="game-text-prompt"
  >
    <h2 id="game-text-prompt-title" class="metro-dialog-title">{t(locale, 'gameText.promptTitle')}</h2>
    <p id="game-text-prompt-body" class="body metro-body">
      {t(locale, 'gameText.promptBody', { language: languageName })}
    </p>
    {#if error}
      <p class="error" role="alert" data-testid="game-text-prompt-error">
        {t(locale, gameTextErrorMessageKey(error))}
      </p>
    {/if}
    {#if busy}
      <div class="download-progress">
        <ProgressBar
          {locale}
          label={t(locale, 'gameText.downloading')}
          {progress}
          testid="game-text-prompt-progress"
        />
      </div>
    {/if}
    <div class="actions metro-dialog-actions">
      <button
        type="button"
        class="primary metro-button metro-primary"
        bind:this={downloadButton}
        onclick={onDownload}
        disabled={busy}
        data-testid="game-text-prompt-download"
      >
        {busy
          ? t(locale, 'gameText.downloading')
          : t(locale, 'gameText.promptDownload')}
      </button>
      <button
        type="button"
        class="metro-button"
        onclick={onLater}
        disabled={busy}
        data-testid="game-text-prompt-later"
      >
        {t(locale, 'gameText.promptLater')}
      </button>
      <button
        type="button"
        class="metro-button"
        onclick={onDontAsk}
        disabled={busy}
        data-testid="game-text-prompt-dismiss"
      >
        {t(locale, 'gameText.promptDontAsk')}
      </button>
    </div>
  </div>
</div>

<style>
  .prompt-layer {
    position: fixed;
    inset: var(--titlebar-height) 0 0;
    z-index: 40;
    display: grid;
    place-items: center;
    padding: 20px;
  }

  .prompt {
    position: relative;
    width: min(430px, 92vw);
    max-height: 100%;
    overflow: auto;
    padding: 20px 24px 18px;
  }

  .prompt h2 {
    margin: 0 0 8px;
  }

  .body {
    margin: 0;
  }

  .error {
    margin: 9px 0 0;
    color: var(--danger-text);
    font-size: 11.5px;
    line-height: 1.5;
  }

  .download-progress {
    margin-top: 12px;
  }

  .actions {
    margin-top: 16px;
  }
</style>
