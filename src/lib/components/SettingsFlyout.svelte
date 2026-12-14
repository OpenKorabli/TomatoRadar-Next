<script lang="ts">
  import type {
    CatalogInfo,
    CatalogNotice,
    Client,
    Language,
    Preferences,
    Region,
    Theme,
  } from '../api';
  import {
    clientLabel,
    formatNumber,
    regionLabel,
  } from '../format';
  import { localizeError } from '../errors';
  import { isValidStableBattles } from '../preferences';
  import {
    LANGUAGE_ENDONYMS,
    LOCALES,
    t,
    tPlural,
    type Locale,
  } from '../i18n';
  import { normalizeWgRegion } from '../region.js';
  import Icon from './Icon.svelte';
  import Switch from './Switch.svelte';

  let {
    preferences,
    locale,
    effectiveRegion,
    statsClient,
    detectedClient,
    monitoringClient,
    hasRoster,
    catalogInfos,
    catalogBusy,
    catalogErrors,
    catalogNotices,
    onClose,
    onSelectClient,
    onSelectRegion,
    onToggleAutoRegion,
    onPickDirectory,
    onClearDirectory,
    onToggleMonitor,
    onRequestNetwork,
    onDisableNetwork,
    onToggleCatalogUpdates,
    onUpdateCatalog,
    onToggleFade,
    onStableBattles,
    onSelectTheme,
    onSelectLanguage,
  }: {
    preferences: Preferences;
    locale: Locale;
    effectiveRegion: Region;
    statsClient: Client;
    detectedClient: Client | null;
    monitoringClient: Client;
    hasRoster: boolean;
    catalogInfos: Partial<Record<Client, CatalogInfo>>;
    catalogBusy: Partial<Record<Client, boolean>>;
    catalogErrors: Partial<Record<Client, string>>;
    catalogNotices: Partial<Record<Client, CatalogNotice>>;
    onClose: () => void;
    onSelectClient: (client: Client) => void;
    onSelectRegion: (region: Region) => void;
    onToggleAutoRegion: () => void;
    onPickDirectory: () => void;
    onClearDirectory: () => void;
    onToggleMonitor: () => void;
    onRequestNetwork: () => void;
    onDisableNetwork: () => void;
    onToggleCatalogUpdates: () => void;
    onUpdateCatalog: (client: Client) => void;
    onToggleFade: () => void;
    onStableBattles: (kind: 'account' | 'ship', value: number) => void;
    onSelectTheme: (theme: Theme) => void;
    onSelectLanguage: (language: Language) => void;
  } = $props();

  let backButton: HTMLButtonElement | undefined = $state();
  let accountInput: HTMLInputElement | undefined = $state();
  let shipInput: HTMLInputElement | undefined = $state();
  let accountText = $state('');
  let shipText = $state('');
  let stableError = $state(false);

  $effect(() => {
    backButton?.focus();
  });

  $effect(() => {
    accountText = String(preferences.accountStableBattles);
    shipText = String(preferences.shipStableBattles);
    stableError = false;
  });

  function selectRegion(event: Event) {
    onSelectRegion((event.currentTarget as HTMLSelectElement).value as Region);
  }

  function selectLanguage(event: Event) {
    onSelectLanguage(
      (event.currentTarget as HTMLSelectElement).value as Language,
    );
  }

  function sourceLabel(info: CatalogInfo): string {
    return info.source === 'cache'
      ? t(locale, 'settings.catalogSourceCache')
      : t(locale, 'settings.catalogSourceBundled');
  }

  function noticeText(notice: CatalogNotice): string {
    return notice.kind === 'current'
      ? t(locale, 'settings.catalogCurrent', { version: notice.version })
      : t(locale, 'settings.catalogUpdated', {
          version: notice.version,
          date: notice.date ?? '',
        });
  }

  function commitStable(kind: 'account' | 'ship') {
    const raw = kind === 'account' ? accountText : shipText;
    const parsed = /^\d+$/.test(raw.trim()) ? Number(raw.trim()) : Number.NaN;
    if (!isValidStableBattles(parsed)) {
      stableError = true;
      if (kind === 'account') {
        accountText = String(preferences.accountStableBattles);
        if (accountInput) {
          accountInput.value = accountText;
        }
      } else {
        shipText = String(preferences.shipStableBattles);
        if (shipInput) {
          shipInput.value = shipText;
        }
      }
      return;
    }
    stableError = false;
    onStableBattles(kind, parsed);
  }

  function onPanelKeydown(event: KeyboardEvent) {
    if (event.key !== 'Tab') {
      return;
    }
    const focusable = Array.from(
      event.currentTarget instanceof HTMLElement
        ? event.currentTarget.querySelectorAll<HTMLElement>(
            'button:not([disabled]), select:not([disabled]), [tabindex]:not([tabindex="-1"])',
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

  const catalogClients: Client[] = ['wargaming', 'lesta'];
</script>

<div class="flyout-layer">
  <div class="overlay" role="presentation" onclick={onClose}></div>
  <div
    class="flyout"
    role="dialog"
    tabindex="-1"
    aria-modal="true"
    aria-labelledby="settings-title"
    onkeydown={onPanelKeydown}
    data-testid="settings"
  >
    <header class="flyout-head">
      <button
        class="circle-back"
        type="button"
        bind:this={backButton}
        onclick={onClose}
        aria-label={t(locale, 'settings.closeAria')}
        title={t(locale, 'settings.backTitle')}
        data-testid="settings-back"
      >
        <Icon name="back" size={18} />
      </button>
      <div class="head-copy">
        <h2 id="settings-title">{t(locale, 'settings.title')}</h2>
      </div>
      <div class="head-actions">
        <div
          class="theme-switch"
          role="group"
          aria-label={t(locale, 'settings.themeAria')}
          data-testid="theme-control"
        >
          <button
            type="button"
            class:active={preferences.theme === 'dark'}
            aria-pressed={preferences.theme === 'dark'}
            onclick={() => onSelectTheme('dark')}
            data-testid="theme-dark"
          >
            {t(locale, 'settings.themeDark')}
          </button>
          <button
            type="button"
            class:active={preferences.theme === 'light'}
            aria-pressed={preferences.theme === 'light'}
            onclick={() => onSelectTheme('light')}
            data-testid="theme-light"
          >
            {t(locale, 'settings.themeLight')}
          </button>
        </div>
      </div>
    </header>

    <div class="flyout-body">
      <section class="group" data-testid="language-section">
        <h3>{t(locale, 'settings.language')}</h3>
        <select
          class="language-select"
          value={preferences.language}
          onchange={selectLanguage}
          aria-label={t(locale, 'language.aria')}
          data-testid="language-select"
        >
          <option value="auto">{t(locale, 'language.auto')}</option>
          {#each LOCALES as code (code)}
            <option value={code}>{LANGUAGE_ENDONYMS[code]}</option>
          {/each}
        </select>
      </section>

      <section class="group" data-testid="directory-section">
        <h3>{t(locale, 'settings.gameDirectory')}</h3>
        <p class="path" title={preferences.gameRoot ?? ''}>
          {preferences.gameRoot ?? t(locale, 'settings.noDirectory')}
        </p>
        <div class="row-actions">
          <button
            class="flat-action"
            type="button"
            onclick={onPickDirectory}
            data-testid="pick-directory"
          >{t(locale, 'settings.chooseDirectory')}</button>
          <button
            class="flat-action"
            type="button"
            onclick={onClearDirectory}
            disabled={!preferences.gameRoot}
          >
            {t(locale, 'settings.clear')}
          </button>
        </div>
        <div class="line-setting">
          <span class="line-copy">
            {t(locale, 'settings.monitor')}
            <small
              >{preferences.gameRoot
                ? t(locale, 'settings.monitorHint')
                : t(locale, 'settings.monitorNeedsDirectory')}</small
            >
          </span>
          <Switch
            checked={preferences.monitorEnabled}
            onToggle={onToggleMonitor}
            label={t(locale, 'settings.monitor')}
          />
        </div>
      </section>

      <section class="group" data-testid="client-section">
        <h3>{t(locale, 'settings.detectedClient')}</h3>
        <div class="subhead" data-testid="client-auto-heading">{t(locale, 'settings.autoDetect')}</div>
        <p class="fixed-value" data-testid="detected-client">
          {detectedClient
            ? clientLabel(detectedClient)
            : t(locale, 'settings.detectionUnknown')}
        </p>
        <div class="subhead" data-testid="client-manual-heading">{t(locale, 'settings.manualSelect')}</div>
        <div
          class="choice"
          role="group"
          aria-label={t(locale, 'settings.manualSelect')}
        >
          <button
            type="button"
            class:active={preferences.client === 'wargaming'}
            aria-pressed={preferences.client === 'wargaming'}
            onclick={() => onSelectClient('wargaming')}
            data-testid="client-wargaming"
          >
            World of Warships
          </button>
          <button
            type="button"
            class:active={preferences.client === 'lesta'}
            aria-pressed={preferences.client === 'lesta'}
            onclick={() => onSelectClient('lesta')}
            data-testid="client-lesta"
          >
            Мир кораблей
          </button>
        </div>
        <p class="help">{t(locale, 'settings.manualHelp')}</p>
        {#if hasRoster && statsClient !== monitoringClient}
          <p class="warn">
            {t(locale, 'settings.clientMismatch', {
              client: clientLabel(statsClient),
            })}
          </p>
        {/if}
      </section>

      <section class="group" data-testid="network-section">
        <h3>{t(locale, 'settings.network')}</h3>
        <div class="line-setting">
          <span class="line-copy">
            {preferences.networkEnabled
              ? t(locale, 'settings.networkOn')
              : t(locale, 'settings.networkOff')}
          </span>
          <Switch
            checked={preferences.networkEnabled}
            onToggle={() =>
              preferences.networkEnabled ? onDisableNetwork() : onRequestNetwork()}
            label={t(locale, 'settings.network')}
          />
        </div>
        <p class="help">{t(locale, 'settings.networkHelp')}</p>
      </section>

      <section class="group" data-testid="region-section">
        <h3>{t(locale, 'settings.region')}</h3>
        <div class="line-setting">
          <span class="line-copy">
            {t(locale, 'settings.autoDetect')}
            <small>{t(locale, 'settings.regionAutoHelp')}</small>
          </span>
          <Switch
            checked={preferences.autoRegion}
            onToggle={onToggleAutoRegion}
            label={t(locale, 'settings.autoDetect')}
          />
        </div>
        <p class="fixed-value effective" data-testid="effective-region">
          {t(locale, 'settings.regionEffective', {
            region: regionLabel(effectiveRegion, locale),
          })}
        </p>
        {#if statsClient !== 'lesta'}
          <label class="field">
            <span data-testid="region-manual-label">{t(locale, 'settings.manualSelect')}</span>
            <select
              value={normalizeWgRegion(preferences.region)}
              onchange={selectRegion}
              aria-label={t(locale, 'settings.manualSelect')}
              data-testid="region-select"
            >
              <option value="asia">{regionLabel('asia', locale)}</option>
              <option value="eu">{regionLabel('eu', locale)}</option>
              <option value="na">{regionLabel('na', locale)}</option>
            </select>
          </label>
        {/if}
        <p class="help">{t(locale, 'settings.regionManualHelp')}</p>
      </section>

      <section class="group" data-testid="ratings-section">
        <h3>{t(locale, 'settings.ratings')}</h3>
        <div class="line-setting">
          <span class="line-copy">
            {t(locale, 'settings.fadeByBattles')}
            <small>{t(locale, 'settings.fadeByBattlesHelp')}</small>
          </span>
          <Switch
            checked={preferences.fadeByBattles}
            onToggle={onToggleFade}
            label={t(locale, 'settings.fadeByBattles')}
          />
        </div>
        <div class="stable-fields">
          <label class="stable-field">
            <span>{t(locale, 'settings.accountStable')}</span>
            <input
              type="number"
              min="1"
              max="1000000"
              step="1"
              inputmode="numeric"
              value={accountText}
              bind:this={accountInput}
              disabled={!preferences.fadeByBattles}
              oninput={(event) =>
                (accountText = (event.currentTarget as HTMLInputElement).value)}
              onchange={() => commitStable('account')}
              data-testid="stable-account"
            />
          </label>
          <label class="stable-field">
            <span>{t(locale, 'settings.shipStable')}</span>
            <input
              type="number"
              min="1"
              max="1000000"
              step="1"
              inputmode="numeric"
              value={shipText}
              bind:this={shipInput}
              disabled={!preferences.fadeByBattles}
              oninput={(event) =>
                (shipText = (event.currentTarget as HTMLInputElement).value)}
              onchange={() => commitStable('ship')}
              data-testid="stable-ship"
            />
          </label>
        </div>
        {#if stableError}
          <p class="warn" data-testid="stable-error"
            >{t(locale, 'settings.stableRange')}</p
          >
        {/if}
      </section>

      <section class="group" data-testid="catalog-section">
        <h3>{t(locale, 'settings.catalog')}</h3>
        {#each catalogClients as client (client)}
          {@const info = catalogInfos[client]}
          <div class="catalog-row" data-testid="catalog-{client}">
            <span class="catalog-client"
              >{client === 'wargaming' ? 'WoWs' : 'MK'}</span
            >
            <span class="catalog-meta">
              {#if info}
                {info.version} · {info.date} · {tPlural(
                  locale,
                  info.count,
                  'settings.catalogCountOne',
                  'settings.catalogCount',
                  {
                    count: formatNumber(info.count, locale),
                  },
                )} · {sourceLabel(info)}
              {:else}
                {t(locale, 'settings.catalogLoading')}
              {/if}
            </span>
            <button
              class="catalog-update"
              type="button"
              onclick={() => onUpdateCatalog(client)}
              disabled={catalogBusy[client] === true}
              data-testid="catalog-update-{client}"
            >
              {catalogBusy[client]
                ? t(locale, 'settings.catalogUpdating')
                : t(locale, 'settings.catalogUpdate')}
            </button>
          </div>
          {#if catalogNotices[client]}
            <p class="catalog-ok">{noticeText(catalogNotices[client])}</p>
          {/if}
          {#if catalogErrors[client]}
            <p class="catalog-error">
              {localizeError(locale, catalogErrors[client], 'catalogNetwork')}
            </p>
          {/if}
        {/each}
        <div class="line-setting">
          <span class="line-copy">
            {t(locale, 'settings.catalogAutoUpdate')}
          </span>
          <Switch
            checked={preferences.catalogUpdates}
            onToggle={onToggleCatalogUpdates}
            label={t(locale, 'settings.catalogAutoLabel')}
          />
        </div>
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
    background: var(--surface);
    border-left: 1px solid var(--border);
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

  .head-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-left: auto;
  }

  .theme-switch {
    display: flex;
    flex: none;
  }

  .theme-switch button {
    height: 26px;
    padding: 0 9px;
    border: 1px solid var(--metro-block-bg);
    background: var(--metro-block-bg);
    color: var(--metro-block-text);
    font: inherit;
    font-size: 10.5px;
    letter-spacing: 0.04em;
    cursor: pointer;
  }

  .theme-switch button + button {
    border-left: 0;
  }

  .theme-switch button:hover {
    border-color: var(--metro-accent);
    background: var(--metro-accent);
    color: var(--metro-on-accent);
  }

  .theme-switch button.active,
  .theme-switch button:focus,
  .theme-switch button:focus-visible {
    border-color: var(--metro-accent);
    background: var(--metro-accent);
    color: var(--metro-on-accent);
  }

  .theme-switch button:active {
    border-color: var(--metro-accent-pressed);
    background: var(--metro-accent-pressed);
  }

  .theme-switch button:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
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

  .group h3 {
    margin: 0 0 8px;
    color: var(--text);
    font-family: 'Segoe UI Semibold', 'Microsoft YaHei UI', sans-serif;
    font-size: 13px;
    font-weight: 600;
    letter-spacing: 0.1em;
  }

  .choice {
    display: grid;
    grid-template-columns: 1fr 1fr;
  }

  .choice button {
    height: 32px;
    padding: 0 8px;
    border: 1px solid var(--metro-block-bg);
    background: var(--metro-block-bg);
    color: var(--metro-block-text);
    font: inherit;
    font-size: 11px;
    cursor: pointer;
  }

  .choice button + button {
    border-left: 0;
  }

  .choice button:hover,
  .choice button.active,
  .choice button:focus,
  .choice button:focus-visible {
    border-color: var(--metro-accent);
    background: var(--metro-accent);
    color: var(--metro-on-accent);
  }

  .choice button:active {
    border-color: var(--metro-accent-pressed);
    background: var(--metro-accent-pressed);
  }

  .choice button:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 2px;
  }

  .field {
    display: flex;
    align-items: center;
    gap: 10px;
    color: var(--text-muted);
    font-size: 11px;
  }

  .field select {
    flex: 1;
    height: 30px;
    padding: 0 7px;
    border: 1px solid var(--metro-accent);
    background: var(--metro-accent);
    color: var(--metro-on-accent);
    font: inherit;
    font-size: 11px;
  }

  .field select option {
    background: var(--control-bg);
    color: var(--text);
  }

  .field select option:hover,
  .field select option:focus,
  .field select option:checked {
    background: var(--metro-accent);
    color: var(--metro-on-accent);
  }

  .field select:hover,
  .language-select:hover {
    border-color: var(--metro-accent-hover);
    background: var(--metro-accent-hover);
  }

  .field select:active,
  .language-select:active {
    border-color: var(--metro-accent-pressed);
    background: var(--metro-accent-pressed);
  }

  .field select:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .language-select {
    width: 100%;
    height: 32px;
    padding: 0 7px;
    border: 1px solid var(--metro-accent);
    background: var(--metro-accent);
    color: var(--metro-on-accent);
    font: inherit;
    font-size: 12px;
  }

  .language-select option {
    background: var(--control-bg);
    color: var(--text);
  }

  .language-select option:hover,
  .language-select option:focus,
  .language-select option:checked {
    background: var(--metro-accent);
    color: var(--metro-on-accent);
  }

  .language-select:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .fixed-value {
    margin: 0;
    padding: 8px 10px;
    border: 1px solid var(--control-border);
    color: var(--text-secondary);
    font-size: 11px;
  }

  .fixed-value.effective {
    margin-top: 10px;
  }

  .subhead {
    margin-top: 12px;
    color: var(--text);
    font-size: 11.5px;
  }

  .help {
    margin: 6px 0 0;
    color: var(--text-muted);
    font-size: 10.5px;
    line-height: 1.55;
  }

  .warn {
    margin: 8px 0 0;
    color: var(--warn-text);
    font-size: 10.5px;
  }

  .path {
    margin: 0;
    padding: 8px 9px;
    border: 1px solid var(--border-subtle);
    background: var(--control-bg);
    color: var(--text-secondary);
    font-family: 'Cascadia Mono', 'Consolas', monospace;
    font-size: 10.5px;
    line-height: 1.5;
    overflow-wrap: anywhere;
  }

  .row-actions {
    display: flex;
    gap: 8px;
    margin-top: 9px;
  }

  .flat-action {
    height: 27px;
    padding: 0 12px;
    border: 1px solid var(--control-border);
    background: transparent;
    color: var(--text-secondary);
    font: inherit;
    font-size: 10.5px;
    cursor: pointer;
  }

  .flat-action:hover:not(:disabled) {
    border-color: var(--text);
    background: var(--surface-hover);
  }

  .flat-action:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 2px;
  }

  .flat-action:disabled {
    opacity: 0.4;
    cursor: not-allowed;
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
    font-size: 12px;
  }

  .line-copy small {
    color: var(--text-muted);
    font-size: 10px;
  }

  .stable-fields {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    gap: 10px;
    margin-top: 10px;
  }

  .stable-field {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
    color: var(--text-muted);
    font-size: 10.5px;
  }

  .stable-field input {
    width: 100%;
    height: 29px;
    padding: 0 7px;
    border: 1px solid var(--control-border);
    background: var(--control-bg);
    color: var(--text);
    font: inherit;
    font-size: 11px;
    font-variant-numeric: tabular-nums;
  }

  .stable-field input:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .stable-field input:disabled {
    opacity: 0.55;
  }

  .catalog-row {
    display: grid;
    grid-template-columns: 26px minmax(0, 1fr) auto;
    align-items: center;
    gap: 8px;
    min-height: 30px;
    border-top: 1px solid var(--border-subtle);
    font-size: 10.5px;
  }

  .catalog-row:first-of-type {
    border-top: 0;
  }

  .catalog-client {
    color: var(--text);
    font-weight: 600;
    letter-spacing: 0.08em;
  }

  .catalog-meta {
    overflow: hidden;
    color: var(--text-secondary);
    font-variant-numeric: tabular-nums;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .catalog-update {
    height: 25px;
    padding: 0 10px;
    border: 1px solid var(--selected-border);
    background: transparent;
    color: var(--selected-text);
    font: inherit;
    font-size: 10.5px;
    cursor: pointer;
  }

  .catalog-update:hover:not(:disabled) {
    border-color: var(--selected-border);
    background: var(--selected-bg);
  }

  .catalog-update:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 2px;
  }

  .catalog-update:disabled {
    opacity: 0.5;
    cursor: wait;
  }

  .catalog-ok {
    margin: 5px 0 0;
    color: var(--success-text);
    font-size: 10px;
  }

  .catalog-error {
    margin: 5px 0 0;
    color: var(--danger-text);
    font-size: 10px;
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
