<script lang="ts">
  import { onMount } from 'svelte';
  import {
    closeWindow,
    inDesktopRuntime,
    isWindowMaximized,
    minimizeWindow,
    startWindowDrag,
    toggleMaximizeWindow,
  } from '../desktop';
  import { t, type Locale } from '../i18n';

  let { locale }: { locale: Locale } = $props();

  let maximized = $state(false);
  let toggling = $state(false);

  async function syncMaximized() {
    const next = await isWindowMaximized();
    if (next !== null) {
      maximized = next;
    }
  }

  async function toggleMaximized() {
    if (toggling) {
      return;
    }
    toggling = true;
    try {
      const next = await toggleMaximizeWindow();
      if (next !== null) {
        maximized = next;
      }
    } finally {
      toggling = false;
    }
  }

  function onDragStart(event: MouseEvent) {
    if (event.button !== 0 || event.detail > 1) {
      return;
    }
    if (inDesktopRuntime()) {
      return;
    }
    event.preventDefault();
    void startWindowDrag();
  }

  function onDragDoubleClick(event: MouseEvent) {
    if (inDesktopRuntime()) {
      return;
    }
    event.preventDefault();
    void toggleMaximized();
  }

  onMount(() => {
    void syncMaximized();
    const onResize = () => {
      void syncMaximized();
    };
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  });
</script>

<header class="titlebar" data-testid="titlebar">
  <div
    class="drag-region"
    role="presentation"
    data-tauri-drag-region
    data-testid="titlebar-drag"
    onmousedown={onDragStart}
    ondblclick={onDragDoubleClick}
  ></div>
  <div class="caption" role="group" aria-label={t(locale, 'titlebar.controls')}>
    <button
      class="caption-button"
      type="button"
      onclick={() => void minimizeWindow()}
      aria-label={t(locale, 'titlebar.minimize')}
      title={t(locale, 'titlebar.minimize')}
      data-testid="window-minimize"
    >
      <svg viewBox="0 0 10 10" aria-hidden="true" focusable="false">
        <path d="M1 5.5h8" />
      </svg>
    </button>
    <button
      class="caption-button"
      type="button"
      onclick={() => void toggleMaximized()}
      aria-label={maximized
        ? t(locale, 'titlebar.restore')
        : t(locale, 'titlebar.maximize')}
      title={maximized
        ? t(locale, 'titlebar.restore')
        : t(locale, 'titlebar.maximize')}
      data-maximized={maximized ? 'true' : 'false'}
      data-testid="window-maximize"
    >
      <svg viewBox="0 0 10 10" aria-hidden="true" focusable="false">
        {#if maximized}
          <path d="M3 1.5h5.5V7" />
          <path d="M1.5 3H7v5.5H1.5Z" />
        {:else}
          <path d="M1.5 1.5h7v7h-7Z" />
        {/if}
      </svg>
    </button>
    <button
      class="caption-button close"
      type="button"
      onclick={() => void closeWindow()}
      aria-label={t(locale, 'titlebar.close')}
      title={t(locale, 'titlebar.close')}
      data-testid="window-close"
    >
      <svg viewBox="0 0 10 10" aria-hidden="true" focusable="false">
        <path d="M1.5 1.5 8.5 8.5M8.5 1.5 1.5 8.5" />
      </svg>
    </button>
  </div>
</header>

<style>
  .titlebar {
    position: relative;
    z-index: 40;
    display: flex;
    flex: none;
    height: var(--titlebar-height);
    background: var(--surface);
    user-select: none;
    -webkit-user-select: none;
  }

  .drag-region {
    flex: 1;
    min-width: 0;
  }

  .caption {
    display: flex;
    flex: none;
    height: 100%;
  }

  .caption-button {
    display: grid;
    place-items: center;
    width: 46px;
    height: 100%;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--text-secondary);
    cursor: default;
  }

  .caption-button:hover {
    background: var(--titlebar-hover);
    color: var(--text);
  }

  .caption-button:active {
    background: var(--titlebar-active);
  }

  .caption-button.close:hover {
    background: #e81123;
    color: #ffffff;
  }

  .caption-button.close:active {
    background: #c50f1f;
  }

  .caption-button:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -3px;
  }

  .caption-button svg {
    display: block;
    width: 10px;
    height: 10px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1;
    shape-rendering: crispEdges;
  }
</style>
