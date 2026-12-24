<script lang="ts">
  import { tick } from 'svelte';

  import { sendPrinterCommand } from '$lib/api/client';
  import type { PrinterSnapshot } from '$lib/api/printers';
  import { errorMessage } from '$lib/api/errors';
  import { t } from '$lib/i18n';

  import { FAN_PRESETS, isSettled, shownPercent, spinSeconds, type FanPending } from '../fans';
  import { canControl, fanLabel } from '../format';

  let { snapshot }: { snapshot: PrinterSnapshot } = $props();

  const fans = $derived(snapshot.telemetry.fans ?? []);
  const enabled = $derived(canControl(snapshot));

  /** Значение под пальцем, пока ползунок тянут: команда уходит при отпускании. */
  let dragging = $state<Record<string, number>>({});
  /** Отправленные значения, которые принтер ещё не подтвердил. */
  let pending = $state<Record<string, FanPending>>({});
  let busy = $state<Record<string, boolean>>({});
  let errors = $state<Record<string, string>>({});
  let now = $state(Date.now());

  // Часы нужны только пока есть неподтверждённые значения.
  $effect(() => {
    if (Object.keys(pending).length === 0) return;
    const timer = setInterval(() => (now = Date.now()), 500);
    return () => clearInterval(timer);
  });

  // Подтверждённые принтером или просроченные ожидания снимаются.
  $effect(() => {
    for (const fan of fans) {
      const entry = pending[fan.id];
      if (entry && isSettled(fan.percent, entry, now)) delete pending[fan.id];
    }
  });

  /**
   * Режим раскладки: карточки, если помещаются; иначе строки в одну линию;
   * если и строк слишком много — первые, что влезли, и «ещё K».
   */
  let list = $state<HTMLUListElement | null>(null);
  let height = $state(0);
  let width = $state(0);
  let compact = $state(false);
  let visible = $state(Infinity);

  $effect(() => {
    void [height, width, fans.length];
    if (!list) return;
    compact = false;
    visible = Infinity;
    void tick().then(() => {
      if (!list || list.scrollHeight <= list.clientHeight + 1) return;
      compact = true;
      return tick().then(() => {
        if (!list || list.scrollHeight <= list.clientHeight + 1) return;
        const row = list.querySelector<HTMLElement>('.fan')?.offsetHeight ?? 30;
        const gap = 6;
        // Строка «ещё K» ниже карточки, под неё оставляется место.
        visible = Math.max(1, Math.floor((list.clientHeight - 18 + gap) / (row + gap)));
      });
    });
  });

  const shownFans = $derived(fans.slice(0, visible));

  const valueOf = (id: string, reported: number | null) =>
    dragging[id] ?? Math.round(shownPercent(reported, pending[id], now));

  async function apply(fan: string, value: number) {
    delete dragging[fan];
    if (!enabled) return;
    const percent = Math.round(value);
    pending[fan] = { value: percent, since: Date.now() };
    now = Date.now();
    busy[fan] = true;
    errors[fan] = '';
    try {
      await sendPrinterCommand(snapshot.printer.id, { command: 'set_fan_speed', fan, percent });
    } catch (cause) {
      delete pending[fan];
      errors[fan] = errorMessage(cause);
    } finally {
      delete busy[fan];
    }
  }
</script>

{#if fans.length === 0}
  <p class="empty">{t('printers.fans_empty')}</p>
{:else}
  <ul class="fans" class:is-compact={compact} bind:this={list} bind:clientHeight={height} bind:clientWidth={width}>
    {#each shownFans as fan (fan.id)}
      {@const value = valueOf(fan.id, fan.percent)}
      {@const spin = spinSeconds(value)}
      {@const locked = !fan.controllable || !enabled || busy[fan.id] === true}
      <li class="fan" class:is-on={value > 0} class:is-pending={pending[fan.id] !== undefined}>
        <div class="fan__head">
          <svg
            class="fan__icon"
            class:is-spinning={spin !== null}
            style:--spin={spin === null ? null : `${spin}s`}
            viewBox="0 0 24 24"
            aria-hidden="true"
          >
            <g>
              <path d="M12 12c0-3.2 1.1-6.6 4.2-6.6 2 0 2.6 1.7 1.7 3.1-1.1 1.8-3.4 2.6-5.9 3.5Z" />
              <path d="M12 12c2.8 1.6 5.2 4.3 3.6 7-1 1.7-2.8 1.4-3.6 0-1-1.9-.6-4.3 0-7Z" />
              <path d="M12 12c-2.8 1.6-6.3 2.3-7.8-.4-1-1.7.2-3.1 1.8-3 2.1.1 3.9 1.6 6 3.4Z" />
            </g>
            <circle cx="12" cy="12" r="1.7" />
          </svg>
          <span class="fan__name" title={fanLabel(fan)}>{fanLabel(fan)}</span>
          {#if !fan.controllable}<span class="fan__auto">{t('printers.fans_auto')}</span>{/if}
          <span class="fan__value">
            {#if value > 0}{value}<small>%</small>{:else}<span class="fan__off">{t('printers.fans_off')}</span>{/if}
          </span>
        </div>

        <input
          class="fan__track"
          type="range"
          min="0"
          max="100"
          step={fan.switch_only ? 100 : 5}
          {value}
          style:--fill="{value}%"
          disabled={locked}
          aria-label={fanLabel(fan)}
          aria-valuetext={value > 0 ? `${value} %` : t('printers.fans_off')}
          oninput={(event) => (dragging[fan.id] = Number(event.currentTarget.value))}
          onchange={(event) => void apply(fan.id, Number(event.currentTarget.value))}
        />

        {#if fan.controllable && !compact}
          <div class="fan__presets" role="group" aria-label={t('printers.fans_presets', { fan: fanLabel(fan) })}>
            {#each fan.switch_only ? [0, 100] : FAN_PRESETS as preset (preset)}
              <button
                type="button"
                class:is-active={value === preset}
                disabled={locked}
                aria-pressed={value === preset}
                onclick={() => apply(fan.id, preset)}
              >{preset === 0 ? t('printers.fans_off_short') : preset}</button>
            {/each}
          </div>
        {/if}
        {#if errors[fan.id]}<p role="alert" class="error">{errors[fan.id]}</p>{/if}
      </li>
    {/each}
    {#if shownFans.length < fans.length}
      <li class="more">{t('printers.fans_more', { count: fans.length - shownFans.length })}</li>
    {/if}
  </ul>
{/if}

<style>
  .fans {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
    grid-auto-rows: min-content;
    align-content: safe center;
    gap: var(--pp-space-2);
    height: 100%;
    min-height: 0;
    overflow: hidden;
    container-type: size;
  }

  .fan {
    display: flex;
    flex-direction: column;
    gap: 7px;
    padding: 12px 10px 8px;
    border-radius: 10px;
    background: var(--pp-surface-2);
    box-shadow: inset 0 0 0 1px var(--pp-line);
    transition: box-shadow var(--pp-motion-fast) var(--pp-ease);
  }

  .fan.is-on {
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--pp-accent) 35%, var(--pp-line));
  }

  .fan__head {
    display: flex;
    align-items: center;
    gap: 7px;
    min-width: 0;
  }

  .fan__icon {
    flex: none;
    width: 20px;
    height: 20px;
    fill: var(--pp-ink-muted);
  }

  .is-on .fan__icon {
    fill: var(--pp-accent);
  }

  .fan__icon g {
    transform-origin: 12px 12px;
  }

  .fan__icon.is-spinning g {
    animation: fan-spin var(--spin, 1s) linear infinite;
  }

  @media (prefers-reduced-motion: reduce) {
    .fan__icon.is-spinning g {
      animation: none;
    }
  }

  @keyframes fan-spin {
    to {
      transform: rotate(360deg);
    }
  }

  .fan__name {
    min-width: 0;
    flex: 1 1 auto;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--pp-text-small);
    color: var(--pp-ink);
  }

  .fan__auto {
    flex: none;
    padding: 1px 5px;
    border-radius: 999px;
    font-family: var(--pp-label-font);
    font-size: 10px;
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
    color: var(--pp-ink-muted);
    box-shadow: inset 0 0 0 1px var(--pp-line-strong);
  }

  .fan__value {
    flex: none;
    font-family: var(--pp-font-display);
    font-size: 18px;
    line-height: 1;
    font-variant-numeric: tabular-nums;
    color: var(--pp-ink);
  }

  .fan__value small {
    margin-inline-start: 1px;
    font-size: 0.55em;
    color: var(--pp-ink-muted);
  }

  .is-pending .fan__value {
    color: var(--pp-accent);
  }

  .fan__off {
    font-family: var(--pp-font-data);
    font-size: 11px;
    color: var(--pp-ink-muted);
  }

  /* Полоса скорости: заливка до текущего значения, круглая ручка. */
  .fan__track {
    --fill: 0%;
    appearance: none;
    width: 100%;
    height: 6px;
    margin: 4px 0;
    border-radius: 999px;
    background: linear-gradient(to right, var(--pp-accent) var(--fill), var(--pp-line) var(--fill));
    cursor: pointer;
  }

  .fan__track:disabled {
    cursor: default;
  }

  .fan__track::-webkit-slider-thumb {
    appearance: none;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: var(--pp-ink);
    box-shadow: 0 0 0 3px var(--pp-surface-2);
  }

  .fan__track::-moz-range-thumb {
    width: 14px;
    height: 14px;
    border: 0;
    border-radius: 50%;
    background: var(--pp-ink);
    box-shadow: 0 0 0 3px var(--pp-surface-2);
  }

  /* Вентилятор «авто» — только чтение: без ручки. */
  .fan__track:disabled::-webkit-slider-thumb {
    opacity: 0;
  }

  .fan__track:disabled::-moz-range-thumb {
    opacity: 0;
  }

  .fan__track:focus-visible {
    outline: 2px solid color-mix(in srgb, var(--pp-accent) 55%, transparent);
    outline-offset: 3px;
  }

  .fan__presets {
    display: grid;
    grid-template-columns: repeat(5, minmax(0, 1fr));
    gap: 3px;
  }

  .fan__presets button {
    padding: 3px 0;
    border-radius: 6px;
    font-family: var(--pp-font-data);
    font-size: 11px;
    color: var(--pp-ink-muted);
    background: transparent;
    transition:
      background var(--pp-motion-fast) var(--pp-ease),
      color var(--pp-motion-fast) var(--pp-ease);
  }

  .fan__presets button:hover:not(:disabled) {
    background: color-mix(in srgb, var(--pp-accent) 14%, transparent);
    color: var(--pp-ink);
  }

  .fan__presets button.is-active {
    background: var(--pp-ink);
    color: var(--pp-ink-inverse);
  }

  .fan__presets button:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  /* Плотный режим: вентилятор — одна строка «значок · имя · полоса · %». */
  .fans.is-compact {
    grid-template-columns: minmax(0, 1fr);
    gap: 6px;
  }

  .is-compact .fan {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(56px, 38%);
    align-items: center;
    gap: 10px;
    padding: 5px 9px;
    border-radius: 8px;
  }

  .is-compact .fan__track {
    margin: 0;
  }

  .is-compact .fan__value {
    font-size: 15px;
  }

  .is-compact .error {
    grid-column: 1 / -1;
  }

  .more {
    padding: 2px 4px;
    font-family: var(--pp-font-data);
    font-size: 11px;
    color: var(--pp-ink-muted);
  }

  .empty {
    display: grid;
    place-content: center;
    height: 100%;
    margin: 0;
    text-align: center;
    color: var(--pp-ink-muted);
    font-size: var(--pp-text-small);
  }

  .error {
    margin: 0;
    color: var(--pp-danger);
    font-size: 11px;
  }
</style>
