<script lang="ts">
  import { onMount } from 'svelte';

  import {
    fetchPrinterFrame,
    getCameraCertificate,
    trustCameraCertificate,
  } from '$lib/api/client';
  import { isApiError } from '$lib/api/errors';
  import type { PrinterSnapshot } from '$lib/api/printers';
  import { t } from '$lib/i18n';

  import { cameraMessage } from '../format';

  let { snapshot, showAge = false }: { snapshot: PrinterSnapshot; showAge?: boolean } = $props();

  let frame = $state<string | null>(null);
  let takenAt = $state(0);
  let now = $state(0);
  const age = $derived(Math.floor((now - takenAt) / 1000));

  // Связь пропала, а последний кадр остался: он не должен сойти за свежий.
  $effect(() => {
    if (!showAge) return;
    const timer = setInterval(() => (now = Date.now()), 1000);
    return () => clearInterval(timer);
  });

  let error = $state<string>('');
  let waiting = $state(true);
  let fingerprint = $state('');
  let trusted = $state(false);
  let busy = $state(false);

  const mode = $derived(snapshot.capabilities.camera_mode);
  const available = $derived(
    snapshot.capabilities.camera &&
      snapshot.connection === 'connected' &&
      (mode === 'local' || mode === 'cloud_via_lan'),
  );
  const needsTrust = $derived(error === 'printer_camera_trust');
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
      if (typeof document !== 'undefined' && document.hidden) {
        timer = setTimeout(tick, 2_000);
        return;
      }
      if (!available || needsTrust) {
        timer = setTimeout(tick, 2_000);
        return;
      }
      try {
        const blob = await fetchPrinterFrame(printerId);
        if (stopped) return;
        revoke();
        frame = URL.createObjectURL(blob);
        takenAt = Date.now();
        error = '';
        waiting = false;
      } catch (cause) {
        if (stopped) return;
        error = isApiError(cause) ? cause.code : 'printer_camera_offline';
        waiting = false;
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

  async function inspect() {
    busy = true;
    try {
      fingerprint = await getCameraCertificate(printerId);
      trusted = false;
    } catch (cause) {
      error = isApiError(cause) ? cause.code : 'printer_camera_offline';
    } finally {
      busy = false;
    }
  }

  async function confirmTrust() {
    if (!trusted) return;
    busy = true;
    try {
      await trustCameraCertificate(printerId, fingerprint);
      error = '';
      fingerprint = '';
      waiting = true;
    } catch (cause) {
      error = isApiError(cause) ? cause.code : 'printer_camera_offline';
    } finally {
      busy = false;
    }
  }
</script>

<div class="camera" class:has-frame={Boolean(frame)}>
  {#if frame}
    <img src={frame} alt={t('printers.widget.camera.title')} />
    {#if showAge && age >= 3}<span class="camera__age">{t('m.camera.age', { seconds: age })}</span>{/if}
  {:else if mode === 'rtsp'}
    <p class="camera__state">{t('printers.camera_rtsp')}</p>
  {:else if mode === 'none'}
    <p class="camera__state">{t('printers.camera_unavailable')}</p>
  {:else if needsTrust}
    <div class="camera__trust">
      <p>{t('printers.camera_trust_hint')}</p>
      {#if fingerprint}
        <code>{fingerprint}</code>
        <label class="check">
          <input type="checkbox" bind:checked={trusted} />
          {t('printers.camera_trust_confirm')}
        </label>
        <button type="button" class="action" disabled={busy || !trusted} onclick={confirmTrust}>
          {t('printers.verify')}
        </button>
      {:else}
        <button type="button" class="action" disabled={busy} onclick={inspect}>
          {t('printers.camera_trust_inspect')}
        </button>
      {/if}
    </div>
  {:else if error === 'printer_camera_code'}
    <p class="camera__state">{t('printers.camera_code')}</p>
  {:else if error === 'printer_camera_offline'}
    <p class="camera__state">{t('printers.camera_offline')}</p>
  {:else if waiting}
    <p class="camera__state">{cameraMessage(snapshot)}</p>
  {:else if error}
    <p class="camera__state">{t('printers.camera_unavailable')}</p>
  {/if}
</div>

<style>
  .camera {
    position: relative;
    display: grid;
    place-items: center;
    height: 100%;
    min-height: 0;
    background: var(--pp-surface-2);
    border: 1px dashed var(--pp-line-strong);
    border-radius: var(--pp-radius-sm);
    overflow: hidden;
  }

  .camera.has-frame {
    background: #000;
    border-color: var(--pp-line-strong);
    border-style: solid;
  }

  /* Кадр вписывается целиком: абсолютное позиционирование не даёт картинке
     растянуть ячейку grid по своей натуральной высоте и обрезаться. */
  img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: contain;
    display: block;
  }

  .camera__age {
    position: absolute;
    left: 10px;
    bottom: 10px;
    padding: 4px 10px;
    border-radius: 999px;
    border: 1px solid #ff8a80;
    background: rgb(0 0 0 / 0.8);
    color: #ffb4ab;
    font-size: 13px;
    font-variant-numeric: tabular-nums;
  }

  .camera__state {
    color: var(--pp-ink-muted);
    font-family: var(--pp-font-data);
    font-size: var(--pp-text-small);
    text-align: center;
    padding: var(--pp-space-3);
    max-width: 34ch;
  }

  .camera__trust {
    display: grid;
    gap: var(--pp-space-2);
    justify-items: start;
    padding: var(--pp-space-3);
    font-size: var(--pp-text-small);
  }

  .camera__trust code {
    font-family: var(--pp-font-mono);
    font-size: 11px;
    overflow-wrap: anywhere;
  }

  .check {
    display: flex;
    align-items: center;
    gap: var(--pp-space-2);
    color: var(--pp-ink-muted);
    font-size: 11px;
  }

  .action {
    padding: 5px 12px;
    border: 1px solid var(--pp-line-strong);
    border-radius: 999px;
    font-family: var(--pp-label-font);
    font-size: var(--pp-label-size);
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
  }

  .action:hover:not(:disabled) {
    border-color: var(--pp-accent);
    color: var(--pp-accent);
  }

  .action:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
</style>
