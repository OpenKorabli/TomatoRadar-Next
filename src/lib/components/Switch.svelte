<script lang="ts">
  let {
    checked,
    onToggle,
    label,
  }: { checked: boolean; onToggle: () => void; label: string } = $props();
</script>

<button
  type="button"
  class="switch"
  class:checked
  role="switch"
  aria-checked={checked}
  aria-label={label}
  title={label}
  onclick={onToggle}
>
  <span class="track" aria-hidden="true"><span class="thumb"></span></span>
</button>

<style>
  .switch {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    flex: none;
    padding: 2px 0;
    border: 0;
    background: transparent;
    color: var(--text-muted);
    font: inherit;
    cursor: pointer;
  }

  .track {
    position: relative;
    display: block;
    width: 36px;
    height: 18px;
    border: 1.5px solid var(--metro-block-bg);
    background: var(--metro-block-bg);
  }

  .thumb {
    position: absolute;
    top: 3px;
    left: 3px;
    width: 10px;
    height: 10px;
    background: var(--metro-block-text);
  }

  .checked .track {
    border-color: var(--metro-accent);
    background: var(--metro-accent);
  }

  .checked .thumb {
    background: var(--metro-on-accent);
    transform: translateX(17px);
  }

  .switch:hover .track,
  .switch:focus .track,
  .switch:focus-visible .track {
    border-color: var(--metro-block-hover);
    background: var(--metro-block-hover);
  }

  .switch:hover .thumb,
  .switch:focus .thumb,
  .switch:focus-visible .thumb {
    background: var(--metro-accent);
  }

  .checked:hover .thumb,
  .checked:focus .thumb,
  .checked:focus-visible .thumb {
    background: var(--metro-on-accent);
  }

  .checked:hover .track,
  .checked:focus .track,
  .checked:focus-visible .track {
    border-color: var(--metro-accent-hover);
    background: var(--metro-accent-hover);
  }

  .switch:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 3px;
  }
</style>
