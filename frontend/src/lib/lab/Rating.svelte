<script lang="ts">
  import { t } from '$lib/i18n';

  import Icon from './Icon.svelte';

  let { value, onchange }: { value: number | null; onchange?: (value: number | null) => void } = $props();
</script>

{#if onchange}
  <span class="stars" role="group" aria-label={t('lab.field.rating')}>
    {#each [1, 2, 3, 4, 5] as star (star)}
      <button
        type="button"
        class:on={star <= (value ?? 0)}
        aria-pressed={star === value}
        aria-label={t('lab.rating.of', { value: star })}
        onclick={() => onchange(star === value ? null : star)}><Icon name="star" size={22} filled={star <= (value ?? 0)} /></button
      >
    {/each}
  </span>
{:else if value}
  <span class="stars" role="img" aria-label={t('lab.rating.of', { value })}>
    {#each [1, 2, 3, 4, 5] as star (star)}
      <span class:on={star <= value}><Icon name="star" size={15} filled={star <= value} /></span>
    {/each}
  </span>
{/if}

<style>
  .stars {
    display: inline-flex;
    gap: 2px;
  }

  .stars > * {
    display: grid;
    color: var(--pp-line-strong);
  }

  .stars > button {
    padding: 3px;
  }

  .stars > .on,
  .stars > button:hover {
    color: var(--pp-accent);
  }
</style>
