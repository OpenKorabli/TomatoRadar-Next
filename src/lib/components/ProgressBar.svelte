<script lang="ts">
  import { t, type Locale } from '../i18n';
  import {
    transferPercent,
    type TransferProgress,
  } from '../progress';

  let {
    locale,
    label,
    progress,
    testid = 'progress',
  }: {
    locale: Locale;
    label: string;
    progress: TransferProgress | null | undefined;
    testid?: string;
  } = $props();

  const visible = $derived(progress?.state === 'running');
  const percent = $derived(visible ? transferPercent(progress) : null);
  const indeterminate = $derived(visible && percent === null);
</script>

{#if visible && progress}
  <div
    class="progress"
    role="progressbar"
    aria-label={label}
    aria-valuemin="0"
    aria-valuemax="100"
    aria-valuenow={indeterminate ? undefined : percent}
    aria-valuetext={indeterminate
      ? t(locale, 'progress.unknown')
      : `${percent}%`}
    aria-busy="true"
    data-testid={testid}
    data-state={progress.state}
    data-indeterminate={indeterminate ? 'true' : 'false'}
    data-received={progress.received}
    data-total={progress.total ?? ''}
  >
    <span class="track" aria-hidden="true">
      <span
        class="fill"
        class:indeterminate
        style:width={indeterminate ? undefined : `${percent}%`}
      ></span>
    </span>
    {#if !indeterminate}
      <span class="percent" aria-hidden="true">{percent}%</span>
    {/if}
  </div>
{/if}

<style>
  .progress {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    flex: 1;
  }

  .track {
    position: relative;
    flex: 1;
    height: 4px;
    min-width: 60px;
    overflow: hidden;
    background: var(--control-bg);
    border: 1px solid var(--border-subtle);
  }

  .fill {
    position: absolute;
    inset: 0 auto 0 0;
    background: var(--metro-accent);
    transition: width 120ms linear;
  }

  .fill.indeterminate {
    width: 40%;
    animation: progress-slide 1.1s ease-in-out infinite;
  }

  .percent {
    flex: none;
    min-width: 34px;
    color: var(--text-muted);
    font-size: 10px;
    font-variant-numeric: tabular-nums;
    text-align: right;
  }

  @keyframes progress-slide {
    0% {
      transform: translateX(-100%);
    }
    100% {
      transform: translateX(250%);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .fill {
      transition: none;
    }

    .fill.indeterminate {
      width: 55%;
      transform: translateX(40%);
      animation: none;
    }
  }
</style>
