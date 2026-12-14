<script lang="ts">
  import { t, type Locale } from '../i18n';
  import {
    canCheckUpdate,
    canInstallUpdate,
    updateErrorKey,
    type UpdateView,
  } from '../update';
  import Icon from './Icon.svelte';
  import Switch from './Switch.svelte';

  let {
    locale,
    version,
    update,
    autoCheckUpdates,
    onCheckUpdate,
    onInstallUpdate,
    onToggleAutoCheck,
    onClose,
  }: {
    locale: Locale;
    version: string | null;
    update: UpdateView;
    autoCheckUpdates: boolean;
    onCheckUpdate: () => void;
    onInstallUpdate: () => void;
    onToggleAutoCheck: () => void;
    onClose: () => void;
  } = $props();

  let backButton: HTMLButtonElement | undefined = $state();

  $effect(() => {
    backButton?.focus();
  });

  function onPanelKeydown(event: KeyboardEvent) {
    if (event.key !== 'Tab') {
      return;
    }
    const focusable = Array.from(
      event.currentTarget instanceof HTMLElement
        ? event.currentTarget.querySelectorAll<HTMLElement>(
            'button:not([disabled]), [href], [tabindex]:not([tabindex="-1"])',
          )
        : [],
    ).filter((element) => element.offsetParent !== null || element === backButton);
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

<div class="flyout-layer">
  <div class="overlay" role="presentation" onclick={onClose}></div>
  <div
    class="flyout"
    role="dialog"
    tabindex="-1"
    aria-modal="true"
    aria-labelledby="about-title"
    onkeydown={onPanelKeydown}
    data-testid="about"
  >
    <header class="flyout-head">
      <button
        class="circle-back"
        type="button"
        bind:this={backButton}
        onclick={onClose}
        aria-label={t(locale, 'about.closeAria')}
        title={t(locale, 'settings.backTitle')}
        data-testid="about-back"
      >
        <Icon name="back" size={18} />
      </button>
      <h2 id="about-title">{t(locale, 'about.title')}</h2>
    </header>

    <div class="flyout-body">
      <div class="identity">
        <h3>
          {t(locale, 'app.name')}
          {#if locale === 'zh-CN' || locale === 'zh-TW'}<span>TomatoRadar</span>{/if}
        </h3>
        <p class="version" data-testid="about-version">
          {t(locale, 'about.version', { version: version ?? '—' })}
        </p>
      </div>

      <p class="purpose">{t(locale, 'about.purpose')}</p>

      <section class="group update-group" data-testid="update-section">
        <h4>{t(locale, 'update.title')}</h4>
        <div class="line-setting" data-testid="update-auto">
          <span class="line-copy">{t(locale, 'update.autoCheck')}</span>
          <Switch
            checked={autoCheckUpdates}
            onToggle={onToggleAutoCheck}
            label={t(locale, 'update.autoCheck')}
          />
        </div>
        <p
          class="update-status"
          data-testid="update-status"
          data-phase={update.phase}
        >
          {#if update.checking}
            {t(locale, 'update.checking')}
          {:else if update.phase === 'unconfigured'}
            {t(locale, 'update.unconfigured')}
          {:else if update.phase === 'current'}
            {t(locale, 'update.current')}
          {:else if update.phase === 'available' && update.version}
            {t(locale, 'update.available', { version: update.version })}
          {:else}
            {t(locale, 'update.idle')}
          {/if}
        </p>
        {#if update.phase === 'available' && update.version}
          <div class="update-offer" data-testid="update-offer">
            {#if update.notes}
              <p class="update-notes-title">{t(locale, 'update.notes')}</p>
              <p class="update-notes">{update.notes}</p>
            {/if}
            <p class="update-warning">{t(locale, 'update.installWarning')}</p>
            <div class="update-actions">
              <button
                class="update-install"
                type="button"
                onclick={onInstallUpdate}
                disabled={!canInstallUpdate(update)}
                aria-label={t(locale, 'update.installAria', {
                  version: update.version,
                })}
                data-testid="update-install"
              >
                {update.installing
                  ? t(locale, 'update.installing')
                  : t(locale, 'update.install')}
              </button>
              <button
                class="update-later"
                type="button"
                onclick={onClose}
                disabled={update.installing}
                data-testid="update-later"
              >
                {t(locale, 'update.later')}
              </button>
            </div>
          </div>
        {/if}
        <div class="update-footer">
          <button
            class="update-check"
            type="button"
            onclick={onCheckUpdate}
            disabled={!canCheckUpdate(update)}
            data-testid="update-check"
          >
            {update.checking
              ? t(locale, 'update.checking')
              : t(locale, 'update.check')}
          </button>
        </div>
        {#if update.error}
          <p class="update-error" role="alert" data-testid="update-error">
            {t(locale, updateErrorKey(update.error.code, update.error.kind))}
          </p>
        {/if}
      </section>

      <section class="group">
        <h4>{t(locale, 'about.sources')}</h4>
        <p class="repo">{t(locale, 'about.repo')}</p>
        <p class="repo-url">https://github.com/OpenKorabli/TomatoRadar-Next</p>
        <p class="credit license" data-testid="about-license">{t(locale, 'about.license')}</p>
        <p class="credit">{t(locale, 'about.creditsUpstream')}</p>
      </section>
    </div>
  </div>
</div>

<style>
  .flyout-layer {
    position: fixed;
    inset: var(--titlebar-height) 0 0;
    z-index: 20;
  }

  .overlay {
    position: absolute;
    inset: 0;
    background: var(--overlay);
  }

  .flyout {
    position: absolute;
    top: 0;
    right: 0;
    bottom: 0;
    display: flex;
    flex-direction: column;
    width: 430px;
    max-width: 94vw;
    border-left: 1px solid var(--border);
    background: var(--surface);
    color: var(--text);
  }

  .flyout-head {
    display: flex;
    align-items: center;
    gap: 14px;
    flex: none;
    padding: 15px 20px 11px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .circle-back {
    display: grid;
    place-items: center;
    flex: none;
    width: 34px;
    height: 34px;
    padding: 0;
    border: 1.5px solid var(--border-strong);
    border-radius: 50%;
    background: transparent;
    color: var(--text);
    cursor: pointer;
  }

  .circle-back:hover {
    border-color: var(--text);
    background: var(--surface-hover);
  }

  .circle-back:active {
    background: var(--surface-active);
  }

  .circle-back:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 3px;
  }

  .flyout-head h2 {
    margin: 0;
    color: var(--text);
    font-family: 'Segoe UI Light', 'Microsoft YaHei Light', 'Microsoft YaHei', sans-serif;
    font-size: clamp(22px, 2.4vw, 28px);
    font-weight: 300;
    letter-spacing: 0.08em;
    line-height: 1.1;
  }

  .flyout-body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 22px 20px 26px;
    scrollbar-color: var(--scrollbar-thumb) var(--surface);
    scrollbar-width: thin;
  }

  .identity h3 {
    margin: 0;
    color: var(--text);
    font-family: 'Segoe UI Light', 'Microsoft YaHei Light', 'Microsoft YaHei', sans-serif;
    font-size: 30px;
    font-weight: 300;
    letter-spacing: 0.05em;
    line-height: 1.15;
  }

  .identity h3 span {
    display: block;
    margin-top: 3px;
    color: var(--ally-text);
    font-size: 15px;
    letter-spacing: 0.16em;
  }

  .version {
    margin: 8px 0 0;
    color: var(--text-muted);
    font-size: 11px;
    font-variant-numeric: tabular-nums;
    letter-spacing: 0.05em;
  }

  .purpose {
    margin: 22px 0 0;
    color: var(--text-secondary);
    font-size: 12px;
    line-height: 1.75;
  }

  .group {
    margin-top: 24px;
    padding-top: 16px;
    border-top: 1px solid var(--border-subtle);
  }

  .group h4 {
    margin: 0 0 9px;
    color: var(--text);
    font-family: 'Segoe UI Semibold', 'Microsoft YaHei UI', sans-serif;
    font-size: 13px;
    font-weight: 600;
    letter-spacing: 0.1em;
  }

  .repo {
    margin: 0;
    color: var(--text-muted);
    font-size: 10.5px;
    letter-spacing: 0.05em;
  }

  .repo-url {
    margin: 3px 0 0;
    color: var(--info);
    font-family: 'Cascadia Mono', 'Consolas', monospace;
    font-size: 10.5px;
    overflow-wrap: anywhere;
    user-select: text;
  }

  .credit {
    margin: 12px 0 0;
    color: var(--text-muted);
    font-size: 10.5px;
    line-height: 1.65;
  }

  .update-group {
    display: flex;
    flex-direction: column;
    gap: 9px;
  }

  .line-setting {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
  }

  .line-copy {
    color: var(--text);
    font-size: 12px;
  }

  .update-status {
    margin: 0;
    color: var(--text-secondary);
    font-size: 11.5px;
    line-height: 1.5;
  }

  .update-status[data-phase='available'] {
    color: var(--info);
  }

  .update-offer {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .update-notes-title {
    margin: 0;
    color: var(--text-muted);
    font-size: 10px;
    letter-spacing: 0.08em;
  }

  .update-notes {
    max-height: 140px;
    margin: 0;
    padding: 8px 9px;
    overflow-y: auto;
    border: 1px solid var(--border-subtle);
    background: var(--control-bg);
    color: var(--text-secondary);
    font-size: 10.5px;
    line-height: 1.55;
    overflow-wrap: anywhere;
    white-space: pre-wrap;
    user-select: text;
  }

  .update-warning {
    margin: 0;
    color: var(--warn-text);
    font-size: 10.5px;
    line-height: 1.5;
  }

  .update-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .update-install {
    height: 32px;
    padding: 0 14px;
    border: 1px solid var(--selected-border);
    background: var(--selected-bg);
    color: var(--selected-text);
    font: inherit;
    font-size: 11px;
    cursor: pointer;
  }

  .update-install:hover:not(:disabled) {
    background: var(--selected-bg-hover);
  }

  .update-install:disabled {
    opacity: 0.55;
    cursor: wait;
  }

  .update-later {
    height: 32px;
    padding: 0 14px;
    border: 1px solid var(--control-border);
    background: transparent;
    color: var(--text);
    font: inherit;
    font-size: 11px;
    cursor: pointer;
  }

  .update-later:hover:not(:disabled) {
    border-color: var(--text);
    background: var(--surface-hover);
  }

  .update-later:disabled {
    opacity: 0.55;
    cursor: default;
  }

  .update-check {
    height: 30px;
    padding: 0 12px;
    border: 1px solid var(--selected-border);
    background: transparent;
    color: var(--selected-text);
    font: inherit;
    font-size: 11px;
    cursor: pointer;
  }

  .update-check:hover:not(:disabled) {
    background: var(--selected-bg);
  }

  .update-check:disabled {
    opacity: 0.55;
    cursor: wait;
  }

  .update-install:focus-visible,
  .update-later:focus-visible,
  .update-check:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 2px;
  }

  .update-error {
    margin: 0;
    color: var(--danger-text);
    font-size: 10.5px;
    line-height: 1.5;
  }

  @media (max-width: 1000px) {
    .flyout {
      width: 390px;
    }

    .flyout-head {
      padding: 14px 16px 10px;
    }

    .flyout-body {
      padding: 18px 16px 22px;
    }

    .identity h3 {
      font-size: 26px;
    }
  }
</style>
