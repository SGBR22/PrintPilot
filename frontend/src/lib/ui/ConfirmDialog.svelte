<script lang="ts">
  /** Подтверждение необратимого действия (удаление катушки). */

  import { onMount } from 'svelte';

  import { t } from '$lib/i18n';
  import Button from '$lib/ui/Button.svelte';

  let {
    title,
    message,
    confirmLabel,
    busyLabel,
    busy = false,
    onconfirm,
    oncancel,
  }: {
    title: string;
    message: string;
    confirmLabel: string;
    busyLabel?: string;
    busy?: boolean;
    onconfirm: () => void;
    oncancel: () => void;
  } = $props();

  let dialogElement = $state<HTMLDialogElement | null>(null);

  onMount(() => {
    dialogElement?.showModal();
  });
</script>

<dialog
  bind:this={dialogElement}
  class="dialog"
  onclose={() => oncancel()}
  aria-labelledby="confirm-dialog-title"
>
  <div class="dialog__body">
    <span class="pp-label">{t('common.confirm')}</span>
    <h2 id="confirm-dialog-title">{title}</h2>
    <p class="dialog__message">{message}</p>
  </div>

  <footer class="dialog__foot">
    <Button onclick={oncancel} disabled={busy}>{t('common.cancel')}</Button>
    <Button variant="solid" onclick={onconfirm} disabled={busy}>
      {busy ? (busyLabel ?? confirmLabel) : confirmLabel}
    </Button>
  </footer>
</dialog>

<style>
  .dialog {
    width: min(440px, calc(100vw - 32px));
    padding: 0;
    border: 1px solid var(--pp-line-strong);
    border-radius: var(--pp-radius);
    background: var(--pp-surface);
    color: var(--pp-ink);
  }

  .dialog::backdrop {
    background: rgba(10, 10, 10, 0.55);
  }

  .dialog__body {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-2);
    padding: var(--pp-space-5);
  }

  .dialog__body h2 {
    font-size: 18px;
    font-weight: 500;
  }

  .dialog__message {
    font-size: var(--pp-text-small);
    color: var(--pp-ink-soft);
  }

  .dialog__foot {
    display: flex;
    justify-content: flex-end;
    gap: var(--pp-space-3);
    padding: var(--pp-space-4) var(--pp-space-5);
    border-top: 1px solid var(--pp-line);
  }
</style>
