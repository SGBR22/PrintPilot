<script lang="ts">
  import { onMount } from 'svelte';

  import { fetchPrinterFrame } from '$lib/api/client';
  import type { PrinterSnapshot } from '$lib/api/printers';
  import { t } from '$lib/i18n';

  let { snapshot }: { snapshot: PrinterSnapshot } = $props();

  let frame = $state<string | null>(null);
  let failed = $state(false);
  let waiting = $state(true);

  const available = $derived(snapshot.capabilities.camera && snapshot.connection === 'connected');
  const printerId = $derived(snapshot.printer.id);

  onMount(() => {
    let stopped = false;
    let timer: ReturnType<typeof setTimeout> | null = null;

    const revoke = () => {
      if (frame) {
        URL.revokeObjectURL(frame);
        frame = null;
      }
    };

    const tick = async () => {
      if (stopped) return;
      // Скрытая вкладка не должна держать поток к принтеру.
      if (typeof document !== 'undefined' && document.hidden) {
        timer = setTimeout(tick, 2_000);
        return;
      }
      if (!available) {
        timer = setTimeout(tick, 2_000);
        return;
      }
      try {
        const blob = await fetchPrinterFrame(printerId);
        if (stopped) return;
        revoke();
        frame = URL.createObjectURL(blob);
        failed = false;
        waiting = false;
      } catch {
        if (!stopped) {
          failed = true;
          waiting = false;
        }
      }
      if (!stopped) timer = setTimeout(tick, 1_000);
    };

    void tick();
    return () => {
      stopped = true;
      if (timer) clearTimeout(timer);
      revoke();
    };
  });
</script>

<div class="camera">
  {#if frame}
    <img src={frame} alt={t('printers.widget.camera.title')} />
  {:else if !snapshot.capabilities.camera}
    <p class="camera__state">{t('printers.camera_unavailable')}</p>
  {:else if failed}
    <p class="camera__state">{t('printers.camera_unavailable')}</p>
  {:else if waiting}
    <p class="camera__state">{t('printers.camera_wait')}</p>
  {/if}
</div>

<style>
  .camera {
    display: grid;
    place-items: center;
    height: 100%;
    min-height: 0;
    background: var(--pp-surface-inverse);
    border-radius: var(--pp-radius-sm);
    overflow: hidden;
  }

  img {
    width: 100%;
    height: 100%;
    object-fit: contain;
    display: block;
  }

  .camera__state {
    color: var(--pp-ink-inverse);
    opacity: 0.75;
    font-family: var(--pp-font-mono);
    font-size: var(--pp-text-small);
    text-align: center;
    padding: var(--pp-space-3);
  }
</style>
