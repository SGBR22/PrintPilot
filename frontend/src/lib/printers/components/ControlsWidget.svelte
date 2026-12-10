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
  import { canControl, canJog, isPrinting } from '../format';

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
    if (busy) return;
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
  }

  function press(event: PointerEvent, axis: Axis, direction: -1 | 1): void {
    if (motionDisabled || event.button !== 0) return;
    event.preventDefault();
    jog(axis, direction);
    stopRepeat();
    holding = setInterval(() => jog(axis, direction), REPEAT_MS);
  }

  /** Клавиатура не вызывает pointerdown: Enter/пробел приходят как click без detail. */
  function keyClick(event: MouseEvent, axis: Axis, direction: -1 | 1): void {
    if (event.detail === 0) jog(axis, direction);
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
  const xyKeys: { label: string; axis: Axis; direction: -1 | 1; area: string; titleKey: JogTitleKey }[] = [
    { label: 'Y+', axis: 'y', direction: 1, area: 'up', titleKey: 'printers.jog.y_plus' },
    { label: 'X−', axis: 'x', direction: -1, area: 'left', titleKey: 'printers.jog.x_minus' },
    { label: 'X+', axis: 'x', direction: 1, area: 'right', titleKey: 'printers.jog.x_plus' },
    { label: 'Y−', axis: 'y', direction: -1, area: 'down', titleKey: 'printers.jog.y_minus' },
  ];
</script>

{#snippet arrow(label: string, axis: Axis, direction: -1 | 1, title: string, extra: string)}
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
  >{label}</button>
{/snippet}

<div class="ctl">
  <div class="ctl__head">
    {#if printing}
      <button
        type="button"
        class="btn"
        disabled={busy || !connected}
        onclick={() => send({ command: paused ? 'resume' : 'pause' })}
      >
        {paused ? t('printers.control_resume') : t('printers.control_pause')}
      </button>
    {/if}
    <span class="ctl__spacer"></span>
    {#if confirming}
      <button type="button" class="btn" onclick={() => (confirming = false)}>{t('printers.cancel')}</button>
      <button
        type="button"
        class="btn btn--danger is-armed"
        disabled={busy}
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
        class="btn btn--danger"
        disabled={busy || !connected}
        onclick={() => (confirming = true)}
      >
        <span aria-hidden="true">!</span> {t('printers.control_emergency')}
      </button>
    {/if}
  </div>
  {#if confirming}
    <p class="ctl__warning" role="alert">{t('printers.control_emergency_hint')}</p>
  {/if}

  <section class="ctl__section" aria-label={t('printers.control_jog')}>
    <span class="pp-label" id="ctl-step">{t('printers.control_step_title')}</span>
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
        >{value} {t('printers.jog.mm')}</button>
      {/each}
    </div>

    <div class="pad">
      <div class="pad__xy" role="group" aria-label={t('printers.jog.title')}>
        {#each xyKeys as key (key.label)}
          {@render arrow(key.label, key.axis, key.direction, t(key.titleKey, { step }), `key--${key.area}`)}
        {/each}
        <button
          type="button"
          class="key key--home"
          disabled={motionDisabled}
          title={t('printers.jog.home_xy')}
          aria-label={t('printers.jog.home_xy')}
          onclick={() => send(homeCommand(['x', 'y']))}
        >{t('printers.jog.home_short')}</button>
      </div>

      <div class="pad__z" role="group" aria-label={t('printers.jog.bed')}>
        {@render arrow('Z+', 'z', 1, t('printers.jog.z_plus', { step }), '')}
        <button
          type="button"
          class="key key--home"
          disabled={motionDisabled}
          title={t('printers.jog.home_z')}
          aria-label={t('printers.jog.home_z')}
          onclick={() => send(homeCommand(['z']))}
        >{t('printers.jog.home_z_short')}</button>
        {@render arrow('Z−', 'z', -1, t('printers.jog.z_minus', { step }), '')}
      </div>
    </div>

    <div class="ctl__aux">
      <button type="button" class="btn" disabled={motionDisabled} onclick={() => send(homeCommand())}>
        <span aria-hidden="true">⌂</span> {t('printers.control_home_all')}
      </button>
      <button type="button" class="btn" disabled={motionDisabled} onclick={() => send({ command: 'motors_off' })}>
        <span aria-hidden="true">⊘</span> {t('printers.control_motors_off')}
      </button>
    </div>
    {#if !jogAllowed && connected}<p class="hint">{t('printers.control_idle_required')}</p>{/if}
  </section>

  <section class="ctl__section ctl__speed" aria-labelledby="ctl-speed">
    <div class="ctl__row">
      <span class="pp-label" id="ctl-speed">{t('printers.control_speed_title')}</span>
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
        >{preset} %</button>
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

  .ctl__head {
    padding-bottom: var(--pp-space-2);
    border-bottom: 1px solid var(--pp-line);
  }

  .ctl__row {
    justify-content: space-between;
  }

  .ctl__value {
    font-family: var(--pp-font-data);
    font-variant-numeric: tabular-nums;
  }

  .ctl__section {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-2);
  }

  .ctl__speed {
    margin-top: auto;
    padding-top: var(--pp-space-2);
    border-top: 1px solid var(--pp-line);
  }

  /* В узком виджете кнопки встают друг под другом, а не обрезаются. */
  .ctl__aux {
    flex-wrap: wrap;
  }

  .ctl__aux > .btn {
    flex: 1 1 auto;
  }

  /* Сегментированный переключатель на всю ширину. */
  .seg {
    display: grid;
    grid-auto-flow: column;
    grid-auto-columns: minmax(0, 1fr);
    border: 1px solid var(--pp-line-strong);
    border-radius: var(--pp-radius-sm);
    overflow: hidden;
  }

  .seg__item {
    padding: 6px 4px;
    border: 0;
    border-inline-start: 1px solid var(--pp-line);
    background: transparent;
    color: var(--pp-ink);
    font-family: var(--pp-font-data);
    font-size: 11px;
    white-space: nowrap;
  }

  .seg__item:first-child {
    border-inline-start: 0;
  }

  .seg__item.is-active {
    background: var(--pp-ink);
    color: var(--pp-ink-inverse);
  }

  .seg__item:hover:not(:disabled):not(.is-active) {
    color: var(--pp-accent);
  }

  /* XY-крестовина и Z-столбец в одной плоскости. */
  .pad {
    display: flex;
    justify-content: center;
    align-items: center;
    gap: 20px;
  }

  .pad__xy {
    display: grid;
    grid-template-columns: repeat(3, 44px);
    grid-template-rows: repeat(3, 36px);
    grid-template-areas:
      '. up .'
      'left home right'
      '. down .';
    gap: 4px;
  }

  .pad__z {
    display: grid;
    grid-template-rows: repeat(3, 36px);
    grid-template-columns: 52px;
    gap: 4px;
  }

  .pad__xy :global(.key--up) { grid-area: up; }
  .pad__xy :global(.key--down) { grid-area: down; }
  .pad__xy :global(.key--left) { grid-area: left; }
  .pad__xy :global(.key--right) { grid-area: right; }
  .pad__xy .key--home { grid-area: home; }

  .key,
  .btn {
    border: 1px solid var(--pp-line-strong);
    background: transparent;
    color: var(--pp-ink);
    border-radius: var(--pp-radius-sm);
    transition: border-color var(--pp-transition), color var(--pp-transition), background var(--pp-transition);
  }

  .key {
    font-family: var(--pp-font-data);
    font-size: 12px;
    touch-action: none;
    user-select: none;
  }

  .key--home {
    font-family: var(--pp-label-font);
    font-size: 10px;
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
  }

  .btn {
    padding: 6px 10px;
    font-family: var(--pp-label-font);
    font-size: var(--pp-label-size);
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
    white-space: nowrap;
  }

  .key:hover:not(:disabled),
  .btn:hover:not(:disabled) {
    border-color: var(--pp-accent);
    color: var(--pp-accent);
  }

  .key:active:not(:disabled) {
    background: var(--pp-accent-soft);
  }

  .btn--danger {
    border-color: var(--pp-danger);
    color: var(--pp-danger);
  }

  .btn--danger:hover:not(:disabled),
  .btn--danger.is-armed {
    background: var(--pp-danger);
    border-color: var(--pp-danger);
    color: var(--pp-ink-inverse);
  }

  :disabled {
    opacity: 0.45;
    cursor: not-allowed;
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
</style>
