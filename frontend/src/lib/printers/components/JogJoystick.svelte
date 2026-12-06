<script lang="ts">
  /**
   * Круговой джойстик головы: X/Y по краям, парковка в центре.
   *
   * Один шаг — одно нажатие; удержание повторяет шаг с ограничением частоты,
   * чтобы поток команд не забивал очередь принтера. Все действия отключены,
   * пока родитель не разрешил движение.
   */

  import { t } from '$lib/i18n';

  let {
    step,
    disabled = false,
    onjog,
    onhome,
  }: {
    step: number;
    disabled?: boolean;
    onjog: (axis: 'x' | 'y', delta: 1 | -1) => void;
    onhome: () => void;
  } = $props();

  const REPEAT_MS = 320;
  let holding = $state<ReturnType<typeof setInterval> | null>(null);

  function stop(): void {
    if (holding) clearInterval(holding);
    holding = null;
  }

  function press(axis: 'x' | 'y', delta: 1 | -1): void {
    if (disabled) return;
    onjog(axis, delta);
    stop();
    holding = setInterval(() => onjog(axis, delta), REPEAT_MS);
  }

  /** Клавиатура не вызывает pointerdown: реагируем на click без detail. */
  function keyClick(event: MouseEvent, axis: 'x' | 'y', delta: 1 | -1): void {
    if (event.detail === 0) onjog(axis, delta);
  }

  function home(event: MouseEvent): void {
    if (event.detail === 0 || !disabled) onhome();
  }
</script>

<div class="joy" class:joy--disabled={disabled} aria-label={t('printers.jog.title')}>
  <span class="joy__ring" aria-hidden="true"></span>

  <button
    type="button"
    class="joy__key joy__key--up"
    disabled={disabled}
    aria-label={t('printers.jog.y_plus', { step })}
    title={t('printers.jog.y_plus', { step })}
    onpointerdown={(event) => {
      event.preventDefault();
      press('y', 1);
    }}
    onpointerup={stop}
    onpointerleave={stop}
    onpointercancel={stop}
    onclick={(event) => keyClick(event, 'y', 1)}
  >
    <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M8 3v10M4.5 6.5 8 3l3.5 3.5" /></svg>
    <span>Y+</span>
  </button>

  <button
    type="button"
    class="joy__key joy__key--right"
    disabled={disabled}
    aria-label={t('printers.jog.x_plus', { step })}
    title={t('printers.jog.x_plus', { step })}
    onpointerdown={(event) => {
      event.preventDefault();
      press('x', 1);
    }}
    onpointerup={stop}
    onpointerleave={stop}
    onpointercancel={stop}
    onclick={(event) => keyClick(event, 'x', 1)}
  >
    <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M3 8h10M9.5 4.5 13 8l-3.5 3.5" /></svg>
    <span>X+</span>
  </button>

  <button
    type="button"
    class="joy__key joy__key--down"
    disabled={disabled}
    aria-label={t('printers.jog.y_minus', { step })}
    title={t('printers.jog.y_minus', { step })}
    onpointerdown={(event) => {
      event.preventDefault();
      press('y', -1);
    }}
    onpointerup={stop}
    onpointerleave={stop}
    onpointercancel={stop}
    onclick={(event) => keyClick(event, 'y', -1)}
  >
    <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M8 13V3M4.5 9.5 8 13l3.5-3.5" /></svg>
    <span>Y−</span>
  </button>

  <button
    type="button"
    class="joy__key joy__key--left"
    disabled={disabled}
    aria-label={t('printers.jog.x_minus', { step })}
    title={t('printers.jog.x_minus', { step })}
    onpointerdown={(event) => {
      event.preventDefault();
      press('x', -1);
    }}
    onpointerup={stop}
    onpointerleave={stop}
    onpointercancel={stop}
    onclick={(event) => keyClick(event, 'x', -1)}
  >
    <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M13 8H3M6.5 4.5 3 8l3.5 3.5" /></svg>
    <span>X−</span>
  </button>

  <button
    type="button"
    class="joy__home"
    disabled={disabled}
    aria-label={t('printers.control_home')}
    title={t('printers.control_home')}
    onclick={home}
  >
    <svg viewBox="0 0 20 20" aria-hidden="true">
      <path d="M3.5 9.5 10 4l6.5 5.5V16h-4.5v-4H8v4H3.5Z" />
    </svg>
    <span>{t('printers.jog.home_short')}</span>
  </button>

  <span class="joy__step">{step} {t('printers.jog.mm')}</span>
</div>

<style>
  .joy {
    position: relative;
    width: 172px;
    height: 172px;
    flex: none;
    margin: 0 auto;
    display: grid;
    place-items: center;
    border-radius: 50%;
    background-image: radial-gradient(var(--pp-line) 0.7px, transparent 0.7px);
    background-size: 10px 10px;
    border: 1px solid var(--pp-line);
  }

  .joy__ring {
    position: absolute;
    inset: 18px;
    border: 1px dashed var(--pp-line);
    border-radius: 50%;
    pointer-events: none;
  }

  .joy__key,
  .joy__home {
    position: absolute;
    width: 44px;
    height: 40px;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 1px;
    border: var(--pp-card-border);
    box-shadow: var(--pp-shadow);
    background: var(--pp-surface);
    color: var(--pp-ink);
    cursor: pointer;
    font-family: var(--pp-font-data);
    font-size: 11px;
    letter-spacing: 0.06em;
    transition:
      background-color var(--pp-motion-fast) var(--pp-ease),
      color var(--pp-motion-fast) var(--pp-ease),
      transform var(--pp-motion-fast) var(--pp-ease);
  }

  .joy__key svg {
    width: 15px;
    height: 15px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.4;
  }

  .joy__key:hover:not(:disabled),
  .joy__key:focus-visible {
    background: var(--pp-ink);
    color: var(--pp-bg);
  }

  .joy__key:active:not(:disabled) {
    transform: scale(0.94);
  }

  .joy__key--up {
    top: 4px;
    left: 50%;
    transform: translateX(-50%);
    border-radius: var(--pp-radius-lg) 10px 2px 2px;
  }
  .joy__key--down {
    bottom: 4px;
    left: 50%;
    transform: translateX(-50%);
    border-radius: var(--pp-radius-sm) 2px 10px 10px;
  }
  .joy__key--left {
    left: 4px;
    top: 50%;
    transform: translateY(-50%);
    border-radius: var(--pp-radius-lg) 2px 2px 10px;
  }
  .joy__key--right {
    right: 4px;
    top: 50%;
    transform: translateY(-50%);
    border-radius: var(--pp-radius-sm) 10px 10px 2px;
  }

  .joy__home {
    width: 50px;
    height: 50px;
    border-radius: 50%;
    border-color: var(--pp-accent);
    color: var(--pp-accent);
    background: var(--pp-bg);
  }

  .joy__home svg {
    width: 16px;
    height: 16px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.3;
  }

  .joy__home:hover:not(:disabled) {
    background: var(--pp-accent);
    color: #fff;
  }

  .joy__step {
    position: absolute;
    bottom: 46px;
    font-family: var(--pp-font-data);
    font-size: 11px;
    color: var(--pp-muted);
    letter-spacing: 0.06em;
    pointer-events: none;
  }

  .joy--disabled {
    opacity: 0.45;
  }

  @media (prefers-reduced-motion: reduce) {
    .joy__key,
    .joy__home {
      transition: none;
    }
  }
</style>
