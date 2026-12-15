<script lang="ts">
  import { onMount, tick } from 'svelte';
  import {
    checkGameTextUpdates,
    deleteGameText,
    downloadGameText,
    downloadGameTextBatch,
    gameTextStatus,
    getGameTextMirrorPriorities,
    importGameTextFiles,
    setGameTextMirrorPriority,
    setGameTextSources,
    type Client,
    type GameTextBatchResult,
    type GameTextImportFileResult,
    type GameTextLanguageStatus,
    type GameTextMirrorPriorities,
    type GameTextOverview,
    type GameTextSourceEntry,
    type ManagedTextSource,
    type Mirror,
  } from '../api';
  import { clientLabel } from '../format';
  import {
    formatBytes,
    gameTextActiveSource,
    gameTextBatchQueue,
    gameTextDisplayVersion,
    gameTextEffectiveMirrorOrder,
    gameTextErrorMessageKey,
    gameTextHasMirrorOverride,
    gameTextImportNames,
    gameTextMoveLayer,
    gameTextMoveMirror,
    gameTextMoveSource,
    gameTextOrderedSources,
    gameTextReorderLayer,
    gameTextReorderSource,
    gameTextSelectedCount,
    gameTextSelectionAfterAttempt,
    gameTextSelectionState,
    gameTextSourceMessageKey,
    gameTextSourceOrder,
    gameTextToggleAllSelection,
    gameTextToggleLayer,
    gameTextToggleSource,
  } from '../game-text-manager';
  import type { TransferProgress } from '../progress';
  import {
    LANGUAGE_ENDONYMS,
    t,
    type Locale,
  } from '../i18n';
  import Icon from './Icon.svelte';
  import MirrorOrderList from './MirrorOrderList.svelte';
  import ProgressBar from './ProgressBar.svelte';
  import Switch from './Switch.svelte';

  let {
    locale,
    initialClient,
    autoUpdate,
    autoProgress = null,
    onToggleAutoUpdate,
    onChanged,
    onClose,
  }: {
    locale: Locale;
    initialClient: Client;
    autoUpdate: boolean;
    autoProgress?: TransferProgress | null;
    onToggleAutoUpdate: () => void;
    onChanged: () => void;
    onClose: () => void;
  } = $props();

  const clients: Client[] = ['wargaming', 'lesta'];

  let activeClient = $state<Client>('wargaming');
  let overview = $state<GameTextOverview | null>(null);
  let loading = $state(true);
  let loadError = $state('');
  let actionError = $state('');
  let actionNotice = $state('');
  let busy = $state<{
    key: string;
    action: 'download' | 'import' | 'delete';
  } | null>(null);
  let saving = $state<string | null>(null);
  let checkBusy = $state(false);
  let confirmDelete = $state<{
    client: Client;
    language: Locale;
    source: ManagedTextSource;
    id?: string;
    name: string;
  } | null>(null);
  let priorities = $state<GameTextMirrorPriorities | null>(null);
  let priorityLoadError = $state('');
  let prioritySaving = $state<string | null>(null);
  let priorityError = $state('');
  let priorityNotice = $state('');
  let globalExpanded = $state(true);
  let globalDraft = $state<Mirror[]>([]);
  let overrideDrafts = $state<Partial<Record<Locale, Mirror[]>>>({});
  let customLanguages = $state<Set<Locale>>(new Set());
  let selected = $state<Set<string>>(new Set());
  let rowProgress = $state<Record<string, TransferProgress>>({});
  let rowErrors = $state<Record<string, string>>({});
  let importFailures = $state<
    Record<string, { name: string; error: string }[]>
  >({});
  let expanded = $state<Set<string>>(new Set());
  let expandedLayers = $state<Set<string>>(new Set());
  let batch = $state<{
    client: Client;
    total: number;
    current: number;
    language: Locale;
    done: number;
    failed: number;
  } | null>(null);
  let batchFailure = $state('');
  let checkProgress = $state<TransferProgress | null>(null);
  let backButton: HTMLButtonElement | undefined = $state();
  let masterCheckbox: HTMLInputElement | undefined = $state();
  let confirmCancelButton: HTMLButtonElement | undefined = $state();
  let drag = $state<{
    scope: 'source' | 'layer';
    client: Client;
    language: Locale;
    id: string;
    moved: boolean;
  } | null>(null);
  let dragCleanup: (() => void) | null = null;

  const activeStatus = $derived(
    overview?.clients.find((entry) => entry.client === activeClient) ?? null,
  );
  const locked = $derived(
    busy !== null ||
      checkBusy ||
      batch !== null ||
      saving !== null ||
      prioritySaving !== null,
  );
  const mutationLocked = $derived(locked || drag !== null);
  const priorityLocked = $derived(mutationLocked || prioritySaving !== null);
  const activeSelectedCount = $derived(
    activeStatus
      ? gameTextSelectedCount(activeClient, activeStatus.languages, selected)
      : 0,
  );
  const activeSelectionState = $derived(
    activeStatus
      ? gameTextSelectionState(activeClient, activeStatus.languages, selected)
      : 'none',
  );

  $effect(() => {
    backButton?.focus();
  });

  $effect(() => {
    if (masterCheckbox) {
      masterCheckbox.indeterminate = activeSelectionState === 'partial';
    }
  });

  onMount(() => {
    activeClient = initialClient;
    void refresh();
    void loadPriorities();
    return () => dragCleanup?.();
  });

  function codeOf(error: unknown): string {
    if (typeof error === 'string') {
      return error;
    }
    if (error instanceof Error) {
      return error.message;
    }
    return '';
  }

  async function refresh() {
    loading = true;
    try {
      overview = await gameTextStatus();
      loadError = '';
    } catch (error) {
      loadError = codeOf(error);
    } finally {
      loading = false;
    }
  }

  async function loadPriorities() {
    priorityLoadError = '';
    try {
      const next = await getGameTextMirrorPriorities();
      priorities = next;
      globalDraft = [...(next.globalOrder ?? next.defaultOrder)];
      const drafts: Partial<Record<Locale, Mirror[]>> = {};
      const custom = new Set<Locale>();
      for (const [language, order] of Object.entries(next.overrides)) {
        if (!Array.isArray(order)) {
          continue;
        }
        const locale = language as Locale;
        drafts[locale] = [...order];
        custom.add(locale);
      }
      overrideDrafts = drafts;
      customLanguages = custom;
    } catch (error) {
      priorityLoadError = codeOf(error);
    }
  }

  function rowKey(client: Client, language: Locale): string {
    return `${client}:${language}`;
  }

  function rowFor(
    client: Client,
    language: Locale,
  ): GameTextLanguageStatus | null {
    const status = overview?.clients.find((entry) => entry.client === client);
    return status?.languages.find((row) => row.language === language) ?? null;
  }

  function updateSources(
    client: Client,
    language: Locale,
    updater: (sources: GameTextSourceEntry[]) => GameTextSourceEntry[],
  ) {
    if (!overview) {
      return;
    }
    overview = {
      ...overview,
      clients: overview.clients.map((status) =>
        status.client !== client
          ? status
          : {
              ...status,
              languages: status.languages.map((row) =>
                row.language !== language
                  ? row
                  : { ...row, sources: updater(row.sources) },
              ),
            },
      ),
    };
  }

  function updateLocalLayers(
    client: Client,
    language: Locale,
    localId: string,
    updater: (layers: GameTextSourceEntry['layers']) => GameTextSourceEntry['layers'],
  ) {
    updateSources(client, language, (sources) =>
      sources.map((source) =>
        source.kind === 'local' && source.id === localId
          ? { ...source, layers: updater(source.layers ?? []) }
          : source,
      ),
    );
  }

  function captureFocus(): { testId?: string; rowTestId?: string } {
    const active = document.activeElement;
    if (!(active instanceof HTMLElement)) {
      return {};
    }
    const row = active.closest<HTMLElement>('[data-testid^="game-text-row-"]');
    return {
      testId: active.dataset.testid,
      rowTestId: row?.dataset.testid,
    };
  }

  async function restoreFocus(snapshot: {
    testId?: string;
    rowTestId?: string;
  }) {
    await tick();
    const current = document.activeElement;
    if (
      current &&
      current !== document.body &&
      current !== document.documentElement
    ) {
      return;
    }
    let candidate = snapshot.testId
      ? document.querySelector<HTMLElement>(
          `[data-testid="${snapshot.testId}"]`,
        )
      : null;
    if (
      candidate &&
      ((candidate instanceof HTMLButtonElement ||
        candidate instanceof HTMLInputElement ||
        candidate instanceof HTMLSelectElement) &&
        candidate.disabled)
    ) {
      candidate = null;
    }
    if (!candidate && snapshot.rowTestId) {
      const row = document.querySelector<HTMLElement>(
        `[data-testid="${snapshot.rowTestId}"]`,
      );
      candidate =
        row?.querySelector<HTMLElement>(
          'button:not([disabled]), input:not([disabled]), select:not([disabled])',
        ) ?? null;
    }
    candidate?.focus();
  }

  function updateRowProgress(key: string, event: TransferProgress) {
    if (event.state === 'running') {
      rowProgress = { ...rowProgress, [key]: event };
    } else {
      clearRowProgress(key);
    }
  }

  function clearRowProgress(key: string) {
    if (!(key in rowProgress)) {
      return;
    }
    const next = { ...rowProgress };
    delete next[key];
    rowProgress = next;
  }

  function clearRowError(key: string) {
    if (!(key in rowErrors)) {
      return;
    }
    const next = { ...rowErrors };
    delete next[key];
    rowErrors = next;
  }

  function clearImportFailures(key: string) {
    if (!(key in importFailures)) {
      return;
    }
    const next = { ...importFailures };
    delete next[key];
    importFailures = next;
  }

  function moveGlobalMirror(mirror: Mirror, direction: -1 | 1) {
    if (!priorities || prioritySaving) {
      return;
    }
    const next = gameTextMoveMirror(globalDraft, mirror, direction);
    if (next === globalDraft) {
      return;
    }
    globalDraft = next;
    priorityError = '';
    priorityNotice = '';
  }

  function moveOverrideMirror(
    language: Locale,
    mirror: Mirror,
    direction: -1 | 1,
  ) {
    if (!priorities || prioritySaving) {
      return;
    }
    const current =
      overrideDrafts[language] ??
      gameTextEffectiveMirrorOrder(priorities, language);
    const next = gameTextMoveMirror(current, mirror, direction);
    if (next === current) {
      return;
    }
    overrideDrafts = { ...overrideDrafts, [language]: next };
    priorityError = '';
    priorityNotice = '';
  }

  function startCustomOrder(language: Locale) {
    if (!priorities || prioritySaving) {
      return;
    }
    const current = gameTextEffectiveMirrorOrder(priorities, language);
    overrideDrafts = { ...overrideDrafts, [language]: [...current] };
    const next = new Set(customLanguages);
    next.add(language);
    customLanguages = next;
    priorityError = '';
    priorityNotice = '';
  }

  async function saveMirrorPriority(
    target: Locale | null,
    order: readonly Mirror[] | null,
  ) {
    if (!priorities || prioritySaving) {
      return;
    }
    prioritySaving = target ?? 'global';
    priorityError = '';
    priorityNotice = '';
    try {
      const next = await setGameTextMirrorPriority(target, order);
      priorities = next;
      if (target === null) {
        if (order === null) {
          globalDraft = [...next.defaultOrder];
          priorityNotice = t(locale, 'gameText.mirrorResetNotice');
        } else {
          globalDraft = [...(next.globalOrder ?? next.defaultOrder)];
          priorityNotice = t(locale, 'gameText.mirrorSavedNotice');
        }
      } else if (order === null) {
        const drafts = { ...overrideDrafts };
        delete drafts[target];
        overrideDrafts = drafts;
        const custom = new Set(customLanguages);
        custom.delete(target);
        customLanguages = custom;
        priorityNotice = t(locale, 'gameText.mirrorFollowNotice');
      } else {
        const saved = next.overrides[target];
        if (saved) {
          overrideDrafts = { ...overrideDrafts, [target]: [...saved] };
        }
        const custom = new Set(customLanguages);
        custom.add(target);
        customLanguages = custom;
        priorityNotice = t(locale, 'gameText.mirrorSavedNotice');
      }
    } catch (error) {
      priorityError = codeOf(error);
    } finally {
      prioritySaving = null;
    }
  }

  function restoreGlobalDefault() {
    if (!priorities || prioritySaving) {
      return;
    }
    if (priorities.globalOrder === null) {
      globalDraft = [...priorities.defaultOrder];
      priorityError = '';
      priorityNotice = t(locale, 'gameText.mirrorResetNotice');
      return;
    }
    void saveMirrorPriority(null, null);
  }

  function followGlobal(language: Locale) {
    if (!priorities || prioritySaving) {
      return;
    }
    if (!gameTextHasMirrorOverride(priorities, language)) {
      const drafts = { ...overrideDrafts };
      delete drafts[language];
      overrideDrafts = drafts;
      const custom = new Set(customLanguages);
      custom.delete(language);
      customLanguages = custom;
      priorityError = '';
      priorityNotice = '';
      return;
    }
    void saveMirrorPriority(language, null);
  }

  function toggleSelect(client: Client, language: Locale) {
    if (locked) {
      return;
    }
    const key = rowKey(client, language);
    const next = new Set(selected);
    if (next.has(key)) {
      next.delete(key);
      clearRowError(key);
    } else {
      next.add(key);
    }
    selected = next;
  }

  function toggleSelectAll() {
    if (locked || !activeStatus) {
      return;
    }
    selected = gameTextToggleAllSelection(
      activeClient,
      activeStatus.languages,
      selected,
    );
  }

  function toggleExpanded(client: Client, language: Locale) {
    const key = rowKey(client, language);
    const next = new Set(expanded);
    if (next.has(key)) {
      next.delete(key);
    } else {
      next.add(key);
    }
    expanded = next;
  }

  function toggleLayers(client: Client, language: Locale) {
    const key = rowKey(client, language);
    const next = new Set(expandedLayers);
    if (next.has(key)) {
      next.delete(key);
    } else {
      next.add(key);
    }
    expandedLayers = next;
  }

  function sourceLabel(
    source: GameTextSourceEntry,
    importNames: Record<string, string>,
  ): string {
    if (source.kind === 'local') {
      return t(locale, 'gameText.sourceLocal');
    }
    if (source.kind === 'download') {
      return t(locale, 'gameText.sourceDownload');
    }
    if (source.kind === 'bundled') {
      return t(locale, 'gameText.sourceBundled');
    }
    const name = importNames[source.id] ?? (source.name ?? '').trim();
    return name || t(locale, 'gameText.sourceImport');
  }

  function summaryParts(
    row: GameTextLanguageStatus,
    source: GameTextSourceEntry | null,
    importNames: Record<string, string>,
  ): string[] {
    const parts: string[] = [];
    if (source) {
      if (source.kind === 'import') {
        const name = importNames[source.id] ?? (source.name ?? '').trim();
        if (name) {
          parts.push(name);
        }
      } else if (source.kind === 'local') {
        const version = gameTextDisplayVersion(row.localVersion);
        if (version) {
          parts.push(version);
        }
      } else if (source.kind === 'download') {
        const version = gameTextDisplayVersion(
          source.version ?? row.download?.version,
        );
        if (version) {
          parts.push(version);
        }
      }
      if (typeof source.size === 'number') {
        parts.push(formatBytes(source.size));
      }
    } else if (typeof row.size === 'number') {
      parts.push(formatBytes(row.size));
    }
    return parts;
  }

  function requestClose() {
    if (locked) {
      return;
    }
    onClose();
  }

  function selectTab(client: Client) {
    if (batch !== null) {
      return;
    }
    activeClient = client;
    actionError = '';
    actionNotice = '';
    batchFailure = '';
  }

  function onTabKeydown(event: KeyboardEvent) {
    if (batch !== null) {
      return;
    }
    const index = clients.indexOf(activeClient);
    let next = index;
    if (event.key === 'ArrowRight' || event.key === 'ArrowDown') {
      next = (index + 1) % clients.length;
    } else if (event.key === 'ArrowLeft' || event.key === 'ArrowUp') {
      next = (index + clients.length - 1) % clients.length;
    } else if (event.key === 'Home') {
      next = 0;
    } else if (event.key === 'End') {
      next = clients.length - 1;
    } else {
      return;
    }
    event.preventDefault();
    const client = clients[next];
    selectTab(client);
    void tick().then(() => {
      document
        .querySelector<HTMLButtonElement>(
          `[data-testid="game-text-tab-${client}"]`,
        )
        ?.focus();
    });
  }

  function focusableElements(panel: HTMLElement): HTMLElement[] {
    return Array.from(
      panel.querySelectorAll<HTMLElement>(
        'button:not([disabled]), input:not([disabled]), select:not([disabled]), [href], [tabindex]:not([tabindex="-1"])',
      ),
    ).filter((element) => element.offsetParent !== null);
  }

  function onPanelKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      if (confirmDelete) {
        confirmDelete = null;
        return;
      }
      if (
        busy === null &&
        !checkBusy &&
        batch === null &&
        saving === null &&
        prioritySaving === null
      ) {
        onClose();
      }
      return;
    }
    if (event.key === 'Tab' && event.currentTarget instanceof HTMLElement) {
      const focusable = focusableElements(event.currentTarget);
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
  }

  function sourceItemAt(
    x: number,
    y: number,
    language: Locale,
  ): string | null {
    const list = document.querySelector<HTMLElement>(
      `[data-testid="game-text-sources-${language}"]`,
    );
    if (!list) {
      return null;
    }
    const target = document.elementFromPoint(x, y);
    const item =
      target instanceof Element
        ? target.closest<HTMLElement>('[data-source-id]')
        : null;
    if (!item || !list.contains(item)) {
      return null;
    }
    return item.dataset.sourceId ?? null;
  }

  function layerItemAt(
    x: number,
    y: number,
    language: Locale,
  ): string | null {
    const list = document.querySelector<HTMLElement>(
      `[data-testid="game-text-layers-${language}"]`,
    );
    if (!list) {
      return null;
    }
    const target = document.elementFromPoint(x, y);
    const item =
      target instanceof Element
        ? target.closest<HTMLElement>('[data-layer-id]')
        : null;
    if (!item || !list.contains(item)) {
      return null;
    }
    return item.dataset.layerId ?? null;
  }

  function startSourceDrag(
    event: PointerEvent,
    client: Client,
    language: Locale,
    sourceId: string,
  ) {
    if (mutationLocked || event.button !== 0) {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    drag = { scope: 'source', client, language, id: sourceId, moved: false };
    const move = (moveEvent: PointerEvent) => {
      const current = drag;
      if (
        !current ||
        current.scope !== 'source' ||
        current.client !== client ||
        current.language !== language ||
        current.id !== sourceId
      ) {
        return;
      }
      const targetId = sourceItemAt(
        moveEvent.clientX,
        moveEvent.clientY,
        language,
      );
      if (!targetId || targetId === sourceId) {
        return;
      }
      const row = rowFor(client, language);
      if (!row) {
        return;
      }
      const next = gameTextReorderSource(row.sources, sourceId, targetId);
      if (next === row.sources) {
        return;
      }
      updateSources(client, language, () => next);
      drag = { ...current, moved: true };
    };
    const finish = () => {
      cleanup();
      const current = drag;
      drag = null;
      if (
        current?.scope === 'source' &&
        current.client === client &&
        current.language === language &&
        current.moved
      ) {
        void saveSources(client, language);
      }
    };
    const cancel = () => {
      cleanup();
      const current = drag;
      drag = null;
      if (current?.moved) {
        void refresh();
      }
    };
    const cleanup = () => {
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', finish);
      window.removeEventListener('pointercancel', cancel);
      if (dragCleanup === cleanup) {
        dragCleanup = null;
      }
    };
    dragCleanup = cleanup;
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', finish);
    window.addEventListener('pointercancel', cancel);
  }

  function startLayerDrag(
    event: PointerEvent,
    client: Client,
    language: Locale,
    localId: string,
    layerId: string,
  ) {
    if (mutationLocked || event.button !== 0) {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    drag = { scope: 'layer', client, language, id: layerId, moved: false };
    const move = (moveEvent: PointerEvent) => {
      const current = drag;
      if (
        !current ||
        current.scope !== 'layer' ||
        current.client !== client ||
        current.language !== language ||
        current.id !== layerId
      ) {
        return;
      }
      const targetId = layerItemAt(moveEvent.clientX, moveEvent.clientY, language);
      if (!targetId || targetId === layerId) {
        return;
      }
      const row = rowFor(client, language);
      const local = row?.sources.find(
        (source) => source.kind === 'local' && source.id === localId,
      );
      if (!local) {
        return;
      }
      const layers = local.layers ?? [];
      const next = gameTextReorderLayer(layers, layerId, targetId);
      if (next === layers) {
        return;
      }
      updateLocalLayers(client, language, localId, () => next);
      drag = { ...current, moved: true };
    };
    const finish = () => {
      cleanup();
      const current = drag;
      drag = null;
      if (
        current?.scope === 'layer' &&
        current.client === client &&
        current.language === language &&
        current.moved
      ) {
        void saveSources(client, language);
      }
    };
    const cancel = () => {
      cleanup();
      const current = drag;
      drag = null;
      if (current?.moved) {
        void refresh();
      }
    };
    const cleanup = () => {
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', finish);
      window.removeEventListener('pointercancel', cancel);
      if (dragCleanup === cleanup) {
        dragCleanup = null;
      }
    };
    dragCleanup = cleanup;
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', finish);
    window.addEventListener('pointercancel', cancel);
  }

  async function saveSources(client: Client, language: Locale) {
    if (!overview || locked || saving !== null) {
      return;
    }
    const row = rowFor(client, language);
    if (!row) {
      return;
    }
    const key = rowKey(client, language);
    const order = gameTextSourceOrder(row.sources);
    const focus = captureFocus();
    saving = key;
    actionError = '';
    actionNotice = '';
    batchFailure = '';
    try {
      await setGameTextSources(client, language, order);
      onChanged();
      await refresh();
    } catch (error) {
      actionError = codeOf(error);
      await refresh();
    } finally {
      saving = null;
    }
    await restoreFocus(focus);
  }

  function changeSourceEnabled(
    client: Client,
    language: Locale,
    sourceId: string,
    enabled: boolean,
  ) {
    if (mutationLocked) {
      return;
    }
    let changed = false;
    updateSources(client, language, (sources) => {
      const next = gameTextToggleSource(sources, sourceId, enabled);
      changed = next !== sources;
      return next;
    });
    if (changed) {
      void saveSources(client, language);
    }
  }

  function moveSource(
    client: Client,
    language: Locale,
    sourceId: string,
    direction: -1 | 1,
  ) {
    if (mutationLocked) {
      return;
    }
    let changed = false;
    updateSources(client, language, (sources) => {
      const next = gameTextMoveSource(sources, sourceId, direction);
      changed = next !== sources;
      return next;
    });
    if (changed) {
      void saveSources(client, language);
    }
  }

  function changeLayerEnabled(
    client: Client,
    language: Locale,
    localId: string,
    layerId: string,
    enabled: boolean,
  ) {
    if (mutationLocked) {
      return;
    }
    let changed = false;
    updateLocalLayers(client, language, localId, (layers) => {
      const next = gameTextToggleLayer(layers ?? [], layerId, enabled);
      changed = next !== layers;
      return next;
    });
    if (changed) {
      void saveSources(client, language);
    }
  }

  function moveLayer(
    client: Client,
    language: Locale,
    localId: string,
    layerId: string,
    direction: -1 | 1,
  ) {
    if (mutationLocked) {
      return;
    }
    let changed = false;
    updateLocalLayers(client, language, localId, (layers) => {
      const next = gameTextMoveLayer(layers ?? [], layerId, direction);
      changed = next !== layers;
      return next;
    });
    if (changed) {
      void saveSources(client, language);
    }
  }

  async function resetSources(client: Client, language: Locale) {
    if (!overview || locked || saving !== null) {
      return;
    }
    const key = rowKey(client, language);
    const focus = captureFocus();
    saving = key;
    actionError = '';
    actionNotice = '';
    batchFailure = '';
    try {
      await setGameTextSources(client, language, null);
      actionNotice = t(locale, 'gameText.resetNotice', {
        language: LANGUAGE_ENDONYMS[language],
      });
      onChanged();
      await refresh();
    } catch (error) {
      actionError = codeOf(error);
      await refresh();
    } finally {
      saving = null;
    }
    await restoreFocus(focus);
  }

  async function downloadRow(client: Client, language: Locale) {
    if (locked) {
      return;
    }
    const key = rowKey(client, language);
    busy = { key, action: 'download' };
    actionError = '';
    actionNotice = '';
    batchFailure = '';
    clearRowError(key);
    let active = true;
    try {
      const outcome = await downloadGameText(
        client,
        language,
        'auto',
        (event) => {
          if (!active) {
            return;
          }
          if (
            event.kind !== 'gameText' ||
            event.scope !== `game-text:${client}:${language}`
          ) {
            return;
          }
          if (event.state === 'running') {
            updateRowProgress(key, event);
          } else {
            clearRowProgress(key);
          }
        },
      );
      const languageName = LANGUAGE_ENDONYMS[language];
      const displayVersion = gameTextDisplayVersion(outcome.version);
      actionNotice = outcome.updated
        ? displayVersion
          ? t(locale, 'gameText.updatedNotice', {
              language: languageName,
              version: displayVersion,
            })
          : t(locale, 'gameText.downloadedNotice', {
              language: languageName,
            })
        : t(locale, 'gameText.currentNotice', { language: languageName });
      if (outcome.updated) {
        onChanged();
      }
      await refresh();
    } catch (error) {
      actionError = codeOf(error);
    } finally {
      active = false;
      clearRowProgress(key);
      busy = null;
    }
  }

  async function importRow(client: Client, language: Locale) {
    if (locked) {
      return;
    }
    const key = rowKey(client, language);
    busy = { key, action: 'import' };
    actionError = '';
    actionNotice = '';
    batchFailure = '';
    clearRowError(key);
    clearImportFailures(key);
    try {
      const results: GameTextImportFileResult[] = await importGameTextFiles(
        client,
        language,
        locale,
      );
      const failures = results.filter(
        (result) => typeof result.error === 'string' && result.error.length > 0,
      );
      const successCount = results.length - failures.length;
      if (failures.length > 0) {
        importFailures = {
          ...importFailures,
          [key]: failures.map((failure) => ({
            name: failure.name,
            error: failure.error ?? 'game-text-generic',
          })),
        };
      }
      if (successCount > 0) {
        actionNotice = t(locale, 'gameText.importedFilesNotice', {
          count: successCount,
          language: LANGUAGE_ENDONYMS[language],
        });
        onChanged();
        await refresh();
      }
    } catch (error) {
      actionError = codeOf(error);
    } finally {
      busy = null;
    }
  }

  function requestDelete(
    client: Client,
    language: Locale,
    source: ManagedTextSource,
    name: string,
    id?: string,
  ) {
    if (locked) {
      return;
    }
    confirmDelete = { client, language, source, id, name };
    void tick().then(() => confirmCancelButton?.focus());
  }

  async function deleteConfirmed() {
    const target = confirmDelete;
    if (!target || locked) {
      return;
    }
    const key = rowKey(target.client, target.language);
    busy = { key, action: 'delete' };
    actionError = '';
    actionNotice = '';
    batchFailure = '';
    try {
      await deleteGameText(
        target.client,
        target.language,
        target.source,
        target.id,
      );
      actionNotice = t(locale, 'gameText.deletedNotice', {
        language: LANGUAGE_ENDONYMS[target.language],
        source: t(
          locale,
          target.source === 'import'
            ? 'gameText.sourceImport'
            : 'gameText.sourceDownload',
        ),
      });
      confirmDelete = null;
      onChanged();
      await refresh();
    } catch (error) {
      confirmDelete = null;
      actionError = codeOf(error);
    } finally {
      busy = null;
    }
  }

  async function checkUpdates() {
    if (checkBusy || locked) {
      return;
    }
    checkBusy = true;
    actionError = '';
    actionNotice = '';
    batchFailure = '';
    let active = true;
    try {
      const summary = await checkGameTextUpdates((event) => {
        if (!active || event.kind !== 'gameText') {
          return;
        }
        const key =
          event.client && event.language
            ? rowKey(event.client, event.language)
            : '';
        if (event.state === 'running') {
          checkProgress = event;
          if (key) {
            updateRowProgress(key, event);
          }
        } else {
          if (checkProgress?.scope === event.scope) {
            checkProgress = null;
          }
          if (key) {
            clearRowProgress(key);
          }
        }
      });
      if (summary.failed.length > 0) {
        actionError = summary.failed[0];
      }
      if (summary.checked === 0 || summary.updated === 0) {
        actionNotice = t(locale, 'gameText.checkCurrentNotice');
      } else {
        actionNotice = t(locale, 'gameText.checkedNotice', {
          count: summary.updated,
        });
      }
      if (summary.updated > 0) {
        onChanged();
      }
      await refresh();
    } catch (error) {
      actionError = codeOf(error);
    } finally {
      active = false;
      checkProgress = null;
      const next = { ...rowProgress };
      for (const key of Object.keys(next)) {
        if (next[key].kind === 'gameText') {
          delete next[key];
        }
      }
      rowProgress = next;
      checkBusy = false;
    }
  }

  async function runBatch(mode: 'selected' | 'all') {
    if (locked || !activeStatus) {
      return;
    }
    const client = activeClient;
    const queue = gameTextBatchQueue(
      client,
      activeStatus.languages,
      selected,
      mode,
    );
    if (queue.length === 0) {
      return;
    }
    const total = queue.length;
    actionError = '';
    actionNotice = '';
    batchFailure = '';
    const cleared = { ...rowErrors };
    for (const item of queue) {
      delete cleared[rowKey(item.client, item.language)];
    }
    rowErrors = cleared;

    const scopeIndex = new Map<string, number>();
    queue.forEach((item, index) => {
      scopeIndex.set(
        `game-text:${item.client}:${item.language}`,
        index,
      );
    });
    let completed = 0;
    let failed = 0;
    let changed = false;
    let active = true;
    const runningIndices = new Set<number>();
    batch = {
      client,
      total,
      current: 1,
      language: queue[0].language,
      done: 0,
      failed: 0,
    };
    let results: GameTextBatchResult[] = [];
    let commandError = '';
    try {
      results = await downloadGameTextBatch(
        client,
        queue.map((item) => ({
          language: item.language,
          mirror: item.mirror,
        })),
        (event) => {
          if (!active || event.kind !== 'gameText') {
            return;
          }
          const index = scopeIndex.get(event.scope);
          if (index === undefined) {
            return;
          }
          const item = queue[index];
          const key = rowKey(item.client, item.language);
          if (event.state === 'running') {
            updateRowProgress(key, event);
            runningIndices.add(index);
          } else {
            clearRowProgress(key);
            runningIndices.delete(index);
          }
          if (runningIndices.size > 0) {
            const currentIndex = Math.min(...runningIndices);
            batch = {
              client,
              total,
              current: currentIndex + 1,
              language: queue[currentIndex].language,
              done: completed,
              failed,
            };
          }
        },
      );
    } catch (error) {
      commandError = codeOf(error);
    }
    active = false;
    const byKey = new Map(
      results.map((result) => [
        rowKey(client, result.language),
        result,
      ]),
    );
    for (const item of queue) {
      const key = rowKey(item.client, item.language);
      const result = byKey.get(key);
      if (commandError || !result || result.error !== undefined) {
        selected = gameTextSelectionAfterAttempt(selected, key, false);
        rowErrors = {
          ...rowErrors,
          [key]: commandError || result?.error || 'game-text-generic',
        };
        failed += 1;
      } else {
        selected = gameTextSelectionAfterAttempt(selected, key, true);
        if (key in rowErrors) {
          const next = { ...rowErrors };
          delete next[key];
          rowErrors = next;
        }
        completed += 1;
        if (result.outcome?.updated) {
          changed = true;
        }
      }
    }
    const nextProgress = { ...rowProgress };
    for (const item of queue) {
      delete nextProgress[rowKey(item.client, item.language)];
    }
    rowProgress = nextProgress;
    batch = {
      client,
      total,
      current: total,
      language: queue[total - 1].language,
      done: completed,
      failed,
    };
    await refresh();
    if (changed) {
      onChanged();
    }
    batch = null;
    if (completed > 0) {
      actionNotice = t(locale, 'gameText.batchFinished', {
        done: completed,
        total,
      });
    }
    if (failed > 0) {
      batchFailure = t(locale, 'gameText.batchFailed', { count: failed });
    }
  }
</script>

<div class="manager-layer">
  <div class="overlay metro-overlay" role="presentation" onclick={requestClose}></div>
  <div
    class="panel metro-dialog"
    role="dialog"
    aria-modal="true"
    aria-labelledby="game-text-title"
    tabindex="-1"
    onkeydown={onPanelKeydown}
    data-testid="game-text-manager"
  >
    <header class="head">
      <button
        class="circle-back metro-circle-back"
        type="button"
        bind:this={backButton}
        onclick={requestClose}
        aria-label={t(locale, 'settings.closeAria')}
        title={t(locale, 'settings.backTitle')}
        data-testid="game-text-manager-back"
      >
        <Icon name="back" size={18} />
      </button>
      <h2 id="game-text-title" class="metro-dialog-title">{t(locale, 'gameText.title')}</h2>
    </header>

    <div class="body">
      <div class="panel-body" data-testid="game-text-scroll">
        <p class="intro metro-body">{t(locale, 'gameText.intro')}</p>

        <div
          class="tabs"
          role="tablist"
          aria-label={t(locale, 'gameText.clientsAria')}
        >
          {#each clients as client (client)}
            <button
              type="button"
              class="metro-choice"
              role="tab"
              id={`game-text-tab-${client}`}
              class:active={activeClient === client}
              aria-selected={activeClient === client}
              aria-controls="game-text-panel"
              tabindex={activeClient === client ? 0 : -1}
              disabled={batch !== null}
              onclick={() => selectTab(client)}
              onkeydown={onTabKeydown}
              data-testid={`game-text-tab-${client}`}
            >
              {clientLabel(client)}
            </button>
          {/each}
        </div>

        <div
          id="game-text-panel"
          class="panel-content"
          role="tabpanel"
          aria-labelledby={`game-text-tab-${activeClient}`}
          data-testid="game-text-panel"
        >
        {#if loading && !overview}
          <p class="state" role="status" data-testid="game-text-loading">
            {t(locale, 'gameText.loading')}
          </p>
        {:else if loadError && !overview}
          <p class="error" role="alert" data-testid="game-text-load-error">
            {t(locale, gameTextErrorMessageKey(loadError))}
          </p>
          <button
            type="button"
            class="metro-button"
            onclick={() => void refresh()}
            data-testid="game-text-retry"
          >
            {t(locale, 'gameText.retry')}
          </button>
        {:else if overview && activeStatus}
          {#if loading}
            <p class="state small" role="status">{t(locale, 'gameText.loading')}</p>
          {/if}
          {#if loadError}
            <p class="error" role="alert">
              {t(locale, gameTextErrorMessageKey(loadError))}
            </p>
          {/if}
          {#if activeClient === 'lesta'}
            <p class="help metro-help">{t(locale, 'gameText.sourcesHelp')}</p>
            <section
              class="mirror-global"
              data-testid="game-text-mirror-global-section"
            >
              <button
                type="button"
                class="mirror-global-toggle metro-button metro-compact"
                class:open={globalExpanded}
                aria-expanded={globalExpanded}
                aria-controls="game-text-mirror-global-body"
                onclick={() => (globalExpanded = !globalExpanded)}
                data-testid="game-text-mirror-global-toggle"
              >
                <Icon name="chevron" size={14} />
                <span>{t(locale, 'gameText.mirrorGlobal')}</span>
              </button>
              {#if globalExpanded}
                <div
                  id="game-text-mirror-global-body"
                  class="mirror-global-body"
                  data-testid="game-text-mirror-global"
                >
                  <p class="help metro-help">
                    {t(locale, 'gameText.mirrorGlobalHelp')}
                  </p>
                  {#if priorityLoadError}
                    <p
                      class="error"
                      role="alert"
                      data-testid="game-text-mirror-load-error"
                    >
                      {t(locale, gameTextErrorMessageKey(priorityLoadError))}
                    </p>
                    <div class="mirror-actions">
                      <button
                        type="button"
                        class="metro-button metro-compact"
                        onclick={() => void loadPriorities()}
                        data-testid="game-text-mirror-retry"
                      >
                        {t(locale, 'gameText.retry')}
                      </button>
                    </div>
                  {:else if priorities}
                    <p
                      class="mirror-status"
                      data-testid="game-text-mirror-global-status"
                    >
                      {t(
                        locale,
                        priorities.globalOrder
                          ? 'gameText.mirrorGlobalCustomStatus'
                          : 'gameText.mirrorGlobalDefaultStatus',
                      )}
                    </p>
                    <MirrorOrderList
                      {locale}
                      order={globalDraft}
                      testidPrefix="game-text-mirror-global"
                      disabled={priorityLocked}
                      onMove={moveGlobalMirror}
                    />
                    <div class="mirror-actions">
                      <button
                        type="button"
                        class="metro-button metro-compact metro-primary"
                        disabled={priorityLocked}
                        onclick={() =>
                          void saveMirrorPriority(null, globalDraft)}
                        data-testid="game-text-mirror-global-save"
                      >
                        {t(locale, 'gameText.mirrorSave')}
                      </button>
                      <button
                        type="button"
                        class="metro-button metro-compact"
                        disabled={priorityLocked ||
                          (priorities.globalOrder === null &&
                            globalDraft.join('|') ===
                              priorities.defaultOrder.join('|'))}
                        onclick={restoreGlobalDefault}
                        data-testid="game-text-mirror-global-reset"
                      >
                        {t(locale, 'gameText.mirrorResetGlobal')}
                      </button>
                    </div>
                  {:else}
                    <p class="state small" role="status">
                      {t(locale, 'gameText.loading')}
                    </p>
                  {/if}
                </div>
              {/if}
            </section>
            {#if priorityNotice}
              <p
                class="notice"
                role="status"
                data-testid="game-text-mirror-notice"
              >
                {priorityNotice}
              </p>
            {/if}
            {#if priorityError}
              <p
                class="error"
                role="alert"
                data-testid="game-text-mirror-error"
              >
                {t(locale, gameTextErrorMessageKey(priorityError))}
              </p>
            {/if}
          {/if}

          <div class="toolbar">
            <div class="toolbar-actions">
              <label class="master-select">
                <input
                  type="checkbox"
                  class="metro-checkbox"
                  bind:this={masterCheckbox}
                  checked={activeSelectionState === 'all'}
                  aria-checked={activeSelectionState === 'partial'
                    ? 'mixed'
                    : activeSelectionState === 'all'
                      ? 'true'
                      : 'false'}
                  aria-label={t(locale, 'gameText.selectAll')}
                  onchange={toggleSelectAll}
                  disabled={locked}
                  data-testid="game-text-master-select"
                />
                <span>{t(locale, 'gameText.selectAll')}</span>
              </label>
              <button
                type="button"
                class="metro-button metro-compact"
                onclick={() => void checkUpdates()}
                disabled={locked}
                title={t(locale, 'gameText.checkUpdatesHelp')}
                data-testid="game-text-check-updates"
              >
                {checkBusy
                  ? t(locale, 'gameText.checkingUpdates')
                  : t(locale, 'gameText.checkUpdates')}
              </button>
              <button
                type="button"
                class="metro-button metro-compact metro-primary"
                onclick={() => void runBatch('selected')}
                disabled={locked || activeSelectedCount === 0}
                data-testid="game-text-download-selected"
              >
                {t(locale, 'gameText.downloadSelected')}
              </button>
              <button
                type="button"
                class="metro-button metro-compact"
                onclick={() => void runBatch('all')}
                disabled={locked}
                data-testid="game-text-download-all"
              >
                {t(locale, 'gameText.downloadAll')}
              </button>
            </div>
            <span class="storage" data-testid="game-text-storage">
              {t(locale, 'gameText.managedStorage', {
                size: formatBytes(overview.managedBytes),
              })}
            </span>
          </div>

          {#if batch}
            <p
              class="batch-state"
              role="status"
              data-testid="game-text-batch-progress"
            >
              {t(locale, 'gameText.batchProgress', {
                language: LANGUAGE_ENDONYMS[batch.language],
                current: batch.current,
                total: batch.total,
              })}
            </p>
          {/if}
          {#if checkProgress}
            <div class="inline-progress">
              <ProgressBar
                {locale}
                label={`${t(locale, 'gameText.checkingUpdates')}${
                  checkProgress.language
                    ? ` — ${LANGUAGE_ENDONYMS[checkProgress.language]}`
                    : ''
                }`}
                progress={checkProgress}
                testid="game-text-check-progress"
              />
            </div>
          {/if}
          {#if autoProgress && autoProgress.state === 'running'}
            <div class="inline-progress">
              <ProgressBar
                {locale}
                label={t(locale, 'gameText.autoUpdating')}
                progress={autoProgress}
                testid="game-text-auto-progress"
              />
            </div>
          {/if}

          {#if actionNotice}
            <p class="notice" role="status" data-testid="game-text-notice">
              {actionNotice}
            </p>
          {/if}
          {#if actionError}
            <p class="error" role="alert" data-testid="game-text-error">
              {t(locale, gameTextErrorMessageKey(actionError))}
            </p>
          {/if}
          {#if batchFailure}
            <p class="error" role="alert" data-testid="game-text-batch-error">
              {batchFailure}
            </p>
          {/if}

          <ul class="rows">
            {#each activeStatus.languages as row (row.language)}
              {@const languageName = LANGUAGE_ENDONYMS[row.language]}
              {@const key = `${activeClient}:${row.language}`}
              {@const rowBusy = busy?.key === key}
              {@const localVersion = gameTextDisplayVersion(row.localVersion)}
              {@const downloadVersion = gameTextDisplayVersion(
                row.download?.version,
              )}
              {@const failed = rowErrors[key] !== undefined}
              {@const importNames = gameTextImportNames(row.sources)}
              {@const activeSource = gameTextActiveSource(row)}
              {@const summaryText = summaryParts(
                row,
                activeSource,
                importNames,
              ).join(' · ')}
              {@const orderedSources = gameTextOrderedSources(row.sources)}
              {@const movableSources = orderedSources.filter(
                (source) => source.kind !== 'bundled',
              )}
              {@const isExpanded = expanded.has(key)}
              {@const isLocalExpanded = expandedLayers.has(key)}
              {@const mirrorCustom = customLanguages.has(row.language) ||
                gameTextHasMirrorOverride(priorities, row.language)}
              {@const effectiveMirrorOrder = gameTextEffectiveMirrorOrder(
                priorities,
                row.language,
              )}
              {@const mirrorDraft = overrideDrafts[row.language] ??
                effectiveMirrorOrder}
              <li
                class="row"
                class:failed
                data-testid={`game-text-row-${row.language}`}
                data-failed={failed ? 'true' : 'false'}
              >
                <div class="row-main">
                  <span class="select">
                    <input
                      type="checkbox"
                      class="metro-checkbox"
                      checked={selected.has(key)}
                      onchange={() => toggleSelect(activeClient, row.language)}
                      disabled={locked}
                      aria-label={t(locale, 'gameText.selectLanguage', {
                        language: languageName,
                      })}
                      data-testid={`game-text-select-${row.language}`}
                    />
                  </span>
                  <span class="language-name">{languageName}</span>
                  <span class="row-meta">
                    <span
                      class="source"
                      data-testid={`game-text-effective-${row.language}`}
                    >
                      {t(locale, gameTextSourceMessageKey(row.effective))}
                    </span>
                    {#if summaryText}
                      <span
                        class="summary-detail"
                        title={summaryText}
                        data-testid={`game-text-effective-detail-${row.language}`}
                      >
                        {summaryText}
                      </span>
                    {/if}
                    {#if failed}
                      <span
                        class="failed-mark"
                        data-testid={`game-text-row-failed-${row.language}`}
                      >
                        {t(locale, 'gameText.rowFailed')}
                      </span>
                    {/if}
                  </span>
                  <span class="row-actions">
                    <button
                      type="button"
                      class="action metro-button metro-compact"
                      onclick={() => void downloadRow(activeClient, row.language)}
                      disabled={locked}
                      aria-label={`${row.download
                        ? t(locale, 'gameText.update')
                        : t(locale, 'gameText.download')} — ${languageName}`}
                      data-testid={`game-text-download-${row.language}`}
                    >
                      {rowBusy && busy?.action === 'download'
                        ? t(locale, 'gameText.downloading')
                        : row.download
                          ? t(locale, 'gameText.update')
                          : t(locale, 'gameText.download')}
                    </button>
                    <button
                      type="button"
                      class="action metro-button metro-compact"
                      onclick={() => void importRow(activeClient, row.language)}
                      disabled={locked}
                      aria-label={`${t(locale, 'gameText.import')} — ${languageName}`}
                      data-testid={`game-text-import-${row.language}`}
                    >
                      {rowBusy && busy?.action === 'import'
                        ? t(locale, 'gameText.importing')
                        : t(locale, 'gameText.import')}
                    </button>
                  </span>
                  <button
                    type="button"
                    class="chevron metro-icon-button metro-compact"
                    class:open={isExpanded}
                    aria-expanded={isExpanded}
                    aria-label={t(locale, 'gameText.sourcesAria', {
                      language: languageName,
                    })}
                    title={t(locale, 'gameText.sources')}
                    onclick={() => toggleExpanded(activeClient, row.language)}
                    data-testid={`game-text-expand-${row.language}`}
                  >
                    <Icon name="chevron" size={16} />
                  </button>
                </div>
                {#if rowProgress[key]}
                  <div class="row-progress">
                    <ProgressBar
                      {locale}
                      label={`${t(locale, 'gameText.downloading')} — ${languageName}`}
                      progress={rowProgress[key]}
                      testid={`game-text-progress-${row.language}`}
                    />
                  </div>
                {/if}
                {#if importFailures[key]?.length}
                  <ul
                    class="import-failures"
                    role="alert"
                    data-testid={`game-text-import-failures-${row.language}`}
                  >
                    {#each importFailures[key] as failure}
                      <li data-testid={`game-text-import-failure-${row.language}`}>
                        {t(locale, 'gameText.importFailedFile', {
                          name: failure.name,
                          error: t(locale, gameTextErrorMessageKey(failure.error)),
                        })}
                      </li>
                    {/each}
                  </ul>
                {/if}
                {#if rowErrors[key]}
                  <p
                    class="row-error"
                    role="alert"
                    data-testid={`game-text-row-error-${row.language}`}
                  >
                    {t(locale, gameTextErrorMessageKey(rowErrors[key]))}
                  </p>
                {/if}
                {#if isExpanded}
                  <div
                    class="row-details"
                    data-testid={`game-text-details-${row.language}`}
                  >
                    <p class="order-help">
                      {t(locale, 'gameText.sourcesHelpOrder')}
                    </p>
                    <ol
                      class="source-list"
                      data-testid={`game-text-sources-${row.language}`}
                    >
                      {#each orderedSources as source (source.id)}
                        {@const sourceName = sourceLabel(source, importNames)}
                        {@const sourceIndex = movableSources.findIndex(
                          (entry) => entry.id === source.id,
                        )}
                        {@const layerList = source.layers ?? []}
                        <li
                          class="source-item"
                          class:disabled={!source.enabled}
                          class:dragging={drag?.scope === 'source' &&
                            drag.client === activeClient &&
                            drag.language === row.language &&
                            drag.id === source.id}
                          class:locked={source.kind === 'bundled'}
                          data-source-id={source.kind === 'bundled'
                            ? undefined
                            : source.id}
                          data-testid={`game-text-source-entry-${row.language}-${source.id}`}
                        >
                          <div class="source-row">
                            <span
                              class="drag-handle"
                              class:fixed={source.kind === 'bundled'}
                              aria-hidden="true"
                              title={source.kind === 'bundled'
                                ? t(locale, 'gameText.bundledFixed')
                                : t(locale, 'gameText.dragHandle')}
                              data-testid={`game-text-source-handle-${row.language}-${source.id}`}
                              onpointerdown={source.kind === 'bundled'
                                ? undefined
                                : (event) =>
                                    startSourceDrag(
                                      event,
                                      activeClient,
                                      row.language,
                                      source.id,
                                    )}
                            >
                              {source.kind === 'bundled' ? '·' : '⋮⋮'}
                            </span>
                            <input
                              type="checkbox"
                              class="metro-checkbox"
                              checked={source.enabled}
                              disabled={mutationLocked || source.kind === 'bundled'}
                              onchange={(event) =>
                                changeSourceEnabled(
                                  activeClient,
                                  row.language,
                                  source.id,
                                  (event.currentTarget as HTMLInputElement).checked,
                                )}
                              aria-label={t(locale, 'gameText.sourceEnabledAria', {
                                source: sourceName,
                                language: languageName,
                              })}
                              data-testid={`game-text-source-enabled-${row.language}-${source.id}`}
                            />
                            {#if source.kind === 'local'}
                              <button
                                type="button"
                                class="layer-toggle metro-icon-button metro-compact"
                                class:open={isLocalExpanded}
                                aria-expanded={isLocalExpanded}
                                aria-label={t(locale, 'gameText.localLayersAria', {
                                  language: languageName,
                                })}
                                title={t(locale, 'gameText.localLayers')}
                                onclick={() =>
                                  toggleLayers(activeClient, row.language)}
                                data-testid={`game-text-layers-toggle-${row.language}`}
                              >
                                <Icon name="chevron" size={14} />
                              </button>
                            {/if}
                            <span
                              class="source-name"
                              title={source.kind === 'import'
                                ? (source.name ?? sourceName)
                                : sourceName}
                              data-testid={`game-text-source-name-${row.language}-${source.id}`}
                            >
                              {sourceName}
                            </span>
                            {#if source.kind === 'download'}
                              {#if gameTextDisplayVersion(source.version)}
                                <span
                                  class="source-version"
                                  title={gameTextDisplayVersion(source.version)}
                                  data-testid={`game-text-source-version-${row.language}-${source.id}`}
                                >
                                  {gameTextDisplayVersion(source.version)}
                                </span>
                              {/if}
                            {/if}
                            {#if source.kind === 'import' ||
                              source.kind === 'local' ||
                              source.kind === 'download'}
                              <span
                                class="source-size"
                                data-testid={`game-text-source-size-${row.language}-${source.id}`}
                              >
                                {formatBytes(source.size ?? 0)}
                              </span>
                            {:else}
                              <span class="source-fixed">
                                {t(locale, 'gameText.bundledFixed')}
                              </span>
                            {/if}
                            {#if !source.enabled}
                              <span
                                class="disabled-badge"
                                data-testid={`game-text-source-disabled-${row.language}-${source.id}`}
                              >
                                {t(locale, 'gameText.sourceDisabled')}
                              </span>
                            {/if}
                            <span class="source-actions">
                              {#if source.kind !== 'bundled'}
                                <button
                                  type="button"
                                  class="mini metro-button metro-compact"
                                  disabled={mutationLocked || sourceIndex <= 0}
                                  aria-label={t(locale, 'gameText.moveUp', {
                                    source: sourceName,
                                  })}
                                  title={t(locale, 'gameText.moveUp', {
                                    source: sourceName,
                                  })}
                                  onclick={() =>
                                    moveSource(
                                      activeClient,
                                      row.language,
                                      source.id,
                                      -1,
                                    )}
                                  data-testid={`game-text-source-up-${row.language}-${source.id}`}
                                >
                                  ↑
                                </button>
                                <button
                                  type="button"
                                  class="mini metro-button metro-compact"
                                  disabled={mutationLocked ||
                                    sourceIndex < 0 ||
                                    sourceIndex >= movableSources.length - 1}
                                  aria-label={t(locale, 'gameText.moveDown', {
                                    source: sourceName,
                                  })}
                                  title={t(locale, 'gameText.moveDown', {
                                    source: sourceName,
                                  })}
                                  onclick={() =>
                                    moveSource(
                                      activeClient,
                                      row.language,
                                      source.id,
                                      1,
                                    )}
                                  data-testid={`game-text-source-down-${row.language}-${source.id}`}
                                >
                                  ↓
                                </button>
                              {/if}
                              {#if source.kind === 'import' || source.kind === 'download'}
                                <button
                                  type="button"
                                  class="mini metro-button metro-compact metro-danger"
                                  disabled={mutationLocked}
                                  aria-label={`${t(locale, 'gameText.delete')} ${sourceName}`}
                                  onclick={() =>
                                    requestDelete(
                                      activeClient,
                                      row.language,
                                      source.kind === 'import'
                                        ? 'import'
                                        : 'download',
                                      sourceName,
                                      source.kind === 'import'
                                        ? source.id
                                        : undefined,
                                    )}
                                  data-testid={source.kind === 'import'
                                    ? `game-text-delete-import-${row.language}-${source.id}`
                                    : `game-text-delete-download-${row.language}`}
                                >
                                  {t(locale, 'gameText.delete')}
                                </button>
                              {/if}
                            </span>
                          </div>
                          {#if source.kind === 'local' && isLocalExpanded}
                            <ol
                              class="layer-list"
                              data-testid={`game-text-layers-${row.language}`}
                            >
                              {#each layerList as layer (layer.id)}
                                {@const layerIndex = layerList.findIndex(
                                  (entry) => entry.id === layer.id,
                                )}
                                <li
                                  class="layer-item"
                                  class:disabled={!layer.enabled}
                                  data-layer-id={layer.id}
                                  data-testid={`game-text-layer-${row.language}-${layer.id}`}
                                >
                                  <span
                                    class="drag-handle"
                                    aria-hidden="true"
                                    title={t(locale, 'gameText.dragHandle')}
                                    data-testid={`game-text-layer-handle-${row.language}-${layer.id}`}
                                    onpointerdown={(event) =>
                                      startLayerDrag(
                                        event,
                                        activeClient,
                                        row.language,
                                        source.id,
                                        layer.id,
                                      )}
                                  >
                                    ⋮⋮
                                  </span>
                                  <input
                                    type="checkbox"
                                    class="metro-checkbox"
                                    checked={layer.enabled}
                                    disabled={mutationLocked}
                                    onchange={(event) =>
                                      changeLayerEnabled(
                                        activeClient,
                                        row.language,
                                        source.id,
                                        layer.id,
                                        (event.currentTarget as HTMLInputElement)
                                          .checked,
                                      )}
                                    aria-label={t(
                                      locale,
                                      'gameText.sourceEnabledAria',
                                      {
                                        source: layer.name,
                                        language: languageName,
                                      },
                                    )}
                                    data-testid={`game-text-layer-enabled-${row.language}-${layer.id}`}
                                  />
                                  <span
                                    class="layer-name"
                                    title={layer.name}
                                    data-testid={`game-text-layer-name-${row.language}-${layer.id}`}
                                  >
                                    {layer.name}
                                  </span>
                                  <span
                                    class="source-size"
                                    data-testid={`game-text-layer-size-${row.language}-${layer.id}`}
                                  >
                                    {formatBytes(layer.size ?? 0)}
                                  </span>
                                  {#if !layer.enabled}
                                    <span
                                      class="disabled-badge"
                                      data-testid={`game-text-layer-disabled-${row.language}-${layer.id}`}
                                    >
                                      {t(locale, 'gameText.sourceDisabled')}
                                    </span>
                                  {/if}
                                  <span class="source-actions">
                                    <button
                                      type="button"
                                      class="mini metro-button metro-compact"
                                      disabled={mutationLocked || layerIndex <= 0}
                                      aria-label={t(locale, 'gameText.moveUp', {
                                        source: layer.name,
                                      })}
                                      title={t(locale, 'gameText.moveUp', {
                                        source: layer.name,
                                      })}
                                      onclick={() =>
                                        moveLayer(
                                          activeClient,
                                          row.language,
                                          source.id,
                                          layer.id,
                                          -1,
                                        )}
                                      data-testid={`game-text-layer-up-${row.language}-${layer.id}`}
                                    >
                                      ↑
                                    </button>
                                    <button
                                      type="button"
                                      class="mini metro-button metro-compact"
                                      disabled={mutationLocked ||
                                        layerIndex < 0 ||
                                        layerIndex >= layerList.length - 1}
                                      aria-label={t(locale, 'gameText.moveDown', {
                                        source: layer.name,
                                      })}
                                      title={t(locale, 'gameText.moveDown', {
                                        source: layer.name,
                                      })}
                                      onclick={() =>
                                        moveLayer(
                                          activeClient,
                                          row.language,
                                          source.id,
                                          layer.id,
                                          1,
                                        )}
                                      data-testid={`game-text-layer-down-${row.language}-${layer.id}`}
                                    >
                                      ↓
                                    </button>
                                  </span>
                                </li>
                              {/each}
                            </ol>
                          {/if}
                        </li>
                      {/each}
                    </ol>
                    <div class="details-meta">
                      {#if localVersion || downloadVersion}
                        <div
                          class="row-versions"
                          data-testid={`game-text-versions-${row.language}`}
                        >
                          {#if localVersion}
                            <span
                              class="version"
                              data-testid={`game-text-version-local-${row.language}`}
                            >
                              {t(locale, 'gameText.sourceLocal')}
                              <span class="version-value">{localVersion}</span>
                            </span>
                          {/if}
                          {#if downloadVersion}
                            <span
                              class="version"
                              data-testid={`game-text-version-download-${row.language}`}
                            >
                              {t(locale, 'gameText.sourceDownload')}
                              <span class="version-value">{downloadVersion}</span>
                            </span>
                          {/if}
                        </div>
                      {/if}
                      {#if row.mirrors.length === 0}
                        <span class="mirror-official">
                          {t(locale, 'gameText.officialSource')}
                        </span>
                      {/if}
                    </div>
                    {#if row.mirrors.length > 0}
                      <div
                        class="mirror-priority"
                        data-testid={`game-text-mirror-language-${row.language}`}
                      >
                        <div class="mirror-heading">
                          <span class="metro-label">
                            {t(locale, 'gameText.downloadSource')}
                          </span>
                          <span
                            class="mirror-mode"
                            data-testid={`game-text-mirror-mode-${row.language}`}
                          >
                            {mirrorCustom
                              ? t(locale, 'gameText.mirrorCustom')
                              : t(locale, 'gameText.mirrorFollowingGlobal')}
                          </span>
                        </div>
                        <p class="help metro-help">
                          {t(locale, 'gameText.mirrorLanguageHelp')}
                        </p>
                        {#if priorities}
                          {#if mirrorCustom}
                            <MirrorOrderList
                              {locale}
                              order={mirrorDraft}
                              testidPrefix={`game-text-mirror-order-${row.language}`}
                              disabled={priorityLocked}
                              onMove={(mirror, direction) =>
                                moveOverrideMirror(
                                  row.language,
                                  mirror,
                                  direction,
                                )}
                            />
                            <div class="mirror-actions">
                              <button
                                type="button"
                                class="metro-button metro-compact metro-primary"
                                disabled={priorityLocked}
                                onclick={() =>
                                  void saveMirrorPriority(
                                    row.language,
                                    mirrorDraft,
                                  )}
                                data-testid={`game-text-mirror-save-${row.language}`}
                              >
                                {t(locale, 'gameText.mirrorSave')}
                              </button>
                              <button
                                type="button"
                                class="metro-button metro-compact"
                                disabled={priorityLocked}
                                onclick={() => followGlobal(row.language)}
                                data-testid={`game-text-mirror-follow-${row.language}`}
                              >
                                {t(locale, 'gameText.mirrorFollowGlobal')}
                              </button>
                            </div>
                          {:else}
                            <div class="mirror-following">
                              <span class="metro-label">
                                {t(locale, 'gameText.mirrorEffective')}
                              </span>
                              <MirrorOrderList
                                {locale}
                                order={effectiveMirrorOrder}
                                testidPrefix={`game-text-mirror-effective-${row.language}`}
                                readonly
                              />
                            </div>
                            <div class="mirror-actions">
                              <button
                                type="button"
                                class="metro-button metro-compact"
                                disabled={priorityLocked}
                                onclick={() => startCustomOrder(row.language)}
                                data-testid={`game-text-mirror-custom-${row.language}`}
                              >
                                {t(locale, 'gameText.mirrorCustomize')}
                              </button>
                            </div>
                          {/if}
                        {:else if priorityLoadError}
                          <p class="error" role="alert">
                            {t(
                              locale,
                              gameTextErrorMessageKey(priorityLoadError),
                            )}
                          </p>
                        {:else}
                          <p class="state small" role="status">
                            {t(locale, 'gameText.loading')}
                          </p>
                        {/if}
                      </div>
                    {/if}
                    <div class="details-actions">
                      <button
                        type="button"
                        class="metro-button metro-compact"
                        onclick={() =>
                          void resetSources(activeClient, row.language)}
                        disabled={mutationLocked}
                        aria-label={t(locale, 'gameText.resetAria', {
                          language: languageName,
                        })}
                        data-testid={`game-text-reset-${row.language}`}
                      >
                        {t(locale, 'gameText.resetDefaults')}
                      </button>
                    </div>
                  </div>
                {/if}
              </li>
            {/each}
          </ul>
          <p class="help metro-help">{t(locale, 'gameText.sourcesHint')}</p>
        {/if}
        </div>
      </div>

      <footer class="foot">
        <div class="line-setting">
          <span class="line-copy">
            {t(locale, 'gameText.autoUpdate')}
            <small>{t(locale, 'gameText.autoUpdateHelp')}</small>
          </span>
          <Switch
            checked={autoUpdate}
            onToggle={onToggleAutoUpdate}
            label={t(locale, 'gameText.autoUpdate')}
          />
        </div>
      </footer>
    </div>

    {#if confirmDelete}
      <div class="confirm-layer metro-overlay">
        <div
          class="confirm metro-dialog"
          role="alertdialog"
          aria-modal="true"
          aria-labelledby="game-text-delete-title"
          aria-describedby="game-text-delete-body"
        >
          <h3 id="game-text-delete-title" class="metro-dialog-title">
            {t(locale, 'gameText.deleteTitle')}
          </h3>
          <p id="game-text-delete-body" class="metro-body">
            {#if confirmDelete.source === 'import'}
              {t(locale, 'gameText.deleteImportBody', {
                language: LANGUAGE_ENDONYMS[confirmDelete.language],
                name: confirmDelete.name,
              })}
            {:else}
              {t(locale, 'gameText.deleteBody', {
                language: LANGUAGE_ENDONYMS[confirmDelete.language],
                source: t(locale, 'gameText.sourceDownload'),
              })}
            {/if}
          </p>
          <div class="confirm-actions metro-dialog-actions">
            <button
              type="button"
              class="metro-button"
              bind:this={confirmCancelButton}
              onclick={() => (confirmDelete = null)}
              data-testid="game-text-delete-cancel"
            >
              {t(locale, 'gameText.cancel')}
            </button>
            <button
              type="button"
              class="metro-button metro-danger"
              onclick={() => void deleteConfirmed()}
              disabled={locked}
              data-testid="game-text-delete-confirm"
            >
              {t(locale, 'gameText.confirmDelete')}
            </button>
          </div>
        </div>
      </div>
    {/if}
  </div>
</div>

<style>
  .manager-layer {
    position: fixed;
    inset: var(--titlebar-height) 0 0;
    z-index: 30;
    display: grid;
    place-items: center;
    padding: 12px;
  }

  .panel {
    position: relative;
    display: flex;
    flex-direction: column;
    width: min(840px, 94vw);
    max-height: calc(100vh - var(--titlebar-height) - 24px);
  }

  .head {
    display: flex;
    align-items: center;
    gap: 14px;
    flex: none;
    padding: 13px 18px 10px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .head h2 {
    margin: 0;
  }

  .body {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .panel-body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 14px 18px 12px;
    scrollbar-color: var(--scrollbar-thumb) var(--surface);
    scrollbar-width: thin;
  }

  .intro {
    margin: 0 0 10px;
  }

  .tabs {
    display: flex;
    gap: 2px;
    margin-top: 0;
  }

  .panel-content {
    --row-padding: 9px;
    --row-border: 1px;
  }

  .toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
    margin: 12px 0 2px;
  }

  .toolbar-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    min-width: 0;
    padding-inline-start: calc(var(--row-padding) + var(--row-border));
    gap: 6px;
  }

  .master-select {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    min-height: 28px;
    color: var(--text-secondary);
    font-size: 12px;
    white-space: nowrap;
    cursor: pointer;
    user-select: none;
  }

  .batch-state {
    margin: 7px 0 0;
    color: var(--text-secondary);
    font-size: 11.5px;
    line-height: 1.45;
  }

  .inline-progress {
    display: flex;
    min-width: 0;
    margin-top: 6px;
  }

  .storage {
    color: var(--text-muted);
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
  }

  .state {
    margin: 14px 0;
    color: var(--text-muted);
    font-size: 13px;
  }

  .state.small {
    margin: 4px 0;
  }

  .help {
    margin: 6px 0 0;
  }

  .mirror-global {
    margin-top: 8px;
    padding: 7px 9px;
    border: 1px solid var(--border-subtle);
    background: var(--control-bg);
    min-width: 0;
  }

  .mirror-global-toggle {
    justify-content: flex-start;
    gap: 6px;
    text-align: left;
  }

  .mirror-global-toggle :global(svg) {
    flex: none;
    transition: transform 0.15s ease;
  }

  .mirror-global-toggle.open :global(svg) {
    transform: rotate(90deg);
  }

  .mirror-global-body {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-top: 7px;
    padding-top: 7px;
    border-top: 1px solid var(--border-subtle);
    min-width: 0;
  }

  .mirror-status,
  .mirror-heading {
    display: flex;
    align-items: baseline;
    flex-wrap: wrap;
    gap: 4px 10px;
    min-width: 0;
    color: var(--text-muted);
    font-size: 11.5px;
    line-height: 1.45;
    overflow-wrap: anywhere;
  }

  .mirror-status {
    margin: 0;
  }

  .mirror-mode {
    color: var(--text-secondary);
  }

  .mirror-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    min-width: 0;
  }

  .mirror-priority {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
    padding: 7px 8px;
    border: 1px solid var(--border-subtle);
    background: var(--surface);
  }

  .mirror-priority .help {
    margin: 0;
  }

  .mirror-following {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }

  .notice {
    margin: 7px 0 0;
    color: var(--success-text);
    font-size: 11.5px;
    line-height: 1.45;
  }

  .error {
    margin: 7px 0 0;
    color: var(--danger-text);
    font-size: 11.5px;
    line-height: 1.45;
  }

  .rows {
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: 5px;
    margin: 9px 0 0;
    padding: 0;
  }

  .row {
    padding: 7px var(--row-padding);
    border: var(--row-border) solid var(--border-subtle);
    background: var(--control-bg);
    min-width: 0;
  }

  .row.failed {
    border-color: var(--error-border);
  }

  .row-main {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
    min-width: 0;
  }

  .select {
    display: inline-flex;
    align-items: center;
    flex: none;
  }

  .language-name {
    flex: none;
    min-width: 96px;
    font-family: 'Segoe UI Semibold', 'Microsoft YaHei UI', sans-serif;
    font-size: 13px;
    font-weight: 600;
    color: var(--text);
  }

  .row-meta {
    display: flex;
    align-items: baseline;
    flex: 1 1 140px;
    min-width: 0;
    flex-wrap: wrap;
    gap: 5px;
    color: var(--text-secondary);
    font-size: 11.5px;
  }

  .row-meta .source {
    flex: none;
  }

  .summary-detail {
    min-width: 0;
    max-width: 100%;
    color: var(--text-muted);
    overflow-wrap: anywhere;
  }

  .failed-mark {
    color: var(--danger-text);
    font-weight: 600;
  }

  .row-progress {
    display: flex;
    margin-top: 6px;
  }

  .import-failures {
    margin: 5px 0 0;
    padding: 0;
    list-style: none;
    color: var(--danger-text);
    font-size: 11.5px;
    line-height: 1.5;
    overflow-wrap: anywhere;
  }

  .row-error {
    margin: 5px 0 0;
    color: var(--danger-text);
    font-size: 11.5px;
    line-height: 1.5;
  }

  .row-actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 5px;
    flex: 0 1 auto;
    min-width: 0;
  }

  .chevron :global(svg) {
    transition: transform 0.15s ease;
  }

  .chevron.open :global(svg),
  .layer-toggle.open :global(svg) {
    transform: rotate(90deg);
  }

  .row-details {
    display: flex;
    flex-direction: column;
    gap: 7px;
    margin-top: 7px;
    padding-top: 7px;
    border-top: 1px solid var(--border-subtle);
    min-width: 0;
  }

  .order-help {
    margin: 0;
    color: var(--text-muted);
    font-size: 11.5px;
    line-height: 1.5;
  }

  .source-list,
  .layer-list {
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: 4px;
    margin: 0;
    padding: 0;
    min-width: 0;
  }

  .source-item {
    padding: 5px 7px;
    border: 1px solid var(--border-subtle);
    background: var(--surface);
    min-width: 0;
  }

  .source-item.disabled,
  .layer-item.disabled {
    border-style: dashed;
  }

  .source-item.disabled .source-name,
  .source-item.disabled .source-size,
  .source-item.disabled .source-version,
  .layer-item.disabled .layer-name,
  .layer-item.disabled .source-size {
    color: var(--text-muted);
  }

  .source-item.dragging {
    border-color: var(--metro-accent);
    background: var(--surface-hover);
  }

  .source-item.locked {
    background: transparent;
  }

  .source-row,
  .layer-item {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    min-width: 0;
  }

  .layer-list {
    margin: 5px 0 0 18px;
    padding-inline-start: 7px;
    border-left: 2px solid var(--metro-block-bg);
  }

  .layer-item {
    padding: 4px 5px;
    border: 1px solid transparent;
    background: var(--control-bg);
  }

  .drag-handle {
    display: inline-grid;
    place-items: center;
    flex: none;
    width: 16px;
    height: 22px;
    color: var(--text-muted);
    font-size: 11px;
    line-height: 1;
    letter-spacing: -2px;
    cursor: grab;
    user-select: none;
    touch-action: none;
  }

  .drag-handle.fixed {
    cursor: default;
    letter-spacing: 0;
    opacity: 0.6;
  }

  .drag-handle:active {
    cursor: grabbing;
  }

  .layer-toggle :global(svg) {
    transition: transform 0.15s ease;
  }

  .source-name {
    flex: 1 1 100px;
    min-width: 0;
    color: var(--text);
    font-size: 13px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }

  .layer-name {
    flex: 1 1 120px;
    min-width: 0;
    color: var(--text-secondary);
    font-size: 13px;
    overflow-wrap: anywhere;
  }

  .source-version,
  .source-size,
  .source-fixed {
    flex: none;
    color: var(--text-muted);
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
  }

  .source-fixed {
    font-style: italic;
  }

  .disabled-badge {
    flex: none;
    padding: 1px 5px;
    border: 1px solid var(--border);
    color: var(--text-muted);
    font-size: 11px;
    line-height: 1.3;
  }

  .source-actions {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 4px;
    flex: 0 1 auto;
    min-width: 0;
    margin-left: auto;
  }

  .mini.metro-button {
    min-width: 28px;
    padding-left: 8px;
    padding-right: 8px;
  }

  .details-meta {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 5px 12px;
  }

  .row-versions {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 12px;
    color: var(--text-muted);
    font-size: 11.5px;
    line-height: 1.4;
  }

  .version {
    display: inline-flex;
    flex-wrap: wrap;
    gap: 4px;
    min-width: 0;
  }

  .version-value {
    color: var(--text-secondary);
    font-variant-numeric: tabular-nums;
  }

  .mirror-official {
    color: var(--text-muted);
    font-size: 11.5px;
  }

  .details-actions {
    display: flex;
    justify-content: flex-end;
  }

  .foot {
    flex: none;
    padding: 9px 18px 11px;
    border-top: 1px solid var(--border-subtle);
  }

  .line-setting {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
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

  .confirm-layer {
    display: grid;
    place-items: center;
    padding: 20px;
  }

  .confirm {
    width: min(380px, 100%);
    max-height: 100%;
    overflow: auto;
    padding: 20px 22px 18px;
  }

  .confirm .metro-dialog-title {
    margin: 0 0 8px;
  }

  .confirm p {
    margin: 0;
  }

  .confirm-actions {
    margin-top: 14px;
  }

  @media (max-width: 1000px) {
    .panel {
      width: 94vw;
    }

    .head,
    .panel-body,
    .foot {
      padding-left: 14px;
      padding-right: 14px;
    }

    .panel-body {
      padding-top: 12px;
    }
  }
</style>
