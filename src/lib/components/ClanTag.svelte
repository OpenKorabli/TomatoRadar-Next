<script lang="ts">
  import type { Row } from '../stats';

  let { row }: { row: Row } = $props();
  const clan = $derived(row.bot ? null : row.player.clan);
  const color = $derived(
    clan?.color ? '#' + clan.color.toString(16).padStart(6, '0') : null,
  );
</script>

{#if clan?.tag}
  <span class="clan-tag" style:--clan-color={color}>[{clan.tag}]</span>{' '}
{/if}

<style>
  .clan-tag {
    font-size: 0.94em;
    white-space: nowrap;
    color: var(--clan-color, var(--text-secondary));
  }

  :global(:root[data-theme='light']) .clan-tag {
    color: color-mix(in srgb, var(--clan-color, var(--text)) 50%, black);
  }
</style>
