<script lang="ts">
  import { onMount, tick, untrack } from 'svelte';
  import { listGameDirectories, pickDirectory, type GameDirectory } from '../api';
  import { clientLabel } from '../format';
  import { t, type Locale } from '../i18n';
  import Icon from './Icon.svelte';

  let { locale, active, saved, start, onCancel, onApply }: {
    locale: Locale;
    active: string | null;
    saved: string[];
    start: boolean;
    onCancel: () => void;
    onApply: (path: string | null, saved: string[]) => void;
  } = $props();

  // Keep edits local until the user applies them.
  let paths = $state(untrack(() => [...saved]));
  let selected = $state(untrack(() => active));
  let results = $state<GameDirectory[]>([]);
  let scanning = $state(true);
  let partial = $state(false);
  let picking = $state(false);
  let pickerFailed = $state(false);
  let dialog: HTMLDivElement;
  let request = 0;
  let stored = $derived(paths.map((path): GameDirectory =>
    results.find(item => item.path === path) ?? { path, client: null, source: null, available: true }
  ));
  let found = $derived(results.filter(item => item.source && !paths.includes(item.path)));
  let changed = $derived(selected !== active || paths.length !== saved.length || paths.some((p, i) => p !== saved[i]));
  let unavailable = $derived(selected !== active && results.some(item => item.path === selected && !item.available));

  onMount(() => {
    dialog.focus();
    void scan();
    return () => { request += 1; };
  });

  async function scan() {
    const id = ++request;
    scanning = true;
    try {
      const response = await listGameDirectories([...paths]);
      if (request !== id) return;
      results = response.directories;
      partial = response.partial;
      // A launcher can disappear between scans. Never apply an invisible choice.
      if (selected && !paths.includes(selected) && !found.some(item => item.path === selected)) {
        selected = active && paths.includes(active) ? active : null;
      }
    } catch {
      if (request === id) partial = true;
    } finally {
      if (request === id) scanning = false;
    }
  }

  function toggleSaved(path: string) {
    if (paths.includes(path)) {
      paths = paths.filter(item => item !== path);
      if (selected === path) selected = null;
    } else {
      paths = [...paths, path];
      if (start && !selected) selected = path;
    }
    void tick().then(() => dialog?.focus());
  }

  function apply() {
    const next = [...paths];
    if (selected && !next.includes(selected)) next.push(selected);
    onApply(selected, next);
  }

  function key(path: string) {
    return path.replaceAll('/', '\\').replace(/\\+$/, '').toLowerCase();
  }

  async function browse() {
    picking = true;
    pickerFailed = false;
    try {
      const path = await pickDirectory(locale);
      if (!path) return;
      const existing = [...paths, ...found.map(item => item.path)].find(item => key(item) === key(path));
      selected = existing ?? path;
      if (!paths.includes(selected)) paths = [...paths, selected];
      void scan();
      await tick();
      dialog?.querySelector<HTMLElement>('[aria-pressed="true"]')?.focus();
    } catch {
      pickerFailed = true;
    } finally {
      picking = false;
    }
  }

  function trap(event: KeyboardEvent) {
    if (event.key !== 'Tab') return;
    const buttons = dialog.querySelectorAll<HTMLButtonElement>('button:enabled');
    if (!buttons.length) return;
    if (event.shiftKey && (event.target === buttons[0] || event.target === dialog)) {
      event.preventDefault();
      buttons[buttons.length - 1].focus();
    } else if (!event.shiftKey && event.target === buttons[buttons.length - 1]) {
      event.preventDefault();
      buttons[0].focus();
    }
  }
</script>

{#snippet row(item: GameDirectory, kept: boolean)}
  {@const chosen = selected === item.path}
  {@const action = t(locale, kept ? 'folders.remove' : 'folders.save')}
  <div class="entry" data-testid={kept ? 'saved-directory' : 'found-directory'}>
    <button type="button" class="directory metro-choice" class:chosen aria-pressed={chosen}
      disabled={!item.available} title={item.path} onclick={() => selected = item.path}>
      <Icon name={chosen ? 'check' : 'folder'} size={22} />
      <span class="details">
        <span class="name">
          {item.client ? clientLabel(item.client) : t(locale, 'folders.manual')}
          {#if item.source}<span class="source">{item.source === 'steam' ? 'Steam' : item.source.toUpperCase()}</span>{/if}
          {#if !item.available}<span>{t(locale, 'folders.missing')}</span>{/if}
        </span>
        <span class="path">{item.path}</span>
      </span>
    </button>
    <button type="button" class="manage metro-button" title={action} aria-label={action + ' ' + item.path}
      data-testid={kept ? 'remove-directory' : 'save-directory'} onclick={() => toggleSaved(item.path)}>
      <Icon name={kept ? 'minus' : 'plus'} size={20} />
    </button>
  </div>
{/snippet}

<div class="layer">
  <div role="dialog" aria-modal="true" aria-labelledby="folders-title" tabindex="-1"
    bind:this={dialog} onkeydown={trap} class="panel metro-dialog" data-testid="directory-dialog">
    <header>
      <h2 id="folders-title" class="metro-dialog-title">{t(locale, 'home.chooseDirectory')}</h2>
      <button type="button" class="refresh metro-icon-button" disabled={scanning} onclick={scan}
        data-testid="refresh-directories" title={t(locale, 'folders.refresh')} aria-label={t(locale, 'folders.refresh')}>
        <Icon name="retry" size={20} />
      </button>
    </header>
    <div class="list">
      {#if stored.length}
        <h3 class="metro-group-title">{t(locale, 'folders.saved')}</h3>
        {#each stored as item (item.path)}{@render row(item, true)}{/each}
      {/if}
      <h3 class="metro-group-title">{t(locale, 'folders.detected')}</h3>
      {#each found as item (item.path)}{@render row(item, false)}{/each}
      <div role="status">
        {#if scanning}<p>{t(locale, 'folders.scanning')}</p>
        {:else if partial}<p>{t(locale, 'folders.partial')}</p>
        {:else if !found.length && !stored.some(item => item.source)}<p>{t(locale, 'folders.empty')}</p>
        {:else if !found.length}<p>{t(locale, 'folders.allSaved')}</p>{/if}
        {#if pickerFailed}<p>{t(locale, 'error.pickerDirectory')}</p>{/if}
        {#if active && selected === null}<p>{t(locale, 'folders.clearHint')}</p>{/if}
      </div>
    </div>
    <footer class="metro-dialog-actions">
      <button type="button" class="add metro-button" disabled={picking} onclick={browse} data-testid="browse-directory">
        <Icon name="plus" size={17} />{t(locale, 'folders.browse')}
      </button>
      <button type="button" class="metro-button" onclick={onCancel} data-testid="cancel-directories">{t(locale, 'regionDialog.cancel')}</button>
      <button type="button" class="metro-button metro-primary" data-testid="apply-directories"
        disabled={picking || unavailable || (start ? !selected : !changed)}
        onclick={apply}>
        {t(locale, start ? 'folders.start' : 'folders.apply')}
      </button>
    </footer>
  </div>
</div>

<style>
  .layer { position: fixed; inset: var(--titlebar-height) 0 0; z-index: 32; display: grid; place-items: center; padding: 22px; background: var(--overlay); }
  .panel { width: min(580px, 100%); max-height: 100%; min-height: 0; display: flex; flex-direction: column; padding: 20px 24px; outline: none; }
  header, .entry, .name { display: flex; align-items: center; gap: 8px; }
  h2, h3, p { margin: 0; }
  .list h3 { margin: 16px 0 6px; }
  p { color: var(--text-secondary); font-size: 13px; line-height: 1.5; margin-top: 8px; }
  .list { overflow-y: auto; min-height: 0; padding: 3px; margin: 0 -3px; }
  .entry { gap: 3px; align-items: stretch; margin: 4px 0; }
  .refresh { margin-left: auto; }
  .entry .directory { flex: 1; min-width: 0; padding: 10px 12px; text-align: left; justify-content: flex-start; gap: 12px; }
  .details { min-width: 0; flex: 1; }
  .name { flex-wrap: wrap; font-size: 14px; font-weight: 500; }
  .source { font-size: 11.5px; letter-spacing: .04em; }
  .path { display: block; margin-top: 3px; font-size: 12px; overflow-wrap: anywhere; opacity: .9; }
  .manage.metro-button { width: 44px; padding: 0; }
  footer { margin-top: 20px; }
  .add.metro-button { margin-right: auto; }
</style>
