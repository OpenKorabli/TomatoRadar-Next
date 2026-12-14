<script lang="ts">
  import type { ShipClassKey } from '../stats';

  /**
   * Original Korabli team-marker geometry from the battle HUD ship-class
   * symbols. Only the fill changes per team; the dark outline is fixed.
   */
  const OUTLINE =
    'M18.5 8H4V19H18.5L23.5788 14.4291C24.1305 13.9326 24.1305 13.0674 23.5788 12.5709L18.5 8Z';
  const HULL =
    'M6.65126 8.17923C6.21905 8.06029 5.77281 8 5.32453 8H4V19H5.32453C5.77281 19 6.21905 18.9397 6.65126 18.8208L22.5 14.459C23.4555 14.1766 23.4555 12.8234 22.5 12.541L6.65126 8.17923Z';

  const SHAPES: Record<ShipClassKey, string[]> = {
    carrier: [
      'M18 9H16V18H18L23 13.5L18 9Z',
      'M15 14V18H5V14H15Z',
      'M5 13V9H15V13H5Z',
    ],
    battleship: [
      'M14 9H16.5L11.5 18H9L14 9Z',
      'M12.5 9H5V18H7.5L12.5 9Z',
      'M13 18H18L23 13.5L18 9L13 18Z',
    ],
    cruiser: [
      'M16 9H18L23 13.5L18 18H11L16 9Z',
      'M14.5 9L9.5 18H5V9H14.5Z',
    ],
    destroyer: ['M5 9V18H5.5L22 13.5L5.5 9H5Z'],
    submarine: [
      'M5.5 18H5V9H5.5L7 9.42188V17.5781L5.5 18Z',
      'M8.5 17.1562V9.84375L22 13.5L8.5 17.1562Z',
    ],
    auxiliary: ['M18 9H5V18H18L23 13.5L18 9Z'],
  };

  const HULL_CLASSES: ShipClassKey[] = ['destroyer', 'submarine'];

  let {
    shipClass,
    tone,
  }: { shipClass: ShipClassKey; tone: 'ally' | 'enemy' } = $props();

  const outline = $derived(HULL_CLASSES.includes(shipClass) ? HULL : OUTLINE);
  const teamFill = $derived(tone === 'ally' ? '#5EDABB' : '#F25755');
</script>

<svg
  class="ship-class-svg"
  width="26"
  height="26"
  viewBox="0 0 28 28"
  fill="none"
  aria-hidden="true"
  focusable="false"
  data-ship-class={shipClass}
>
  <path
    class="outline"
    fill-rule="evenodd"
    clip-rule="evenodd"
    d={outline}
    fill="#333333"
  />
  {#each SHAPES[shipClass] as shape}
    <path class="fill" d={shape} fill={teamFill} />
  {/each}
</svg>

<style>
  .ship-class-svg {
    display: block;
    flex: none;
    width: var(--ship-class-size, 26px);
    height: var(--ship-class-size, 26px);
    overflow: visible;
  }
</style>
