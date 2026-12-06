<script lang="ts">
  /**
   * Плашка-слайдер стола: Z− / Z+ с шагом джойстика.
   *
   * Стол P1S двигается только по Z, поэтому это не второй джойстик,
   * а пружинящая плашка: бегунок отклоняется в сторону и возвращается,
   * отправляя один шаг за нажатие. Удержание повторяет шаг.
   */

  import { t } from '$lib/i18n';

  let {
    step,
    disabled = false,
    onjog,
  }: {
    step: number;
    disabled?: boolean;
    onjog: (delta: 1 | -1) => void;
  } = $props();

  const REPEAT_MS = 320;
  let holding = $state<ReturnType<typeof setInterval> | null>(null);
  let offset = $state(0);

  function stop(): void {
    if (holding) clearInterval(holding);
    holding = null;
    offset = 0;
  }

  function move(delta: 1 | -1): void {
    if (disabled) return;
    offset = delta * 34;
    onjog(delta);
    stopTimer();
    holding = setInterval(() => onjog(delta), REPEAT_MS);
  }

  function stopTimer(): void {
    if (holding) clearInterval(holding);
    holding = null;
  }

  function release(): void {
    stop();
  }

  function onkey(event: KeyboardEvent, delta: 1 | -1): void {
    if (event.key !== 'Enter' && event.key !== ' ') return;
    event.preventDefault();
    if (!disabled) {
      offset = delta * 34;
      onjog(delta);
      setTimeout(() => (offset = 0), 140);
    }
  }
</script>

<div class="bed" class:bed--disabled={disabled}>
  <span class="bed__label">{t('printers.jog.bed')}</span>
  <button
    type="button"
    class="bed__side"
    disabled={disabled}
    aria-label={t('printers.jog.z_minus', { step })}
    title={t('printers.jog.z_minus', { step })}
    onpointerdown={(event) => {
      event.preventDefault();
      move(-1);
    }}
    onpointerup={release}
    onpointerleave={release}
    onpointercancel={release}
    onkeydown={(event) => onkey(event, -1)}
  >
    Z−
  </button>
  <div class="bed__track" aria-hidden="true">
    <span class="bed__center"></span>
    <span class="bed__thumb" style:transform={`translateX(${offset}px)`}></span>
  </div>
  <button
    type="button"
    class="bed__side"
    disabled={disabled}
    aria-label={t('printers.jog.z_plus', { step })}
    title={t('printers.jog.z_plus', { step })}
    onpointerdown={(event) => {
      event.preventDefault();
      move(1);
    }}
    onpointerup={release}
    onpointerleave={release}
    onpointercancel={release}
    onkeydown={(event) => onkey(event, 1)}
  >
    Z+
  </button>
  <span class="bed__step">{step} {t('printers.jog.mm')}</span>
</div>

<style>
  .bed {
    display: grid;
    flex: none;
    grid-template-columns: auto 1fr auto;
    grid-template-areas:
      'label label step'
      'minus track plus';
    align-items: center;
    gap: 6px 10px;
    border: var(--pp-card-border);
    box-shadow: var(--pp-shadow);
    padding: 8px 10px;
    background: var(--pp-surface);
  }

  .bed__label {
    grid-area: label;
    font-family: var(--pp-label-font);
    font-size: var(--pp-label-size);
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
    color: var(--pp-muted);
  }

  .bed__step {
    grid-area: step;
    justify-self: end;
    font-family: var(--pp-font-data);
    font-size: 11px;
    color: var(--pp-muted);
  }

  .bed__side {
    width: 34px;
    height: 30px;
    border: 1px solid var(--pp-line);
    background: var(--pp-bg);
    color: var(--pp-ink);
    font-family: var(--pp-font-data);
    font-size: 11px;
    cursor: pointer;
  }

  .bed__side:hover:not(:disabled),
  .bed__side:focus-visible {
    background: var(--pp-ink);
    color: var(--pp-bg);
  }

  .bed__track {
    position: relative;
    height: 3px;
    background: var(--pp-line);
  }

  .bed__center {
    position: absolute;
    left: 50%;
    top: -4px;
    width: 1px;
    height: 11px;
    background: var(--pp-muted);
  }

  .bed__thumb {
    position: absolute;
    left: 50%;
    top: -6px;
    width: 14px;
    height: 14px;
    margin-left: -7px;
    border-radius: 50%;
    background: var(--pp-accent);
    transition: transform var(--pp-motion-fast) var(--pp-ease);
  }

  .bed--disabled {
    opacity: 0.45;
  }

  @media (prefers-reduced-motion: reduce) {
    .bed__thumb {
      transition: none;
    }
  }
</style>
