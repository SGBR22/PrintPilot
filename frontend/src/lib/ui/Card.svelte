<script lang="ts">
  import type { Snippet } from 'svelte';

  let {
    label,
    title,
    children,
    accent = false,
  }: {
    label?: string;
    title?: string;
    children?: Snippet;
    accent?: boolean;
  } = $props();
</script>

<section class="card" class:card--accent={accent}>
  {#if label || title}
    <header class="card__head">
      {#if label}<span class="pp-label">{label}</span>{/if}
      {#if title}<h2 class="card__title">{title}</h2>{/if}
    </header>
  {/if}
  <div class="card__body">
    {@render children?.()}
  </div>
</section>

<style>
  .card {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-4);
    padding: var(--pp-space-5);
    background: var(--pp-card, var(--pp-surface));
    border: var(--pp-card-border);
    box-shadow: var(--pp-shadow);
    backdrop-filter: var(--pp-glass-blur);
    border-radius: var(--pp-radius);
  }

  .card--accent {
    border-color: var(--pp-card-hover-line);
    background:
      radial-gradient(var(--pp-bg-grid) 1px, transparent 1px) 0 0 / 14px 14px,
      var(--pp-surface);
  }

  .card__head {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-1);
  }

  .card__title {
    font-size: 18px;
    font-weight: 500;
  }

  .card__body {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-3);
    min-height: 0;
  }
</style>
