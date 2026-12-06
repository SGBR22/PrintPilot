<script lang="ts">
  let {
    status,
    label,
    compact = false,
  }: {
    status: 'online' | 'offline' | 'connecting';
    label: string;
    /** Только точка: для свёрнутого сайдбара. */
    compact?: boolean;
  } = $props();
</script>

<span class="status" data-status={status} title={compact ? label : undefined}>
  <span class="status__dot" aria-hidden="true"></span>
  {#if !compact}
    <span class="status__text">{label}</span>
  {/if}
</span>

<style>
  .status {
    display: inline-flex;
    align-items: center;
    gap: var(--pp-space-2);
    font-family: var(--pp-label-font);
    font-size: var(--pp-label-size);
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
    color: var(--pp-ink-muted);
    white-space: nowrap;
  }

  .status__dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    border: 1px solid var(--pp-line-strong);
    background: transparent;
  }

  .status[data-status='online'] .status__dot {
    background: var(--pp-success);
    border-color: var(--pp-success);
  }

  .status[data-status='online'] {
    color: var(--pp-success);
  }

  .status[data-status='offline'] .status__dot {
    border-color: var(--pp-danger);
    background: var(--pp-danger-soft);
  }

  .status[data-status='offline'] {
    color: var(--pp-danger);
  }

  .status[data-status='connecting'] .status__dot {
    animation: pulse 1.4s ease-in-out infinite;
  }

  @keyframes pulse {
    0%,
    100% {
      opacity: 0.3;
    }
    50% {
      opacity: 1;
    }
  }
</style>
