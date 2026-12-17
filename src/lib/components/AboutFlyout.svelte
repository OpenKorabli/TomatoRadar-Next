<script lang="ts">
  import { t, type Locale } from '../i18n';
  import {
    canCheckUpdate,
    canInstallUpdate,
    updateErrorKey,
    type UpdateView,
  } from '../update';
  import type { TransferProgress } from '../progress';
  import {
    ABOUT_LINK_URLS,
    type AboutLink,
    type FeedbackSite,
  } from '../feedback';
  import Icon from './Icon.svelte';
  import ProgressBar from './ProgressBar.svelte';
  import Switch from './Switch.svelte';

  let {
    locale,
    version,
    storeManaged,
    update,
    progress,
    autoCheckUpdates,
    onCheckUpdate,
    onInstallUpdate,
    onToggleAutoCheck,
    onOpenFeedback,
    onOpenAboutLink,
    onClose,
  }: {
    locale: Locale;
    version: string | null;
    storeManaged: boolean | null;
    update: UpdateView;
    progress: TransferProgress | null;
    autoCheckUpdates: boolean;
    onCheckUpdate: () => void;
    onInstallUpdate: () => void;
    onToggleAutoCheck: () => void;
    onOpenFeedback: (site: FeedbackSite) => Promise<void>;
    onOpenAboutLink: (link: AboutLink) => Promise<void>;
    onClose: () => void;
  } = $props();

  let backButton: HTMLButtonElement | undefined = $state();
  let feedbackBusy = $state<FeedbackSite | null>(null);
  let feedbackError = $state(false);
  let sourceLinkBusy = $state<AboutLink | null>(null);
  let sourceLinkError = $state(false);

  const upstreamCreditParts = $derived.by(() => {
    const text = t(locale, 'about.creditsUpstream');
    const token = 'ApeRadar';
    const index = text.indexOf(token);
    if (index === -1) {
      return { before: text, link: '', after: '' };
    }
    return {
      before: text.slice(0, index),
      link: token,
      after: text.slice(index + token.length),
    };
  });

  const FEEDBACK_ITEMS: readonly {
    site: FeedbackSite;
    label:
      | 'about.feedbackIssues'
      | 'about.feedbackDiscord'
      | 'about.feedbackQq';
  }[] = [
    { site: 'issues', label: 'about.feedbackIssues' },
    { site: 'discord', label: 'about.feedbackDiscord' },
    { site: 'qq', label: 'about.feedbackQq' },
  ];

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

  async function openFeedbackSite(site: FeedbackSite) {
    if (feedbackBusy !== null) {
      return;
    }
    feedbackBusy = site;
    feedbackError = false;
    try {
      await onOpenFeedback(site);
    } catch {
      feedbackError = true;
    } finally {
      feedbackBusy = null;
    }
  }

  async function openSourceLink(link: AboutLink) {
    if (sourceLinkBusy !== null) {
      return;
    }
    sourceLinkBusy = link;
    sourceLinkError = false;
    try {
      await onOpenAboutLink(link);
    } catch {
      sourceLinkError = true;
    } finally {
      sourceLinkBusy = null;
    }
  }
</script>

<div class="flyout-layer">
  <div class="overlay metro-overlay" role="presentation" onclick={onClose}></div>
  <div
    class="flyout metro-panel"
    role="dialog"
    tabindex="-1"
    aria-modal="true"
    aria-labelledby="about-title"
    onkeydown={onPanelKeydown}
    data-testid="about"
  >
    <header class="flyout-head">
      <button
        class="circle-back metro-circle-back"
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
          {#if locale === 'zh-CN' || locale === 'zh-TW'}<span>Tomato Radar</span>{/if}
        </h3>
        <p class="version" data-testid="about-version">
          {t(locale, 'about.version', { version: version ?? '—' })}
        </p>
      </div>

      <p class="purpose">{t(locale, 'about.purpose')}</p>

      {#if storeManaged}
        <p class="purpose" data-testid="store-updates">{t(locale, 'update.store')}</p>
      {:else if storeManaged === false}
        <section class="group update-group" data-testid="update-section">
          <h4 class="metro-group-title">{t(locale, 'update.title')}</h4>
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
              {#if update.installing}
                <div class="update-progress">
                  <ProgressBar
                    {locale}
                    label={t(locale, 'update.installing')}
                    {progress}
                    testid="update-progress"
                  />
                </div>
              {/if}
              <div class="update-actions">
                <button
                  class="update-install metro-button metro-primary"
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
                  class="update-later metro-button"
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
              class="update-check metro-button"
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
      {/if}

      <section
        class="group feedback-section"
        data-testid="feedback-section"
      >
        <h4 class="metro-group-title">{t(locale, 'about.feedback')}</h4>
        <p class="feedback-help">{t(locale, 'about.feedbackHelp')}</p>
        <div class="feedback-actions">
          {#each FEEDBACK_ITEMS as item (item.site)}
            <button
              class="feedback-link metro-button"
              type="button"
              disabled={feedbackBusy !== null}
              onclick={() => void openFeedbackSite(item.site)}
              aria-label={`${t(locale, item.label)} — ${t(locale, 'about.feedbackOpenHint')}`}
              title={t(locale, 'about.feedbackOpenHint')}
              data-testid={`feedback-${item.site}`}
            >
              <span>{t(locale, item.label)}</span>
              <span class="feedback-arrow" aria-hidden="true">↗</span>
            </button>
          {/each}
        </div>
        {#if feedbackError}
          <p class="feedback-error" role="alert" data-testid="feedback-error">
            {t(locale, 'about.feedbackError')}
          </p>
        {/if}
      </section>

      <section class="group">
        <h4 class="metro-group-title">{t(locale, 'about.sources')}</h4>
        <p class="repo">{t(locale, 'about.repo')}</p>
        <p class="repo-url">
          <button
            class="metro-link"
            type="button"
            disabled={sourceLinkBusy !== null}
            onclick={() => void openSourceLink('repo')}
            aria-label={`${ABOUT_LINK_URLS.repo} — ${t(locale, 'about.feedbackOpenHint')}`}
            title={t(locale, 'about.feedbackOpenHint')}
            data-testid="about-repo-link"
          >{ABOUT_LINK_URLS.repo}</button>
        </p>
        <p class="credit license" data-testid="about-license">{t(locale, 'about.license')}</p>
        <p class="credit">
          {#if upstreamCreditParts.link}
            {upstreamCreditParts.before}<button
              class="metro-link"
              type="button"
              disabled={sourceLinkBusy !== null}
              onclick={() => void openSourceLink('aperadar')}
              aria-label={`ApeRadar — ${t(locale, 'about.feedbackOpenHint')}`}
              title={`${ABOUT_LINK_URLS.aperadar} — ${t(locale, 'about.feedbackOpenHint')}`}
              data-testid="about-aperadar-link"
            >{upstreamCreditParts.link}</button>{upstreamCreditParts.after}
          {:else}
            {upstreamCreditParts.before}
          {/if}
        </p>
        {#if sourceLinkError}
          <p class="feedback-error" role="alert" data-testid="about-link-error">
            {t(locale, 'about.feedbackError')}
          </p>
        {/if}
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
  }

  .flyout-head {
    display: flex;
    align-items: center;
    gap: 14px;
    flex: none;
    padding: 15px 20px 11px;
    border-bottom: 1px solid var(--border-subtle);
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
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
    letter-spacing: 0.05em;
  }

  .purpose {
    margin: 22px 0 0;
    color: var(--text-secondary);
    font-size: 13px;
    line-height: 1.75;
  }

  .group {
    margin-top: 24px;
    padding-top: 16px;
    border-top: 1px solid var(--border-subtle);
  }

  .group .metro-group-title {
    margin: 0 0 9px;
  }

  .repo {
    margin: 0;
    color: var(--text-muted);
    font-size: 11.5px;
    letter-spacing: 0.05em;
  }

  .repo-url {
    margin: 3px 0 0;
    font-family: 'Cascadia Mono', 'Consolas', monospace;
    font-size: 11.5px;
    line-height: 1.5;
    overflow-wrap: anywhere;
    user-select: text;
  }

  .credit {
    margin: 12px 0 0;
    color: var(--text-muted);
    font-size: 11.5px;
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
    font-size: 13px;
  }

  .update-status {
    margin: 0;
    color: var(--text-secondary);
    font-size: 13px;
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
    font-size: 11.5px;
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
    font-size: 13px;
    line-height: 1.55;
    overflow-wrap: anywhere;
    white-space: pre-wrap;
    user-select: text;
  }

  .update-warning {
    margin: 0;
    color: var(--warn-text);
    font-size: 11.5px;
    line-height: 1.5;
  }

  .update-progress {
    display: flex;
    min-width: 0;
  }

  .update-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .update-error {
    margin: 0;
    color: var(--danger-text);
    font-size: 11.5px;
    line-height: 1.5;
  }

  .feedback-help {
    margin: 0;
    color: var(--text-secondary);
    font-size: 13px;
    line-height: 1.55;
  }

  .feedback-actions {
    display: grid;
    gap: 6px;
    margin-top: 10px;
  }

  .feedback-actions .feedback-link {
    justify-content: space-between;
    line-height: 1.35;
    text-align: left;
  }

  .feedback-arrow {
    flex: none;
    font-size: 13px;
    line-height: 1;
  }

  .feedback-error {
    margin: 8px 0 0;
    color: var(--danger-text);
    font-size: 11.5px;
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
