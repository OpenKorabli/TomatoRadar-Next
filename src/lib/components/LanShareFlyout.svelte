<script lang="ts">
  import type { LanShareStatus, Preferences } from '../api';
  import { formatClock, formatNumber } from '../format';
  import { t, tPlural, type Locale } from '../i18n';
  import { buildLanShareUrl } from '../lan-share';
  import {
    isValidLanSharePort,
    LAN_SHARE_PORT_MAX,
    LAN_SHARE_PORT_MIN,
  } from '../preferences';
  import { qrSvgPath } from '../qrcode';
  import Icon from './Icon.svelte';
  import Switch from './Switch.svelte';

  let {
    locale,
    preferences,
    status,
    busy,
    error,
    onClose,
    onToggleEnabled,
    onPortChange,
    onRotateToken,
    onRetry,
  }: {
    locale: Locale;
    preferences: Preferences;
    status: LanShareStatus | null;
    busy: boolean;
    error: string;
    onClose: () => void;
    onToggleEnabled: () => void;
    onPortChange: (port: number) => void;
    onRotateToken: () => void;
    onRetry: () => void;
  } = $props();

  let backButton: HTMLButtonElement | undefined = $state();
  let portInput: HTMLInputElement | undefined = $state();
  let portText = $state('');
  let portError = $state(false);
  let selectedIp = $state('');
  let copied = $state(false);
  let copyTimer: number | undefined;

  $effect(() => {
    backButton?.focus();
  });

  $effect(() => {
    portText = String(preferences.lanSharePort);
    portError = false;
  });

  $effect(() => {
    const list = status?.addresses ?? [];
    if (list.length === 0) {
      selectedIp = '';
      return;
    }
    if (!selectedIp || !list.some((item) => item.ip === selectedIp)) {
      selectedIp = (list.find((item) => item.isPrimary) ?? list[0]).ip;
    }
  });

  $effect(() => {
    return () => {
      if (copyTimer !== undefined) {
        clearTimeout(copyTimer);
      }
    };
  });

  const activePort = $derived(status?.boundPort ?? preferences.lanSharePort);
  const activeToken = $derived(status?.token ?? preferences.lanShareToken ?? '');
  const shareUrl = $derived(
    status?.running && selectedIp && activeToken
      ? buildLanShareUrl(selectedIp, activePort, activeToken)
      : '',
  );
  const qr = $derived.by(() => {
    if (!shareUrl) {
      return null;
    }
    try {
      return qrSvgPath(shareUrl, 4);
    } catch {
      return null;
    }
  });

  const activeClientsText = $derived.by(() => {
    const count = status?.activeClients ?? 0;
    if (count <= 0) {
      return t(locale, 'lanShare.statusWaiting');
    }
    return tPlural(
      locale,
      count,
      'lanShare.statusActiveClientsOne',
      'lanShare.statusActiveClients',
      { count: formatNumber(count, locale) },
    );
  });

  const lastSyncText = $derived.by(() => {
    const ms = status?.lastAccessMs ?? null;
    if (!ms) {
      return '';
    }
    return t(locale, 'lanShare.lastSync', {
      time: formatClock(new Date(ms), locale),
    });
  });

  function commitPort() {
    const parsed = /^\d+$/.test(portText.trim())
      ? Number(portText.trim())
      : Number.NaN;
    if (!isValidLanSharePort(parsed)) {
      portError = true;
      portText = String(preferences.lanSharePort);
      if (portInput) {
        portInput.value = portText;
      }
      return;
    }
    portError = false;
    onPortChange(parsed);
  }

  async function copyUrl() {
    if (!shareUrl) {
      return;
    }
    try {
      await navigator.clipboard.writeText(shareUrl);
      copied = true;
      if (copyTimer !== undefined) {
        clearTimeout(copyTimer);
      }
      copyTimer = window.setTimeout(() => {
        copied = false;
        copyTimer = undefined;
      }, 2000);
    } catch {
      // Clipboard may fail if unfocused; URL remains visible for manual copy.
    }
  }

  function onPanelKeydown(event: KeyboardEvent) {
    if (event.key !== 'Tab') {
      return;
    }
    const focusable = Array.from(
      event.currentTarget instanceof HTMLElement
        ? event.currentTarget.querySelectorAll<HTMLElement>(
            'button:not([disabled]), select:not([disabled]), input:not([disabled]), [tabindex]:not([tabindex="-1"])',
          )
        : [],
    ).filter(
      (element) => element.offsetParent !== null || element === backButton,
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

<div class="flyout-layer">
  <div class="overlay metro-overlay" role="presentation" onclick={onClose}></div>
  <div
    class="flyout metro-panel"
    role="dialog"
    tabindex="-1"
    aria-modal="true"
    aria-labelledby="lan-share-title"
    onkeydown={onPanelKeydown}
    data-testid="lan-share-flyout"
  >
    <header class="flyout-head">
      <button
        class="circle-back metro-circle-back"
        type="button"
        bind:this={backButton}
        onclick={onClose}
        aria-label={t(locale, 'lanShare.closeAria')}
        title={t(locale, 'lanShare.backTitle')}
        data-testid="lan-share-back"
      >
        <Icon name="back" size={18} />
      </button>
      <div class="head-copy">
        <h2 id="lan-share-title">{t(locale, 'lanShare.title')}</h2>
      </div>
    </header>

    <div class="flyout-body">
      <section class="group">
        <h3 class="metro-group-title">{t(locale, 'lanShare.qrSection')}</h3>
        <div class="line-setting">
          <span class="line-copy">
            {t(locale, 'lanShare.enableLabel')}
            <small>{t(locale, 'lanShare.enableHelp')}</small>
          </span>
          <Switch
            checked={preferences.lanShareEnabled}
            onToggle={onToggleEnabled}
            label={t(locale, 'lanShare.enableLabel')}
          />
        </div>

        {#if error || status?.error}
          <p class="warn" role="alert" data-testid="lan-share-error">
            {t(locale, 'lanShare.errorPrefix', {
              error: error || status?.error || '',
            })}
          </p>
          {#if preferences.lanShareEnabled}
            <div class="row-actions">
              <button
                type="button"
                class="metro-button metro-compact"
                disabled={busy}
                onclick={onRetry}
              >
                {t(locale, 'lanShare.retryStart')}
              </button>
            </div>
          {/if}
        {/if}

        {#if status?.running}
          <div class="status-panel" data-testid="lan-share-status">
            <div class="status-line">
              <span class="status-dot" aria-hidden="true"></span>
              <span>
                {t(locale, 'lanShare.statusRunning', {
                  port: String(activePort),
                })}
              </span>
            </div>
            {#if status.boundPort && status.boundPort !== status.preferredPort}
              <p class="warn">
                {t(locale, 'lanShare.statusFallbackPort', {
                  preferred: String(status.preferredPort),
                  bound: String(status.boundPort),
                })}
              </p>
            {/if}
            <div class="status-sub">
              <span>{activeClientsText}</span>
              {#if lastSyncText}
                <span>· {lastSyncText}</span>
              {/if}
            </div>
          </div>

          {#if (status.addresses ?? []).length > 0}
            <label class="field" for="lan-address-select">
              <span>{t(locale, 'lanShare.addressLabel')}</span>
              <select
                id="lan-address-select"
                class="metro-select"
                bind:value={selectedIp}
                data-testid="lan-address-select"
              >
                {#each status.addresses as addr (addr.ip)}
                  <option value={addr.ip}>
                    {addr.ip} — {addr.name}{addr.isVirtual
                      ? ` (${t(locale, 'lanShare.virtualTag')})`
                      : ''}
                  </option>
                {/each}
              </select>
            </label>

            {#if qr}
              <div class="qr-box">
                <div class="qr-frame">
                  <svg
                    class="qr-svg"
                    viewBox="0 0 {qr.viewBoxSize} {qr.viewBoxSize}"
                    role="img"
                    aria-label={t(locale, 'lanShare.qrAlt')}
                    data-testid="lan-share-qr"
                  >
                    <rect
                      x="0"
                      y="0"
                      width={qr.viewBoxSize}
                      height={qr.viewBoxSize}
                      fill="#ffffff"
                    />
                    <path d={qr.path} fill="#000000" />
                  </svg>
                </div>
              </div>
            {/if}

            {#if shareUrl}
              <div class="url-block">
                <span class="metro-label">{t(locale, 'lanShare.urlLabel')}</span>
                <p class="url-text" data-testid="lan-share-url">{shareUrl}</p>
                <div class="row-actions">
                  <button
                    type="button"
                    class="metro-button metro-primary metro-compact"
                    onclick={() => void copyUrl()}
                    data-testid="lan-share-copy"
                  >
                    <Icon name={copied ? 'check' : 'copy'} size={14} />
                    <span>
                      {copied
                        ? t(locale, 'lanShare.copied')
                        : t(locale, 'lanShare.copyUrl')}
                    </span>
                  </button>
                  <button
                    type="button"
                    class="metro-button metro-compact"
                    disabled={busy}
                    onclick={onRotateToken}
                    title={t(locale, 'lanShare.rotateTokenTitle')}
                    data-testid="lan-share-rotate"
                  >
                    {busy
                      ? t(locale, 'lanShare.rotating')
                      : t(locale, 'lanShare.rotateToken')}
                  </button>
                </div>
              </div>
            {/if}
          {:else}
            <p class="warn" data-testid="lan-share-no-address">
              {t(locale, 'lanShare.noAddress')}
            </p>
          {/if}

          <p class="help metro-help">{t(locale, 'lanShare.firewallHint')}</p>
        {:else if !preferences.lanShareEnabled}
          <p class="help metro-help">{t(locale, 'lanShare.statusStopped')}</p>
        {/if}
      </section>

      <section class="group">
        <h3 class="metro-group-title">{t(locale, 'lanShare.portSection')}</h3>
        <div class="line-setting">
          <label class="line-copy" for="lan-share-port">
            {t(locale, 'lanShare.portLabel')}
            <small>{t(locale, 'lanShare.portHelp')}</small>
          </label>
          <input
            id="lan-share-port"
            type="number"
            class="metro-input port-input"
            min={LAN_SHARE_PORT_MIN}
            max={LAN_SHARE_PORT_MAX}
            step="1"
            inputmode="numeric"
            value={portText}
            bind:this={portInput}
            disabled={busy}
            oninput={(event) =>
              (portText = (event.currentTarget as HTMLInputElement).value)}
            onchange={commitPort}
            data-testid="lan-share-port"
          />
        </div>
        {#if portError}
          <p class="warn" data-testid="lan-share-port-error">
            {t(locale, 'lanShare.portRange')}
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
    z-index: 25;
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

  .head-copy h2 {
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
    padding: 0 20px 22px;
    scrollbar-color: var(--scrollbar-thumb) var(--surface);
    scrollbar-width: thin;
  }

  .group {
    padding: 12px 0 11px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .group:last-child {
    border-bottom: 0;
  }

  .group .metro-group-title {
    margin: 0 0 8px;
  }

  .line-setting {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
    margin-top: 10px;
  }

  .line-copy {
    display: flex;
    flex-direction: column;
    gap: 2px;
    color: var(--text);
    font-size: 13px;
  }

  .line-copy small {
    color: var(--text-muted);
    font-size: 11.5px;
    line-height: 1.4;
  }

  .port-input {
    flex: none;
    width: 88px;
    font-variant-numeric: tabular-nums;
    text-align: right;
  }

  .status-panel {
    margin-top: 12px;
    padding: 9px 11px;
    border: 1px solid var(--border-subtle);
    background: var(--control-bg);
  }

  .status-line {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--text);
    font-size: 13px;
  }

  .status-dot {
    width: 8px;
    height: 8px;
    flex: none;
    border-radius: 50%;
    background: var(--status-ok);
  }

  .status-sub {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 4px;
    color: var(--text-muted);
    font-size: 11.5px;
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-top: 12px;
    color: var(--text-muted);
    font-size: 11.5px;
  }

  .qr-box {
    display: flex;
    justify-content: center;
    margin-top: 14px;
  }

  .qr-frame {
    padding: 10px;
    background: #ffffff;
    border: 1px solid var(--border);
  }

  .qr-svg {
    display: block;
    width: 196px;
    height: 196px;
    shape-rendering: crispEdges;
  }

  .url-block {
    margin-top: 12px;
  }

  .url-text {
    margin: 6px 0 0;
    padding: 8px 9px;
    border: 1px solid var(--border-subtle);
    background: var(--control-bg);
    color: var(--text-secondary);
    font-family: 'Cascadia Mono', 'Consolas', monospace;
    font-size: 12px;
    line-height: 1.45;
    overflow-wrap: anywhere;
    user-select: all;
  }

  .row-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 9px;
  }

  .help {
    margin: 10px 0 0;
  }

  .warn {
    margin: 8px 0 0;
    color: var(--warn-text);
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
      padding: 0 16px 18px;
    }
  }
</style>
