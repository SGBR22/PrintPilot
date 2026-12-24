<script lang="ts">
  /** Карточка заметки или эксперимента: открывается нажатием. */
  import type { Snippet } from 'svelte';

  import type { LabNote } from '$lib/api/client';
  import { formatDate } from '$lib/format';
  import type { LocaleCode } from '$lib/i18n';
  import { settingsState } from '$lib/stores/settings.svelte';

  import Rating from './Rating.svelte';

  let {
    note,
    context = '',
    onopen,
    children,
  }: { note: LabNote; context?: string; onopen: () => void; children?: Snippet } = $props();

  const params = $derived(Object.entries(note.params));
</script>

<article class="note">
  <button type="button" class="open" onclick={onopen}><span>{note.title}</span></button>
  <p class="meta">
    {formatDate(note.updated_at, settingsState.values.locale as LocaleCode)}{context ? ` · ${context}` : ''}
  </p>
  {#if params.length > 0}
    <dl>
      {#each params as [key, value] (key)}
        <div><dt>{key}</dt><dd>{value}</dd></div>
      {/each}
    </dl>
  {/if}
  {#if note.result}<p class="text">{note.result}</p>{/if}
  {#if note.body}<p class="text soft">{note.body}</p>{/if}
  {#if note.rating || note.tags.length > 0 || children}
    <footer>
      <Rating value={note.rating} />
      {#if note.tags.length > 0}<span class="lab-tags">{#each note.tags as tag (tag)}<span>{tag}</span>{/each}</span>{/if}
      {@render children?.()}
    </footer>
  {/if}
</article>

<style>
  .note {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: var(--pp-space-4) var(--pp-space-5);
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius-lg);
    background: var(--pp-surface);
    transition: border-color 160ms var(--pp-ease);
  }

  .note:hover {
    border-color: var(--pp-line-strong);
  }

  .open {
    text-align: left;
    font-size: 16px;
    font-weight: 550;
    line-height: 1.3;
    overflow-wrap: anywhere;
  }

  /* Нажимается вся карточка, а имя у кнопки — заголовок. */
  .open::after {
    content: '';
    position: absolute;
    inset: 0;
    border-radius: inherit;
  }

  .meta {
    margin-top: -6px;
    color: var(--pp-ink-muted);
    font-size: 12px;
  }

  dl {
    display: grid;
    margin: 0;
  }

  dl div {
    display: flex;
    justify-content: space-between;
    gap: 16px;
    padding: 6px 0;
    border-top: 1px solid var(--pp-line);
    font-size: 13px;
  }

  dt {
    color: var(--pp-ink-soft);
  }

  dd {
    margin: 0;
    text-align: right;
    font-variant-numeric: tabular-nums;
    overflow-wrap: anywhere;
  }

  .text {
    display: -webkit-box;
    overflow: hidden;
    font-size: 14px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 6;
    line-clamp: 6;
  }

  .soft {
    color: var(--pp-ink-soft);
  }

  footer {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 12px;
    margin-top: auto;
    padding-top: 4px;
  }

  footer > :global(label) {
    position: relative;
    z-index: 1;
    margin-left: auto;
  }
</style>
