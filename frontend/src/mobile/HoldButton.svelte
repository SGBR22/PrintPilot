<script lang="ts">
  /** Опасное действие: срабатывает после удержания, случайное касание безвредно. */
  import type { Snippet } from 'svelte';

  import { haptic } from './native';

  let { label, onhold, disabled = false, children }: { label: string; onhold: () => void; disabled?: boolean; children: Snippet } = $props();

  const HOLD_MS = 900;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let holding = $state(false);

  function start(): void {
    if (disabled || holding) return;
    holding = true;
    haptic('tick');
    timer = setTimeout(() => {
      holding = false;
      haptic('hold');
      onhold();
    }, HOLD_MS);
  }

  function stop(): void {
    clearTimeout(timer);
    holding = false;
  }

  $effect(() => stop);
</script>

<button
  type="button"
  class="hold"
  class:is-holding={holding}
  style:--hold="{HOLD_MS}ms"
  aria-label={label}
  {disabled}
  onpointerdown={start}
  onpointerup={stop}
  onpointerleave={stop}
  onpointercancel={stop}
  oncontextmenu={(event) => event.preventDefault()}
  onkeydown={(event) => (event.key === 'Enter' || event.key === ' ') && !event.repeat && start()}
  onkeyup={stop}
  onblur={stop}
>
  <i aria-hidden="true"></i><span>{@render children()}</span>
</button>

<style>
  .hold {
    position: relative;
    overflow: hidden;
    display: grid;
    place-items: center;
    min-height: 52px;
    padding: 0 18px;
    border: 1px solid var(--pp-danger);
    border-radius: var(--pp-radius);
    background: var(--pp-danger-soft);
    color: var(--pp-danger);
    font-weight: 600;
    touch-action: pan-y;
    user-select: none;
  }

  i {
    position: absolute;
    inset: 0;
    background: var(--pp-danger);
    transform: scaleX(0);
    transform-origin: left;
    transition: transform 160ms var(--pp-ease);
  }

  .is-holding i {
    transform: none;
    transition: transform var(--hold) linear;
  }

  span {
    position: relative;
  }

  .is-holding span {
    color: var(--pp-danger-ink);
  }
</style>
