<script lang="ts">
  /** Долговременная память помощника: просмотр, правка, удаление. */
  import { onMount } from 'svelte';

  import type { MemoryFact } from '$lib/api/client';
  import { editFact, forgetMemory, getMemory, rememberFact } from '$lib/api/client';
  import { t } from '$lib/i18n';
  import Button from '$lib/ui/Button.svelte';
  import ConfirmDialog from '$lib/ui/ConfirmDialog.svelte';

  let { version = 0 }: { version?: number } = $props();

  let facts = $state<MemoryFact[]>([]);
  let draft = $state('');
  let editing = $state<{ id: number; text: string } | null>(null);
  let askClear = $state(false);
  let error = $state<string | null>(null);

  async function load(): Promise<void> {
    try {
      facts = await getMemory();
    } catch (cause) {
      error = cause instanceof Error ? cause.message : String(cause);
    }
  }

  async function run(work: () => Promise<void>): Promise<void> {
    error = null;
    try {
      await work();
    } catch (cause) {
      error = cause instanceof Error ? cause.message : String(cause);
    }
    await load();
  }

  onMount(load);
  // Помощник мог запомнить что-то в последнем ответе.
  $effect(() => {
    if (version > 0) void load();
  });
</script>

<details class="memory">
  <summary>{t('assistant.memory.title')} <span class="pp-muted">({facts.length})</span></summary>
  <p class="pp-muted">{t('assistant.memory.hint')}</p>

  <form
    class="memory__add"
    onsubmit={(event) => {
      event.preventDefault();
      const text = draft.trim();
      if (text === '') return;
      draft = '';
      void run(() => rememberFact(text));
    }}
  >
    <input
      bind:value={draft}
      maxlength="300"
      placeholder={t('assistant.memory.placeholder')}
      aria-label={t('assistant.memory.placeholder')}
    />
    <Button type="submit" disabled={draft.trim() === ''}>{t('assistant.memory.add')}</Button>
  </form>

  {#if error}<p class="memory__error" role="alert">{error}</p>{/if}

  {#if facts.length === 0}
    <p class="pp-muted">{t('assistant.memory.empty')}</p>
  {:else}
    <ul class="memory__list">
      {#each facts as fact (fact.id)}
        <li>
          {#if editing?.id === fact.id}
            <input bind:value={editing.text} maxlength="300" aria-label={t('assistant.memory.edit')} />
            <Button
              onclick={() => {
                const next = editing;
                editing = null;
                if (next) void run(() => editFact(next.id, next.text));
              }}>{t('assistant.memory.save')}</Button
            >
            <Button onclick={() => (editing = null)}>{t('assistant.memory.cancel')}</Button>
          {:else}
            <span class="memory__text">{fact.text}</span>
            <Button onclick={() => (editing = { id: fact.id, text: fact.text })}>
              {t('assistant.memory.edit')}
            </Button>
            <Button onclick={() => run(() => forgetMemory(fact.id))}>{t('assistant.memory.forget')}</Button>
          {/if}
        </li>
      {/each}
    </ul>
    <div><Button onclick={() => (askClear = true)}>{t('assistant.memory.forgetAll')}</Button></div>
  {/if}
</details>

{#if askClear}
  <ConfirmDialog
    title={t('assistant.memory.forgetAllTitle')}
    message={t('assistant.memory.forgetAllHint', { count: facts.length })}
    confirmLabel={t('assistant.memory.forgetAll')}
    onconfirm={() => {
      askClear = false;
      void run(() => forgetMemory());
    }}
    oncancel={() => (askClear = false)}
  />
{/if}

<style>
  .memory {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 14px 16px;
    background: var(--pp-surface);
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius-lg);
  }

  .memory p {
    margin: 0;
  }

  .memory summary {
    cursor: pointer;
    font-weight: 600;
  }

  .memory__add,
  .memory__list li {
    display: flex;
    gap: 8px;
    align-items: center;
  }

  .memory input {
    flex: 1;
    min-width: 0;
    padding: 8px 10px;
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius);
    background: var(--pp-surface-2);
    color: inherit;
    font: inherit;
  }

  .memory__list {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .memory__text {
    flex: 1;
    overflow-wrap: anywhere;
  }

  .memory__error {
    margin: 0;
    color: var(--pp-danger);
  }
</style>
