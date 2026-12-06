<script lang="ts">
  /**
   * Окно «Что нового в 0.5.0». Показывается один раз (см. `whats-new.ts`),
   * не зависит от автопроверки обновлений и не ходит в сеть.
   */

  import { settingsHref } from '$app/router';
  import { t, tList } from '$lib/i18n';
  import { settingsState, updateSetting } from '$lib/stores/settings.svelte';
  import { systemState } from '$lib/stores/system.svelte';
  import Button from '$lib/ui/Button.svelte';
  import { shouldShowWhatsNew, WHATS_NEW_VERSION } from '$lib/whats-new/whats-new';

  let dialogElement = $state<HTMLDialogElement | null>(null);
  let closed = $state(false);

  const visible = $derived(
    !closed &&
      settingsState.loaded &&
      systemState.system !== null &&
      shouldShowWhatsNew(systemState.system.app_version, settingsState.values.whats_new_seen),
  );

  $effect(() => {
    if (visible && dialogElement && !dialogElement.open) dialogElement.showModal();
  });

  function markSeen(): void {
    if (closed) return;
    closed = true;
    void updateSetting('whats_new_seen', WHATS_NEW_VERSION);
  }

  function chooseTheme(): void {
    dialogElement?.close();
    window.location.hash = settingsHref('appearance').slice(1);
  }
</script>

{#if visible}
  <dialog
    bind:this={dialogElement}
    class="dialog"
    onclose={markSeen}
    aria-labelledby="whats-new-title"
  >
    <div class="dialog__body">
      <span class="pp-label">{t('whatsNew.kicker')}</span>
      <h2 id="whats-new-title">{t('whatsNew.title', { version: WHATS_NEW_VERSION })}</h2>
      <p class="dialog__lead">{t('whatsNew.lead')}</p>
      <ul class="dialog__list">
        {#each tList('whatsNew.items') as item (item)}
          <li>{item}</li>
        {/each}
      </ul>
    </div>

    <footer class="dialog__foot">
      <Button onclick={chooseTheme}>{t('whatsNew.chooseTheme')}</Button>
      <Button variant="solid" onclick={() => dialogElement?.close()}>{t('whatsNew.ok')}</Button>
    </footer>
  </dialog>
{/if}

<style>
  .dialog {
    width: min(520px, calc(100vw - 32px));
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
    gap: var(--pp-space-3);
    padding: var(--pp-space-5);
  }

  .dialog__body h2 {
    font-size: 20px;
    font-weight: 500;
  }

  .dialog__lead {
    color: var(--pp-ink-soft);
    max-width: 62ch;
  }

  .dialog__list {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-2);
    padding-left: var(--pp-space-5);
    list-style: disc;
    color: var(--pp-ink-soft);
  }

  .dialog__list li::marker {
    color: var(--pp-accent);
  }

  .dialog__foot {
    display: flex;
    justify-content: flex-end;
    gap: var(--pp-space-3);
    padding: var(--pp-space-4) var(--pp-space-5);
    border-top: 1px solid var(--pp-line);
  }
</style>
