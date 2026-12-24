<script lang="ts">
  import {
    mdiArrowRightBoldCircleOutline,
    mdiCellphoneLink,
    mdiChartBoxOutline,
    mdiChartLine,
    mdiChevronLeft,
    mdiChevronRight,
    mdiClose,
    mdiCheck,
    mdiContentCopy,
    mdiMinus,
    mdiPlus,
    mdiCog,
    mdiFolderPlay,
    mdiHome,
    mdiInformationOutline,
    mdiPause,
    mdiPlay,
    mdiPlayBoxOutline,
    mdiQrcode,
    mdiRadar,
    mdiRefresh,
  } from '@mdi/js';

  type IconName =
    | 'open'
    | 'monitor'
    | 'settings'
    | 'info'
    | 'resume'
    | 'back'
    | 'chevron'
    | 'chart'
    | 'chart-off'
    | 'retry'
    | 'home'
    | 'folder'
    | 'check'
    | 'minus'
    | 'plus'
    | 'close'
    | 'pause'
    | 'play'
    | 'qrcode'
    | 'copy'
    | 'devices';

  const PATHS: Record<IconName, string> = {
    open: mdiPlayBoxOutline,
    monitor: mdiRadar,
    settings: mdiCog,
    info: mdiInformationOutline,
    resume: mdiArrowRightBoldCircleOutline,
    back: mdiChevronLeft,
    chevron: mdiChevronRight,
    chart: mdiChartLine,
    'chart-off': mdiChartBoxOutline,
    retry: mdiRefresh,
    home: mdiHome,
    folder: mdiFolderPlay,
    check: mdiCheck,
    minus: mdiMinus,
    plus: mdiPlus,
    close: mdiClose,
    pause: mdiPause,
    play: mdiPlay,
    qrcode: mdiQrcode,
    copy: mdiContentCopy,
    devices: mdiCellphoneLink,
  };

  let { name, size = 32 }: { name: IconName; size?: number } = $props();
</script>

<svg
  class="icon"
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill="currentColor"
  aria-hidden="true"
  focusable="false"
  data-icon={name}
>
  <path d={PATHS[name]} />
</svg>

<style>
  .icon {
    display: block;
    flex: none;
  }
</style>
