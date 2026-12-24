<script lang="ts">
  import type {
    CatalogInfo,
    CatalogNotice,
    Client,
    CloseBehavior,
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
  import {
    isValidStableBattles,
    isValidStatsRetryCount,
    STATS_RETRY_MAX,
    STATS_RETRY_MIN,
  } from '../preferences';
  import {
    LANGUAGE_ENDONYMS,
    LOCALES,
    t,
    tPlural,
    type Locale,
  } from '../i18n';
  import { normalizeWgRegion } from '../region.js';
  import type { TransferProgress } from '../progress';
  import Icon from './Icon.svelte';
  import ProgressBar from './ProgressBar.svelte';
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
    catalogProgress,
    onClose,
    onSelectClient,
    onSelectRegion,
    onToggleAutoRegion,
    onPickDirectory,
    onClearDirectory,
    onToggleMonitor,
    onRequestNetwork,
    onDisableNetwork,
    onStatsRetryCount,
    onToggleLanShare,
    onOpenLanShare,
    onToggleCatalogUpdates,
    onUpdateCatalog,
    onToggleFade,
    onTogglePreferGameShipNames,
    onOpenGameText,
    onStableBattles,
    onSelectTheme,
    onSelectLanguage,
    onSelectGameLanguage,
    onSelectCloseBehavior,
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
    catalogProgress: Partial<Record<Client, TransferProgress>>;
    onClose: () => void;
    onSelectClient: (client: Client) => void;
    onSelectRegion: (region: Region) => void;
    onToggleAutoRegion: () => void;
    onPickDirectory: () => void;
    onClearDirectory: () => void;
    onToggleMonitor: () => void;
    onRequestNetwork: () => void;
    onDisableNetwork: () => void;
    onStatsRetryCount: (value: number) => void;
    onToggleLanShare: () => void;
    onOpenLanShare: () => void;
    onToggleCatalogUpdates: () => void;
    onUpdateCatalog: (client: Client) => void;
    onToggleFade: () => void;
    onTogglePreferGameShipNames: () => void;
    onOpenGameText: () => void;
    onStableBattles: (kind: 'account' | 'ship', value: number) => void;
    onSelectTheme: (theme: Theme) => void;
    onSelectLanguage: (language: Language) => void;
    onSelectGameLanguage: (language: Language) => void;
    onSelectCloseBehavior: (behavior: CloseBehavior) => void;
  } = $props();

  let backButton: HTMLButtonElement | undefined = $state();
  let accountInput: HTMLInputElement | undefined = $state();
  let shipInput: HTMLInputElement | undefined = $state();
  let retryInput: HTMLInputElement | undefined = $state();
  let accountText = $state('');
  let shipText = $state('');
  let retryText = $state('');
  let stableError = $state(false);
  let retryError = $state(false);

  $effect(() => {
    backButton?.focus();
  });

  $effect(() => {
    accountText = String(preferences.accountStableBattles);
    shipText = String(preferences.shipStableBattles);
    stableError = false;
  });

  $effect(() => {
    retryText = String(preferences.statsRetryCount);
    retryError = false;
  });

  function selectRegion(event: Event) {
    onSelectRegion((event.currentTarget as HTMLSelectElement).value as Region);
  }

  function selectLanguage(event: Event) {
    onSelectLanguage(
      (event.currentTarget as HTMLSelectElement).value as Language,
    );
  }

  function selectGameLanguage(event: Event) {
    onSelectGameLanguage(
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

  function commitStatsRetry() {
    const parsed = /^\d+$/.test(retryText.trim())
      ? Number(retryText.trim())
      : Number.NaN;
    if (!isValidStatsRetryCount(parsed)) {
      retryError = true;
      retryText = String(preferences.statsRetryCount);
      if (retryInput) {
        retryInput.value = retryText;
      }
      return;
    }
    retryError = false;
    onStatsRetryCount(parsed);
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
  <div class="overlay metro-overlay" role="presentation" onclick={onClose}></div>
  <div
    class="flyout metro-panel"
    role="dialog"
    tabindex="-1"
    aria-modal="true"
    aria-labelledby="settings-title"
    onkeydown={onPanelKeydown}
    data-testid="settings"
  >
    <header class="flyout-head">
      <button
        class="circle-back metro-circle-back"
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
            class="metro-choice metro-compact"
            class:active={preferences.theme === 'dark'}
            aria-pressed={preferences.theme === 'dark'}
            onclick={() => onSelectTheme('dark')}
            data-testid="theme-dark"
          >
            {t(locale, 'settings.themeDark')}
          </button>
          <button
            type="button"
            class="metro-choice metro-compact"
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
        <div class="language-pair">
          <div class="language-field">
            <h3 class="language-label metro-label" data-testid="interface-language-label">
              {t(locale, 'settings.language')}
            </h3>
            <select
              class="language-select metro-select"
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
          </div>
          <div class="language-field">
            <h3 class="language-label metro-label" data-testid="game-language-label">
              {t(locale, 'settings.gameLanguage')}
            </h3>
            <select
              class="language-select metro-select"
              value={preferences.gameLanguage}
              onchange={selectGameLanguage}
              aria-label={t(locale, 'settings.gameLanguage')}
              data-testid="game-language-select"
            >
              <option value="auto">{t(locale, 'language.gameAuto')}</option>
              {#each LOCALES as code (code)}
                <option value={code}>{LANGUAGE_ENDONYMS[code]}</option>
              {/each}
            </select>
          </div>
        </div>
        <div class="row-actions">
          <button
            class="metro-button"
            type="button"
            onclick={onOpenGameText}
            data-testid="game-text-manage"
          >
            {t(locale, 'settings.gameTextManage')}
          </button>
        </div>
        <div
          class="line-setting"
          data-testid="prefer-game-ship-names"
        >
          <span class="line-copy">
            {t(locale, 'settings.preferGameShipNames')}
            <small>{t(locale, 'settings.preferGameShipNamesHelp')}</small>
          </span>
          <Switch
            checked={preferences.preferGameShipNames}
            onToggle={onTogglePreferGameShipNames}
            label={t(locale, 'settings.preferGameShipNamesLabel')}
          />
        </div>
      </section>

      <section class="group" data-testid="close-section">
        <h3 class="metro-group-title">{t(locale, 'settings.closeBehavior')}</h3>
        <div
          class="choice three"
          role="group"
          aria-label={t(locale, 'settings.closeBehaviorAria')}
        >
          <button
            type="button"
            class="metro-choice"
            class:active={preferences.closeBehavior === 'ask'}
            aria-pressed={preferences.closeBehavior === 'ask'}
            onclick={() => onSelectCloseBehavior('ask')}
            data-testid="close-behavior-ask"
          >
            {t(locale, 'settings.closeAsk')}
          </button>
          <button
            type="button"
            class="metro-choice"
            class:active={preferences.closeBehavior === 'tray'}
            aria-pressed={preferences.closeBehavior === 'tray'}
            onclick={() => onSelectCloseBehavior('tray')}
            data-testid="close-behavior-tray"
          >
            {t(locale, 'settings.closeTray')}
          </button>
          <button
            type="button"
            class="metro-choice"
            class:active={preferences.closeBehavior === 'exit'}
            aria-pressed={preferences.closeBehavior === 'exit'}
            onclick={() => onSelectCloseBehavior('exit')}
            data-testid="close-behavior-exit"
          >
            {t(locale, 'settings.closeExit')}
          </button>
        </div>
        <p class="help metro-help">{t(locale, 'settings.closeBehaviorHelp')}</p>
      </section>

      <section class="group" data-testid="directory-section">
        <h3 class="metro-group-title">{t(locale, 'settings.gameDirectory')}</h3>
        <p class="path" title={preferences.gameRoot ?? ''}>
          {preferences.gameRoot ?? t(locale, 'settings.noDirectory')}
        </p>
        <div class="row-actions">
          <button
            class="metro-button"
            type="button"
            onclick={onPickDirectory}
            data-testid="pick-directory"
          >{t(locale, 'settings.chooseDirectory')}</button>
          <button
            class="metro-button metro-danger"
            type="button"
            onclick={onClearDirectory}
            disabled={!preferences.gameRoot}
            data-testid="clear-directory"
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
        <h3 class="metro-group-title">{t(locale, 'settings.detectedClient')}</h3>
        <div class="subhead metro-label" data-testid="client-auto-heading">{t(locale, 'settings.autoDetect')}</div>
        <p class="fixed-value" data-testid="detected-client">
          {detectedClient
            ? clientLabel(detectedClient)
            : t(locale, 'settings.detectionUnknown')}
        </p>
        <div class="subhead metro-label" data-testid="client-manual-heading">{t(locale, 'settings.manualSelect')}</div>
        <div
          class="choice"
          role="group"
          aria-label={t(locale, 'settings.manualSelect')}
        >
          <button
            type="button"
            class="metro-choice"
            class:active={preferences.client === 'wargaming'}
            aria-pressed={preferences.client === 'wargaming'}
            onclick={() => onSelectClient('wargaming')}
            data-testid="client-wargaming"
          >
            World of Warships
          </button>
          <button
            type="button"
            class="metro-choice"
            class:active={preferences.client === 'lesta'}
            aria-pressed={preferences.client === 'lesta'}
            onclick={() => onSelectClient('lesta')}
            data-testid="client-lesta"
          >
            Мир кораблей
          </button>
        </div>
        <p class="help metro-help">{t(locale, 'settings.manualHelp')}</p>
        {#if hasRoster && statsClient !== monitoringClient}
          <p class="warn">
            {t(locale, 'settings.clientMismatch', {
              client: clientLabel(statsClient),
            })}
          </p>
        {/if}
      </section>

      <section class="group" data-testid="network-section">
        <h3 class="metro-group-title">{t(locale, 'settings.network')}</h3>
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
        <p class="help metro-help">{t(locale, 'settings.networkHelp')}</p>
        <div class="line-setting">
          <label class="line-copy" for="settings-stats-retry">
            {t(locale, 'settings.statsRetryCount')}
            <small>{t(locale, 'settings.statsRetryHelp')}</small>
          </label>
          <input
            id="settings-stats-retry"
            type="number"
            class="metro-input retry-input"
            min={STATS_RETRY_MIN}
            max={STATS_RETRY_MAX}
            step="1"
            inputmode="numeric"
            value={retryText}
            bind:this={retryInput}
            disabled={!preferences.networkEnabled}
            oninput={(event) =>
              (retryText = (event.currentTarget as HTMLInputElement).value)}
            onchange={commitStatsRetry}
            data-testid="stats-retry-count"
          />
        </div>
        {#if retryError}
          <p class="warn" data-testid="stats-retry-error"
            >{t(locale, 'settings.statsRetryRange')}</p
          >
        {/if}
      </section>

      <section class="group" data-testid="lan-share-section">
        <h3 class="metro-group-title">{t(locale, 'lanShare.settingsGroup')}</h3>
        <div class="line-setting">
          <span class="line-copy">
            {t(locale, 'lanShare.enableLabel')}
            <small>{t(locale, 'lanShare.enableHelp')}</small>
          </span>
          <Switch
            checked={preferences.lanShareEnabled}
            onToggle={onToggleLanShare}
            label={t(locale, 'lanShare.enableLabel')}
          />
        </div>
        <div class="row-actions">
          <button
            type="button"
            class="metro-button metro-compact"
            onclick={onOpenLanShare}
            data-testid="settings-open-lan-share"
          >
            {t(locale, 'lanShare.settingsOpenButton')}
          </button>
        </div>
      </section>

      <section class="group" data-testid="region-section">
        <h3 class="metro-group-title">{t(locale, 'settings.region')}</h3>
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
              class="metro-select"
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
          <p class="help metro-help">{t(locale, 'settings.regionManualHelp')}</p>
        {/if}
      </section>

      <section class="group" data-testid="ratings-section">
        <h3 class="metro-group-title">{t(locale, 'settings.ratings')}</h3>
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
              class="metro-input"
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
              class="metro-input"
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
        <h3 class="metro-group-title">{t(locale, 'settings.catalog')}</h3>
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
              class="catalog-update metro-button metro-compact"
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
          {#if catalogProgress[client]}
            <div class="catalog-progress">
              <ProgressBar
                {locale}
                label={`${t(locale, 'settings.catalogUpdating')} — ${client === 'wargaming' ? 'WoWs' : 'MK'}`}
                progress={catalogProgress[client]}
                testid={`catalog-progress-${client}`}
              />
            </div>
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

  .head-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-left: auto;
  }

  .theme-switch {
    display: flex;
    flex: none;
    gap: 2px;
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

  .language-pair {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    gap: 10px;
  }

  .language-field {
    display: flex;
    flex-direction: column;
    gap: 5px;
    min-width: 0;
  }

  .group .language-label {
    margin: 0;
  }

  .choice {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    gap: 2px;
  }

  .choice .metro-choice {
    padding-left: 8px;
    padding-right: 8px;
  }

  .choice.three {
    grid-template-columns: repeat(3, minmax(0, 1fr));
  }

  .choice.three .metro-choice {
    padding: 6px;
    line-height: 1.3;
  }

  .field {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-top: 10px;
    color: var(--text-muted);
    font-size: 11.5px;
  }

  .field select.metro-select {
    flex: 1;
  }

  .language-select.metro-select {
    width: 100%;
  }

  .fixed-value {
    margin: 0;
    padding: 8px 10px;
    border: 1px solid var(--control-border);
    color: var(--text-secondary);
    font-size: 13px;
  }

  .fixed-value.effective {
    margin-top: 10px;
  }

  .subhead {
    margin-top: 12px;
  }

  .help {
    margin: 6px 0 0;
  }

  .warn {
    margin: 8px 0 0;
    color: var(--warn-text);
    font-size: 11.5px;
    line-height: 1.5;
  }

  .path {
    margin: 0;
    padding: 8px 9px;
    border: 1px solid var(--border-subtle);
    background: var(--control-bg);
    color: var(--text-secondary);
    font-family: 'Cascadia Mono', 'Consolas', monospace;
    font-size: 12px;
    line-height: 1.5;
    overflow-wrap: anywhere;
  }

  .row-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 9px;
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
    font-size: 11.5px;
  }

  .stable-field input.metro-input {
    font-variant-numeric: tabular-nums;
  }

  .retry-input {
    flex: none;
    width: 76px;
    font-variant-numeric: tabular-nums;
    text-align: right;
  }

  .catalog-row {
    display: grid;
    grid-template-columns: 44px minmax(0, 1fr) auto;
    align-items: center;
    gap: 8px 10px;
    min-height: 32px;
    border-top: 1px solid var(--border-subtle);
    font-size: 11.5px;
  }

  .catalog-row:first-of-type {
    border-top: 0;
  }

  .catalog-client {
    color: var(--text);
    font-weight: 600;
    letter-spacing: 0.08em;
    white-space: nowrap;
  }

  .catalog-meta {
    overflow: hidden;
    color: var(--text-secondary);
    font-variant-numeric: tabular-nums;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .catalog-ok {
    margin: 5px 0 0;
    color: var(--success-text);
    font-size: 11.5px;
  }

  .catalog-error {
    margin: 5px 0 0;
    color: var(--danger-text);
    font-size: 11.5px;
    line-height: 1.5;
  }

  .catalog-progress {
    display: flex;
    margin: 4px 0 6px 34px;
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
