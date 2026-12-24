<script lang="ts">
  /**
   * Управление принтером.
   *
   * Сверху опасное действие (экстренная остановка) отделено от остального.
   * Ниже — единый шаг для всех осей, XY-крестовина и Z-столбец в одной
   * плоскости, команды кинематики и полоса скорости. Удержание стрелки
   * повторяет шаг с ограничением частоты, чтобы не забивать очередь принтера.
   */
  import { sendPrinterCommand } from '$lib/api/client';
  import type { Axis, PrinterCommand, PrinterSnapshot, PrinterWidgetSettings } from '$lib/api/printers';
  import { errorMessage } from '$lib/api/errors';
  import { JOG_STEPS_MM } from '$lib/api/types';
  import { t } from '$lib/i18n';
  import { untrack } from 'svelte';

  import { activeSpeedPreset, homeCommand, jogCommand, normalizeStep, SPEED_PRESETS } from '../controls';
  import { canControl, canJog, commandsRejected, isPrinting } from '../format';

  let {
    snapshot,
    settings = {},
    onSettings,
  }: {
    snapshot: PrinterSnapshot;
    settings?: PrinterWidgetSettings;
    onSettings?: (settings: PrinterWidgetSettings) => void;
  } = $props();

  const REPEAT_MS = 320;

  let busy = $state(false);
  let error = $state('');
  let confirming = $state(false);
  let step = $state(untrack(() => normalizeStep(settings.jog_step)));
  let chosenSpeed = $state<number | null>(null);
  let holding: ReturnType<typeof setInterval> | null = null;
  let waiting: ReturnType<typeof setTimeout> | undefined;
  /** Удержание пальцем уже сдвинуло ось: клик в конце не должен добавить шаг. */
  let held = false;

  const connected = $derived(canControl(snapshot));
  const jogAllowed = $derived(canJog(snapshot));
  const printing = $derived(isPrinting(snapshot));
  const paused = $derived((snapshot.telemetry.state ?? '').toUpperCase() === 'PAUSE');
  const reportedSpeed = $derived(snapshot.telemetry.speed_percent);
  const speed = $derived(chosenSpeed ?? activeSpeedPreset(reportedSpeed));
  const speedLabel = $derived(
    reportedSpeed !== null && reportedSpeed !== undefined ? `${Math.round(reportedSpeed)} %` : '—',
  );
  const motionDisabled = $derived(busy || !jogAllowed);

  async function send(command: PrinterCommand): Promise<void> {
    // Аварийная остановка не ждёт ответа на предыдущую команду.
    const emergency = command.command === 'emergency_stop';
    if (busy && !emergency) return;
    if (emergency) stopRepeat();
    busy = true;
    error = '';
    try {
      await sendPrinterCommand(snapshot.printer.id, command);
    } catch (cause) {
      error = errorMessage(cause);
      stopRepeat();
    } finally {
      busy = false;
    }
  }

  function jog(axis: Axis, direction: -1 | 1): void {
    if (!jogAllowed) return;
    void send(jogCommand(axis, direction, step));
  }

  function stopRepeat(): void {
    if (holding) clearInterval(holding);
    holding = null;
    clearTimeout(waiting);
  }

  function press(event: PointerEvent, axis: Axis, direction: -1 | 1): void {
    if (motionDisabled || event.button !== 0) return;
    if (event.pointerType === 'touch') {
      // Палец мог коснуться стрелки при прокрутке: ось двигает только нажатие
      // или явное удержание.
      stopRepeat();
      held = false;
      waiting = setTimeout(() => {
        held = true;
        jog(axis, direction);
        holding = setInterval(() => jog(axis, direction), REPEAT_MS);
      }, 450);
      return;
    }
    event.preventDefault();
    jog(axis, direction);
    stopRepeat();
    holding = setInterval(() => jog(axis, direction), REPEAT_MS);
  }

  /** Клавиатура не вызывает pointerdown: Enter/пробел приходят как click без detail. Касание — тоже здесь. */
  function keyClick(event: MouseEvent, axis: Axis, direction: -1 | 1): void {
    const touch = (event as PointerEvent).pointerType === 'touch';
    if (event.detail === 0 || (touch && !held)) jog(axis, direction);
  }

  function chooseStep(value: number): void {
    if (!JOG_STEPS_MM.includes(value)) return;
    step = value;
    onSettings?.({ ...settings, jog_step: value });
  }

  function chooseSpeed(preset: number): void {
    chosenSpeed = preset;
    void send({ command: 'set_speed', percent: preset });
  }

  $effect(() => stopRepeat);

  type JogTitleKey = 'printers.jog.y_plus' | 'printers.jog.y_minus' | 'printers.jog.x_plus' | 'printers.jog.x_minus';
  const xyKeys: { label: string; axis: Axis; direction: -1 | 1; area: string; rotate: number; titleKey: JogTitleKey }[] = [
    { label: 'Y+', axis: 'y', direction: 1, area: 'up', rotate: 0, titleKey: 'printers.jog.y_plus' },
    { label: 'X−', axis: 'x', direction: -1, area: 'left', rotate: -90, titleKey: 'printers.jog.x_minus' },
    { label: 'X+', axis: 'x', direction: 1, area: 'right', rotate: 90, titleKey: 'printers.jog.x_plus' },
    { label: 'Y−', axis: 'y', direction: -1, area: 'down', rotate: 180, titleKey: 'printers.jog.y_minus' },
  ];
</script>

{#snippet chevron(rotate: number)}
  <svg viewBox="0 0 16 16" aria-hidden="true" style="transform: rotate({rotate}deg)">
    <path d="M4 10l4-4 4 4" />
  </svg>
{/snippet}

{#snippet arrow(label: string, axis: Axis, direction: -1 | 1, title: string, extra: string, rotate: number)}
  <button
    type="button"
    class="key {extra}"
    disabled={motionDisabled}
    aria-label={title}
    {title}
    onpointerdown={(event) => press(event, axis, direction)}
    onpointerup={stopRepeat}
    onpointerleave={stopRepeat}
    onpointercancel={stopRepeat}
    onclick={(event) => keyClick(event, axis, direction)}
  >
    {@render chevron(rotate)}
    <span class="key__label">{label}</span>
  </button>
{/snippet}

<div class="ctl">
  <div class="ctl__head">
    {#if printing}
      <button
        type="button"
        class="pill"
        disabled={busy || !connected}
        onclick={() => send({ command: paused ? 'resume' : 'pause' })}
      >
        {paused ? t('printers.control_resume') : t('printers.control_pause')}
      </button>
    {/if}
    <span class="ctl__spacer"></span>
    {#if confirming}
      <button type="button" class="pill" onclick={() => (confirming = false)}>{t('printers.cancel')}</button>
      <button
        type="button"
        class="pill pill--danger is-armed"
        onclick={() => {
          confirming = false;
          void send({ command: 'emergency_stop' });
        }}
      >
        {t('printers.control_emergency_confirm')}
      </button>
    {:else}
      <button
        type="button"
        class="pill pill--danger"
        disabled={!connected}
        onclick={() => (confirming = true)}
      >
        <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M5.5 1.5h5l4 4v5l-4 4h-5l-4-4v-5z M8 4.5v4.5 M8 11.2v.3" /></svg>
        {t('printers.control_emergency')}
      </button>
    {/if}
  </div>
  {#if confirming}
    <p class="ctl__warning" role="alert">{t('printers.control_emergency_hint')}</p>
  {/if}
  {#if commandsRejected(snapshot)}
    <div class="ctl__rejected" role="alert">
      <strong>{t('printers.commands_rejected_title')}</strong>
      <span>{t('printers.commands_rejected_hint')}</span>
    </div>
  {/if}

  <section class="ctl__section" aria-labelledby="ctl-step">
    <span class="ctl__caption" id="ctl-step">{t('printers.control_step_title')}</span>
    <div class="seg" role="radiogroup" aria-labelledby="ctl-step">
      {#each JOG_STEPS_MM as value (value)}
        <button
          type="button"
          role="radio"
          aria-checked={step === value}
          class="seg__item"
          class:is-active={step === value}
          disabled={motionDisabled}
          onclick={() => chooseStep(value)}
        >{value}<small>{t('printers.jog.mm')}</small></button>
      {/each}
    </div>
  </section>

  <div class="pad">
    <div class="pad__xy" role="group" aria-label={t('printers.jog.title')}>
      {#each xyKeys as key (key.label)}
        {@render arrow(key.label, key.axis, key.direction, t(key.titleKey, { step }), `key--${key.area}`, key.rotate)}
      {/each}
      <button
        type="button"
        class="pad__home"
        disabled={motionDisabled}
        title={t('printers.jog.home_xy')}
        aria-label={t('printers.jog.home_xy')}
        onclick={() => send(homeCommand(['x', 'y']))}
      >
        <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M3.5 9.5 10 4l6.5 5.5V16h-4v-4h-5v4h-4z" /></svg>
        <span>XY</span>
      </button>
    </div>

    <div class="pad__z" role="group" aria-label={t('printers.jog.bed')}>
      {@render arrow('Z+', 'z', 1, t('printers.jog.z_plus', { step }), 'key--zup', 0)}
      <button
        type="button"
        class="pad__zhome"
        disabled={motionDisabled}
        title={t('printers.jog.home_z')}
        aria-label={t('printers.jog.home_z')}
        onclick={() => send(homeCommand(['z']))}
      >
        <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M3.5 9.5 10 4l6.5 5.5V16h-4v-4h-5v4h-4z" /></svg>
        <span>Z</span>
      </button>
      {@render arrow('Z−', 'z', -1, t('printers.jog.z_minus', { step }), 'key--zdown', 180)}
    </div>
  </div>

  <div class="ctl__aux">
    <button type="button" class="soft" disabled={motionDisabled} onclick={() => send(homeCommand())}>
      <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M3.5 9.5 10 4l6.5 5.5V16h-4v-4h-5v4h-4z" /></svg>
      {t('printers.control_home_all')}
    </button>
    <button type="button" class="soft" disabled={motionDisabled} onclick={() => send({ command: 'motors_off' })}>
      <svg viewBox="0 0 20 20" aria-hidden="true"><circle cx="10" cy="10" r="6.5" /><path d="M5.5 14.5l9-9" /></svg>
      {t('printers.control_motors_off')}
    </button>
  </div>
  {#if !jogAllowed && connected}<p class="hint">{t('printers.control_idle_required')}</p>{/if}

  <section class="ctl__section ctl__speed" aria-labelledby="ctl-speed">
    <div class="ctl__row">
      <span class="ctl__caption" id="ctl-speed">{t('printers.control_speed_title')}</span>
      <span class="ctl__value">{speedLabel}</span>
    </div>
    <div class="seg" role="radiogroup" aria-labelledby="ctl-speed">
      {#each SPEED_PRESETS as preset (preset)}
        <button
          type="button"
          role="radio"
          aria-checked={speed === preset}
          class="seg__item"
          class:is-active={speed === preset}
          disabled={busy || !connected}
          onclick={() => chooseSpeed(preset)}
        >{preset}<small>%</small></button>
      {/each}
    </div>
  </section>

  {#if error}<p role="alert" class="error">{error}</p>{/if}
  {#if !connected}<p class="hint">{t(`printers.${snapshot.connection}`)}</p>{/if}
</div>

<style>
  .ctl {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-3);
    height: 100%;
    min-height: 0;
    font-size: var(--pp-text-small);
  }

  .ctl__head,
  .ctl__row,
  .ctl__aux {
    display: flex;
    align-items: center;
    gap: var(--pp-space-2);
  }

  .ctl__spacer {
    flex: 1;
  }

  .ctl__row {
    justify-content: space-between;
  }

  .ctl__caption {
    font-size: 11px;
    color: var(--pp-ink-muted);
  }

  .ctl__value {
    font-family: var(--pp-font-display);
    font-size: 15px;
    font-variant-numeric: tabular-nums;
  }

  .ctl__section {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  /* Пилюли шапки; экстренная остановка — красная, отдельно справа. */
  .pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 6px 14px;
    border-radius: 999px;
    background: var(--pp-surface-2);
    color: var(--pp-ink);
    font-size: 12px;
    font-weight: 600;
    white-space: nowrap;
  }

  .pill svg {
    width: 14px;
    height: 14px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.6;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .pill--danger {
    background: color-mix(in srgb, var(--pp-danger) 14%, transparent);
    color: var(--pp-danger);
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--pp-danger) 45%, transparent);
  }

  .pill--danger:hover:not(:disabled),
  .pill--danger.is-armed {
    background: var(--pp-danger);
    color: #fff;
  }

  /* Сегментированный переключатель: мягкая подложка, активный — «таблетка». */
  .seg {
    display: grid;
    grid-auto-flow: column;
    grid-auto-columns: minmax(0, 1fr);
    gap: 2px;
    padding: 3px;
    border-radius: 999px;
    background: var(--pp-surface-2);
  }

  .seg__item {
    padding: 5px 2px;
    border-radius: 999px;
    color: var(--pp-ink-muted);
    font-family: var(--pp-font-data);
    font-size: 12px;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
    transition: background var(--pp-motion-fast) var(--pp-ease), color var(--pp-motion-fast) var(--pp-ease);
  }

  .seg__item small {
    margin-inline-start: 2px;
    font-size: 0.8em;
    opacity: 0.7;
  }

  .seg__item:hover:not(:disabled):not(.is-active) {
    color: var(--pp-ink);
  }

  .seg__item.is-active {
    background: var(--pp-surface);
    color: var(--pp-ink);
    box-shadow: 0 1px 3px rgb(0 0 0 / 0.25);
  }

  /* Пульт растягивается на свободную высоту виджета. */
  .pad {
    flex: 1 1 auto;
    min-height: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: clamp(12px, 6cqw, 32px);
    container-type: size;
  }

  .pad__xy {
    --size: clamp(120px, min(92cqh, 58cqw), 220px);
    position: relative;
    width: var(--size);
    height: var(--size);
    border-radius: 50%;
    background:
      radial-gradient(circle at 50% 50%, transparent 31%, var(--pp-line) 31.5%, transparent 32%),
      var(--pp-surface-2);
    box-shadow: inset 0 0 0 1px var(--pp-line);
  }

  .pad__z {
    display: grid;
    grid-template-rows: 1fr auto 1fr;
    width: calc(clamp(120px, min(92cqh, 58cqw), 220px) * 0.3);
    min-width: 48px;
    height: clamp(120px, min(92cqh, 58cqw), 220px);
    border-radius: 999px;
    background: var(--pp-surface-2);
    box-shadow: inset 0 0 0 1px var(--pp-line);
    overflow: hidden;
  }

  .key {
    display: grid;
    place-items: center;
    align-content: center;
    gap: 0;
    color: var(--pp-ink);
    touch-action: none;
    user-select: none;
    transition: background var(--pp-motion-fast) var(--pp-ease), color var(--pp-motion-fast) var(--pp-ease);
  }

  .key svg {
    width: 18px;
    height: 18px;
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .key__label {
    font-family: var(--pp-font-data);
    font-size: 10px;
    color: var(--pp-ink-muted);
  }

  /* Сектора круглого пульта: каждая стрелка занимает свою треть радиуса. */
  .pad__xy .key {
    position: absolute;
    width: 34%;
    height: 34%;
    border-radius: 50%;
  }

  .pad__xy :global(.key--up) { top: 0; left: 33%; }
  .pad__xy :global(.key--down) { bottom: 0; left: 33%; }
  .pad__xy :global(.key--left) { left: 0; top: 33%; }
  .pad__xy :global(.key--right) { right: 0; top: 33%; }

  .key:hover:not(:disabled) {
    color: var(--pp-accent);
  }

  .key:active:not(:disabled) {
    background: color-mix(in srgb, var(--pp-accent) 18%, transparent);
  }

  .pad__home,
  .pad__zhome {
    display: grid;
    place-items: center;
    align-content: center;
    color: var(--pp-ink);
    font-family: var(--pp-font-data);
    font-size: 10px;
    line-height: 1.1;
  }

  .pad__home {
    position: absolute;
    inset: 34%;
    border-radius: 50%;
    background: var(--pp-surface);
    box-shadow: 0 2px 6px rgb(0 0 0 / 0.3);
  }

  .pad__zhome {
    padding: 8px 0;
    border-block: 1px solid var(--pp-line);
    background: var(--pp-surface);
  }

  .pad__home svg,
  .pad__zhome svg {
    width: 16px;
    height: 16px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.6;
    stroke-linejoin: round;
  }

  .pad__home:hover:not(:disabled),
  .pad__zhome:hover:not(:disabled) {
    color: var(--pp-accent);
  }

  /* Вспомогательные команды — мягкие кнопки с иконками. */
  .ctl__aux {
    flex-wrap: wrap;
  }

  .soft {
    flex: 1 1 auto;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    padding: 8px 12px;
    border-radius: var(--pp-radius-sm);
    background: var(--pp-surface-2);
    color: var(--pp-ink);
    font-size: 12px;
    white-space: nowrap;
    transition: background var(--pp-motion-fast) var(--pp-ease);
  }

  .soft svg {
    width: 15px;
    height: 15px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.6;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .soft:hover:not(:disabled) {
    background: color-mix(in srgb, var(--pp-accent) 14%, var(--pp-surface-2));
  }

  .ctl__speed {
    padding-top: var(--pp-space-2);
    border-top: 1px solid var(--pp-line);
  }

  :disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }

  .ctl__rejected {
    display: grid;
    gap: 2px;
    padding: 8px 10px;
    border-radius: var(--pp-radius-sm);
    background: color-mix(in srgb, var(--pp-danger) 12%, transparent);
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--pp-danger) 40%, transparent);
    font-size: 11px;
    line-height: 1.35;
    color: var(--pp-ink-muted);
  }

  .ctl__rejected strong {
    color: var(--pp-danger);
    font-size: 12px;
  }

  .ctl__warning {
    color: var(--pp-danger);
    font-size: 11px;
  }

  .hint {
    color: var(--pp-ink-muted);
    font-size: 11px;
  }

  .error {
    color: var(--pp-danger);
    font-size: 12px;
  }

  @media (prefers-reduced-motion: reduce) {
    .key,
    .seg__item,
    .soft {
      transition: none;
    }
  }
</style>
