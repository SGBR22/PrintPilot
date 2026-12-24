<script lang="ts">
  /** Чему научился помощник: знания, удачный опыт, исправленные ошибки. */
  import { onMount } from 'svelte';

  import type { Episode, MemoryFact } from '$lib/api/client';
  import { editFact, forgetEpisode, forgetMemory, getExperience, getMemory, rememberFact } from '$lib/api/client';
  import { t } from '$lib/i18n';
  import Button from '$lib/ui/Button.svelte';
  import ConfirmDialog from '$lib/ui/ConfirmDialog.svelte';

  let { version = 0 }: { version?: number } = $props();

  let facts = $state<MemoryFact[]>([]);
  let episodes = $state<Episode[]>([]);
  const groups = $derived([
    { title: t('assistant.learning.good'), items: episodes.filter((item) => item.score > 0) },
    { title: t('assistant.learning.fixed'), items: episodes.filter((item) => item.score < 0 && item.correction) },
  ]);
  const total = $derived(groups.reduce((sum, group) => sum + group.items.length, facts.length));
  let draft = $state('');
  let editing = $state<{ id: number; text: string } | null>(null);
  let askClear = $state(false);
  let error = $state<string | null>(null);

  async function load(): Promise<void> {
    try {
      [facts, episodes] = await Promise.all([getMemory(), getExperience()]);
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

<!-- Выводы делаются в фоне после ответа: при открытии список обновляется. -->
<details class="memory" open ontoggle={() => void load()}>
  <summary>{t('assistant.learning.title')} <span class="pp-muted">({total})</span></summary>
  <p class="pp-muted">{t('assistant.learning.hint')}</p>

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

  {#if total === 0}
    <p class="pp-muted">{t('assistant.learning.empty')}</p>
  {:else}
    {#if facts.length > 0}<h3>{t('assistant.learning.facts')}</h3>{/if}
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
            <span class="memory__text">
              {fact.text}
              {#if fact.learned}<span class="pp-muted">· {t('assistant.learning.self')}</span>{/if}
            </span>
            <Button onclick={() => (editing = { id: fact.id, text: fact.text })}>
              {t('assistant.memory.edit')}
            </Button>
            <Button onclick={() => run(() => forgetMemory(fact.id))}>{t('assistant.memory.forget')}</Button>
          {/if}
        </li>
      {/each}
    </ul>
    {#each groups as group (group.title)}
      {#if group.items.length > 0}
        <h3>{group.title}</h3>
        <ul class="memory__list">
          {#each group.items as item (item.id)}
            <li>
              <span class="memory__text">
                {item.question}
                {#if item.correction}<span class="pp-muted">→ {item.correction}</span>{/if}
              </span>
              <Button onclick={() => run(() => forgetEpisode(item.id))}>{t('assistant.memory.forget')}</Button>
            </li>
          {/each}
        </ul>
      {/if}
    {/each}
    <div><Button onclick={() => (askClear = true)}>{t('assistant.memory.forgetAll')}</Button></div>
  {/if}
</details>

{#if askClear}
  <ConfirmDialog
    title={t('assistant.memory.forgetAllTitle')}
    message={t('assistant.memory.forgetAllHint')}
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

  .memory > :global(* + *) {
    margin-top: 10px;
  }

  .memory p,
  .memory h3 {
    margin-bottom: 0;
  }

  .memory h3 {
    font-size: 0.9rem;
    font-weight: 600;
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
