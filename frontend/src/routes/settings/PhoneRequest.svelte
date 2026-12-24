<script lang="ts">
  /** Телефон просит доступ: вопрос виден на любом экране. */
  import { answerMobile } from '$lib/api/client';
  import { errorMessage } from '$lib/api/errors';
  import { t } from '$lib/i18n';
  import { revision } from '$lib/stores/changes.svelte';
  import { loadMobile, mobileState } from '$lib/stores/mobile.svelte';
  import Button from '$lib/ui/Button.svelte';

  let busy = $state(false);
  let error = $state('');

  $effect(() => {
    void revision('devices');
    void loadMobile();
  });

  async function answer(id: string, accept: boolean): Promise<void> {
    busy = true;
    error = '';
    try {
      await answerMobile(id, accept);
    } catch (cause) {
      error = errorMessage(cause);
    } finally {
      busy = false;
      await loadMobile();
    }
  }
</script>

{#each mobileState.view?.pending ?? [] as item (item.id)}
  <div class="card" role="alertdialog" tabindex="-1" aria-label={t('phone.request.title')}>
    <strong>{t('phone.request.title')}</strong>
    <p>{t('phone.request.text', { name: item.name, address: item.address })}</p>
    {#if error}<p class="bad" role="alert">{error}</p>{/if}
    <div class="actions">
      <Button variant="solid" disabled={busy} onclick={() => void answer(item.id, true)}>{t('phone.request.allow')}</Button>
      <Button disabled={busy} onclick={() => void answer(item.id, false)}>{t('phone.request.deny')}</Button>
    </div>
  </div>
{/each}

<style>
  .card {
    display: grid;
    gap: 10px;
    padding: 16px 18px;
    border: 1px solid var(--pp-accent);
    border-radius: var(--pp-radius-lg);
    background: var(--pp-surface-opaque, var(--pp-surface));
    box-shadow: var(--pp-shadow-hover);
    font-size: 14px;
  }

  .actions {
    display: flex;
    gap: 8px;
  }

  .bad {
    color: var(--pp-danger);
  }
</style>
