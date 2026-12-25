<script lang="ts">
  import type { Snippet } from 'svelte';

  let {
    variant = 'ghost',
    type = 'button',
    disabled = false,
    title,
    onclick,
    children,
  }: {
    variant?: 'ghost' | 'solid' | 'accent' | 'danger';
    type?: 'button' | 'submit';
    disabled?: boolean;
    title?: string;
    onclick?: (event: MouseEvent) => void;
    children?: Snippet;
  } = $props();
</script>

<button
  {type}
  class="btn"
  data-variant={variant}
  {disabled}
  {title}
  {onclick}
>
  {@render children?.()}
</button>

<style>
  .btn {
    display: inline-flex;
    align-items: center;
    gap: var(--pp-space-2);
    padding: var(--pp-space-2) var(--pp-space-4);
    border: 1px solid var(--pp-line-strong);
    border-radius: var(--pp-radius-control);
    font-family: var(--pp-label-font);
    font-size: 12px;
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
    color: var(--pp-ink);
    background: transparent;
    transition: background var(--pp-transition), color var(--pp-transition),
      border-color var(--pp-transition), transform var(--pp-motion-press) var(--pp-ease);
  }

  .btn:active:not(:disabled) {
    transform: scale(var(--pp-press-scale));
  }

  .btn:hover:not(:disabled) {
    border-color: var(--pp-ink);
  }

  .btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .btn[data-variant='accent'] {
    border-color: var(--pp-accent);
    background: var(--pp-accent-soft);
  }

  .btn[data-variant='danger'] {
    border-color: var(--pp-danger);
    color: var(--pp-danger);
  }

  .btn[data-variant='danger']:hover:not(:disabled) {
    border-color: var(--pp-danger);
    background: color-mix(in srgb, var(--pp-danger) 12%, transparent);
  }

  .btn[data-variant='solid'] {
    background: var(--pp-ink);
    border-color: var(--pp-ink);
    color: var(--pp-ink-inverse);
  }

  .btn[data-variant='solid']:hover:not(:disabled) {
    background: var(--pp-accent);
    border-color: var(--pp-accent);
    color: var(--pp-accent-ink);
  }
</style>
