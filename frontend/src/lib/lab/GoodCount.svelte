<script lang="ts">
  /** Сколько деталей из одной печати вышло годными. */
  import { untrack } from 'svelte';

  import type { ItemCount } from '$lib/api/client';
  import { t } from '$lib/i18n';
  import Button from '$lib/ui/Button.svelte';

  import { countOf, MAX_QTY, whole } from './plan';

  let {
    contents,
    good,
    name,
    busy,
    onsave,
    oncancel,
  }: {
    contents: ItemCount[];
    good: ItemCount[];
    name: (item: string) => string;
    busy: boolean;
    onsave: (good: ItemCount[]) => void;
    oncancel?: () => void;
  } = $props();

  // Обновление списка печатей не должно стереть набранное.
  let draft = $state(untrack(() => contents.map(({ item, qty }) => ({ item, of: qty, qty: countOf(good, item) }))));

  function submit(event: SubmitEvent): void {
    event.preventDefault();
    onsave(draft.map(({ item, qty }) => ({ item, qty: whole(qty, 0) })));
  }
</script>

<form onsubmit={submit}>
  {#each draft as row (row.item)}
    <label>
      <span>{name(row.item)}</span>
      <span class="lab-count"><input class="lab-input" type="number" min="0" max={MAX_QTY} inputmode="numeric" bind:value={row.qty} />{t('lab.of', { total: row.of })}</span>
    </label>
  {/each}
  <div class="lab-row">
    <Button type="submit" disabled={busy}>{t('lab.save')}</Button>
    {#if oncancel}<Button onclick={oncancel}>{t('lab.cancel')}</Button>{/if}
  </div>
</form>

<style>
  form {
    display: grid;
    gap: 8px;
    max-width: 420px;
  }

  label {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    font-size: 14px;
  }

  label > span:first-child {
    min-width: 0;
    overflow-wrap: anywhere;
  }
</style>
