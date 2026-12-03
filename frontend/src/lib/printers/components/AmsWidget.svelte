<script lang="ts">
  import { sendPrinterCommand } from '$lib/api/client';
  import { errorMessage } from '$lib/api/errors';
  import type { PrinterSnapshot } from '$lib/api/printers';
  import { t } from '$lib/i18n';

  import {
    bays,
    catalogFor,
    changeCommand,
    HOVER_DELAY_MS,
    isLoaded,
    trayColor,
    type AmsBay,
  } from '../ams';
  import { canControl, isPrinting, percent } from '../format';

  let { snapshot }: { snapshot: PrinterSnapshot } = $props();

  const units = $derived(snapshot.telemetry.ams?.units ?? []);
  let unitIndex = $state(0);
  const unit = $derived(units.find((entry) => entry.index === unitIndex) ?? units[0]);
  const list = $derived(unit ? bays(unit) : []);
  /** Подача и выгрузка — только в простое, как и движение осей. */
  const canChange = $derived(canControl(snapshot) && !isPrinting(snapshot));

  /** Увеличенный отсек (по наведению или фокусу). */
  let focusedKey = $state<string | null>(null);
  /** Отсек, для которого открыты действия (по щелчку). */
  let menuKey = $state<string | null>(null);
  let busy = $state(false);
  let error = $state('');
  let hoverTimer: ReturnType<typeof setTimeout> | undefined;

  const focused = $derived(list.find((bay) => bay.key === focusedKey) ?? null);

  function cancelHover(): void {
    clearTimeout(hoverTimer);
    hoverTimer = undefined;
  }

  function hover(bay: AmsBay): void {
    cancelHover();
    if (menuKey) return;
    // Задержка отсекает случайный проход курсора через виджет.
    hoverTimer = setTimeout(() => (focusedKey = bay.key), HOVER_DELAY_MS);
  }

  function leave(): void {
    cancelHover();
    if (!menuKey) focusedKey = null;
  }

  function open(bay: AmsBay): void {
    cancelHover();
    focusedKey = bay.key;
    menuKey = bay.key;
    error = '';
  }

  function close(): void {
    menuKey = null;
    focusedKey = null;
    error = '';
  }

  async function change(bay: AmsBay, action: 'load' | 'unload'): Promise<void> {
    if (!canChange || busy) return;
    busy = true;
    error = '';
    try {
      await sendPrinterCommand(snapshot.printer.id, changeCommand(bay, action));
      close();
    } catch (cause) {
      error = errorMessage(cause);
    } finally {
      busy = false;
    }
  }

  function onkeydown(event: KeyboardEvent): void {
    if (event.key === 'Escape' && focusedKey) close();
  }

  $effect(() => () => cancelHover());

  const RADIUS = 21;
  const CIRCUMFERENCE = 2 * Math.PI * RADIUS;

  function dash(value: number | null): string {
    if (value === null) return `0 ${CIRCUMFERENCE.toFixed(1)}`;
    const length = (Math.max(0, Math.min(100, value)) / 100) * CIRCUMFERENCE;
    return `${length.toFixed(1)} ${CIRCUMFERENCE.toFixed(1)}`;
  }
</script>

<svelte:window {onkeydown} />

{#snippet reel(bay: AmsBay, large: boolean)}
  {@const color = trayColor(bay.tray)}
  <svg class="reel" class:reel--large={large} viewBox="0 0 56 56" aria-hidden="true">
    <circle class="reel__flange" cx="28" cy="28" r="26" />
    <circle class="reel__track" cx="28" cy="28" r={RADIUS} />
    {#if isLoaded(bay)}
      <circle
        class="reel__fill"
        cx="28"
        cy="28"
        r={RADIUS}
        style="stroke: {color ?? 'var(--pp-ink-muted)'}"
        stroke-dasharray={dash(bay.tray?.remaining_percent ?? null)}
        transform="rotate(-90 28 28)"
      />
      <circle class="reel__core" cx="28" cy="28" r="13" style="fill: {color ?? 'transparent'}" />
    {/if}
    <circle class="reel__hub" cx="28" cy="28" r="5" />
  </svg>
{/snippet}

{#if unit}
  <div class="ams">
    <header class="ams__head">
      {#if units.length > 1}
        <div class="ams__units" role="tablist" aria-label="AMS">
          {#each units as entry (entry.index)}
            <button
              type="button"
              role="tab"
              aria-selected={entry.index === unit.index}
              class:is-current={entry.index === unit.index}
              onclick={() => {
                unitIndex = entry.index;
                close();
              }}>AMS {entry.index + 1}</button
            >
          {/each}
        </div>
      {:else}
        <span class="pp-label">AMS {unit.index + 1}</span>
      {/if}
      <span class="ams__meta">
        {t('printers.ams_humidity')} {unit.humidity === null ? '—' : `${unit.humidity} %`}
        · {unit.temperature === null ? '—' : `${unit.temperature.toFixed(1)} °C`}
      </span>
    </header>

    <div class="ams__body" role="group" onpointerleave={leave}>
      <!-- Корпус юнита: четыре отсека, под каждым — порт подачи в общий канал. -->
      <ul class="ams__bays">
        {#each list as bay (bay.key)}
          {@const active = bay.tray?.active === true}
          <li class="bay" class:is-active={active} class:is-empty={!isLoaded(bay)}>
            <button
              type="button"
              class="bay__spool"
              aria-label="{t('printers.ams_slot')} {bay.slot + 1}{bay.tray?.material
                ? `, ${bay.tray.material}`
                : ''}{active ? `, ${t('printers.ams_active')}` : ''}"
              aria-haspopup="dialog"
              onpointerenter={() => hover(bay)}
              onfocus={() => (focusedKey = bay.key)}
              onclick={() => open(bay)}
            >
              {@render reel(bay, false)}
            </button>
            <span class="bay__label">
              <span class="bay__material">{bay.tray?.material ?? '—'}</span>
              <span class="bay__remain">
                {bay.tray?.remaining_percent == null ? '—' : percent(bay.tray.remaining_percent)}
              </span>
            </span>
            <span class="bay__port" aria-hidden="true"></span>
          </li>
        {/each}
      </ul>
      <span class="ams__rail" aria-hidden="true"></span>

      {#if focused}
        {@const card = catalogFor(focused)}
        {@const active = focused.tray?.active === true}
        <div class="detail" role="dialog" aria-label="{t('printers.ams_slot')} {focused.slot + 1}">
          <div class="detail__reel">{@render reel(focused, true)}</div>
          <div class="detail__text">
            <p class="detail__title">
              <span class="pp-label">{t('printers.ams_slot')} {focused.slot + 1}</span>
              {#if active}<span class="detail__active">{t('printers.ams_active')}</span>{/if}
            </p>
            <dl>
              <dt>{t('printers.ams_material')}</dt>
              <dd>{focused.tray?.material ?? '—'}</dd>
              <dt>{t('printers.ams_remaining')}</dt>
              <dd>
                {focused.tray?.remaining_percent == null
                  ? '—'
                  : percent(focused.tray.remaining_percent)}
              </dd>
              <dt>{t('printers.ams_color')}</dt>
              <dd>{trayColor(focused.tray) ?? '—'}</dd>
            </dl>
            {#if card.status === 'pending'}
              <p class="detail__stub">{t('printers.ams_catalog_pending')}</p>
            {:else}
              <p class="detail__catalog">{card.manufacturer} · {card.name}</p>
            {/if}

            {#if menuKey === focused.key}
              <div class="detail__actions">
                {#if active}
                  <button
                    type="button"
                    class="action"
                    disabled={!canChange || busy}
                    onclick={() => change(focused, 'unload')}>{t('printers.ams_unload')}</button
                  >
                {:else}
                  <button
                    type="button"
                    class="action action--primary"
                    disabled={!canChange || busy || !isLoaded(focused)}
                    onclick={() => change(focused, 'load')}>{t('printers.ams_load')}</button
                  >
                {/if}
                <button type="button" class="action" onclick={close}>
                  {t('printers.ams_close')}
                </button>
              </div>
              {#if !canChange}
                <p class="detail__hint">{t('printers.ams_locked')}</p>
              {/if}
              {#if error}<p class="detail__error" role="alert">{error}</p>{/if}
            {/if}
          </div>
        </div>
      {/if}
    </div>
  </div>
{:else}
  <p class="ams__empty">{t('printers.ams_empty')}</p>
{/if}

<style>
  .ams {
    display: flex;
    flex-direction: column;
    gap: 8px;
    height: 100%;
    min-height: 0;
  }

  .ams__head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--pp-space-2);
  }

  .ams__meta {
    font-family: var(--pp-font-mono);
    font-size: 10px;
    letter-spacing: 0.04em;
    color: var(--pp-ink-muted);
    font-variant-numeric: tabular-nums;
  }

  .ams__units {
    display: flex;
    gap: 4px;
  }

  .ams__units button {
    font: inherit;
    font-family: var(--pp-font-mono);
    font-size: 10px;
    letter-spacing: 0.08em;
    padding: 2px 6px;
    color: var(--pp-ink-muted);
    background: transparent;
    border: 1px solid var(--pp-line);
    cursor: pointer;
  }

  .ams__units button.is-current {
    color: var(--pp-ink);
    border-color: var(--pp-ink);
  }

  /* Корпус: рамка с «крышкой» сверху и общим каналом подачи снизу. */
  .ams__body {
    position: relative;
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    border: 1px solid var(--pp-line-strong);
    border-top-width: 3px;
    border-radius: 6px 6px 2px 2px;
    padding: 8px 10px 0;
  }

  .ams__bays {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .bay {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: space-between;
    min-width: 0;
    min-height: 0;
    gap: 4px;
  }

  /* Перегородки между отсеками — как в корпусе AMS. */
  .bay + .bay {
    border-inline-start: 1px solid var(--pp-line);
  }

  .bay__spool {
    flex: 1;
    min-height: 0;
    display: grid;
    place-items: center;
    width: min(72px, 100%);
    max-height: 72px;
    aspect-ratio: 1;
    padding: 0;
    background: transparent;
    border: 0;
    border-radius: 50%;
    cursor: pointer;
    transition: transform 160ms ease;
  }

  .bay__spool:hover,
  .bay__spool:focus-visible {
    transform: scale(1.06);
  }

  .bay__spool:focus-visible {
    outline: 1px solid var(--pp-accent);
    outline-offset: 2px;
  }

  .bay__label {
    display: flex;
    flex-direction: column;
    align-items: center;
    line-height: 1.2;
    max-width: 100%;
  }

  .bay__material {
    max-width: 100%;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
    font-family: var(--pp-font-mono);
    font-size: 10px;
    color: var(--pp-ink);
  }

  .bay__remain {
    font-family: var(--pp-font-mono);
    font-size: 10px;
    color: var(--pp-ink-muted);
    font-variant-numeric: tabular-nums;
  }

  .bay.is-empty .bay__material {
    color: var(--pp-ink-muted);
  }

  /* Порт подачи: у активного отсека канал подсвечен акцентом до общей шины. */
  .bay__port {
    width: 2px;
    height: 10px;
    flex: none;
    background: var(--pp-line-strong);
  }

  .bay.is-active .bay__port {
    background: var(--pp-accent);
  }

  .bay.is-active .bay__material::before {
    content: '';
    display: inline-block;
    width: 6px;
    height: 6px;
    margin-inline-end: 4px;
    border-radius: 50%;
    background: var(--pp-accent);
    vertical-align: middle;
  }

  .ams__rail {
    display: block;
    height: 2px;
    margin-inline: 12%;
    background: var(--pp-line-strong);
  }

  .reel {
    width: 100%;
    height: 100%;
  }

  .reel__flange {
    fill: transparent;
    stroke: var(--pp-line-strong);
    stroke-width: 1;
  }

  .bay.is-active .reel__flange {
    stroke: var(--pp-accent);
    stroke-width: 1.5;
  }

  .reel__track {
    fill: none;
    stroke: var(--pp-line);
    stroke-width: 5;
  }

  .reel__fill {
    fill: none;
    stroke-width: 5;
    transition: stroke-dasharray 400ms ease;
  }

  .reel__core {
    stroke: var(--pp-line-strong);
    stroke-width: 1;
  }

  .reel__hub {
    fill: var(--pp-bg);
    stroke: var(--pp-line-strong);
    stroke-width: 1;
  }

  /* Увеличенная катушка: слева сама катушка, справа сведения. */
  .detail {
    position: absolute;
    inset: 0;
    display: grid;
    grid-template-columns: minmax(0, 0.9fr) minmax(0, 1.4fr);
    gap: 12px;
    align-items: center;
    padding: 8px 12px;
    background: var(--pp-surface, var(--pp-bg));
    border-radius: inherit;
    animation: grow 160ms ease;
  }

  .detail__reel {
    display: grid;
    place-items: center;
    height: 100%;
    min-height: 0;
  }

  .reel--large {
    max-width: 120px;
    max-height: 100%;
  }

  .detail__text {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }

  .detail__title {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0;
  }

  .detail__active {
    font-family: var(--pp-font-mono);
    font-size: 9px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--pp-accent-ink);
    background: var(--pp-accent);
    padding: 1px 4px;
  }

  dl {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 1px 10px;
    margin: 0;
    font-family: var(--pp-font-mono);
    font-size: 11px;
  }

  dt {
    color: var(--pp-ink-muted);
  }

  dd {
    margin: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .detail__stub {
    margin: 0;
    padding: 3px 6px;
    border: 1px dashed var(--pp-line-strong);
    font-size: 10px;
    color: var(--pp-ink-muted);
  }

  .detail__catalog {
    margin: 0;
    font-size: 11px;
  }

  .detail__actions {
    display: flex;
    gap: 6px;
  }

  .action {
    font: inherit;
    font-family: var(--pp-font-mono);
    font-size: 10px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    padding: 4px 8px;
    color: var(--pp-ink);
    background: transparent;
    border: 1px solid var(--pp-line-strong);
    cursor: pointer;
  }

  .action--primary {
    border-color: var(--pp-accent);
    color: var(--pp-accent);
  }

  .action:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .detail__hint,
  .detail__error {
    margin: 0;
    font-size: 10px;
    color: var(--pp-ink-muted);
  }

  .detail__error {
    color: var(--pp-accent);
  }

  .ams__empty {
    color: var(--pp-ink-muted);
    font-size: var(--pp-text-small);
  }

  @keyframes grow {
    from {
      opacity: 0;
      transform: scale(0.96);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .bay__spool,
    .reel__fill {
      transition: none;
    }
    .detail {
      animation: none;
    }
  }
</style>
