<script lang="ts">
  import { sendPrinterCommand } from '$lib/api/client';
  import type { PrinterCommand, PrinterSnapshot } from '$lib/api/printers';
  import { errorMessage } from '$lib/api/errors';
  import { t } from '$lib/i18n';
  import ConfirmDialog from '$lib/ui/ConfirmDialog.svelte';

  import { isSettled, shownPercent, type FanPending } from '../fans';
  import { canControl, isPrinting, lightLabel } from '../format';

  let { snapshot }: { snapshot: PrinterSnapshot } = $props();

  interface Tile {
    id: string;
    label: string;
    percent: number;
    dimmable: boolean;
    output: boolean;
  }

  const lights = $derived<Tile[]>(
    (snapshot.telemetry.lights ?? []).map((light) => ({
      id: light.node,
      label: lightLabel(light.node),
      percent: light.percent ?? (light.mode === 'on' ? 100 : 0),
      dimmable: typeof light.percent === 'number',
      output: false,
    })),
  );
  const outputs = $derived<Tile[]>(
    (snapshot.telemetry.outputs ?? []).map((output) => ({
      id: output.id,
      label: output.name,
      percent: output.percent,
      dimmable: output.pwm,
      output: true,
    })),
  );
  const enabled = $derived(canControl(snapshot));
  let busy = $state<Record<string, boolean>>({});
  let error = $state('');
  /** Переключение видно сразу; принтер подтверждает в следующем отчёте. */
  let pending = $state<Record<string, FanPending>>({});
  let now = $state(Date.now());
  /** Выход может питать что угодно, поэтому во время печати нужен вопрос. */
  let asking = $state<{ tile: Tile; percent: number } | null>(null);

  $effect(() => {
    if (Object.keys(pending).length === 0) return;
    const timer = setInterval(() => (now = Date.now()), 500);
    return () => clearInterval(timer);
  });

  // Подтверждённое принтером или просроченное ожидание снимается.
  $effect(() => {
    for (const tile of [...lights, ...outputs]) {
      const entry = pending[tile.id];
      if (entry && isSettled(tile.percent, entry, now)) delete pending[tile.id];
    }
  });

  function request(tile: Tile, percent: number) {
    if (!enabled) return;
    if (tile.output && isPrinting(snapshot)) asking = { tile, percent };
    else void apply(tile, percent);
  }

  async function apply(tile: Tile, percent: number) {
    const id = tile.id;
    now = Date.now();
    pending[id] = { value: percent, since: now };
    busy[id] = true;
    error = '';
    const command: PrinterCommand = tile.output
      ? { command: 'set_output', output: id, percent }
      : { command: 'set_light', node: id, on: percent > 0, ...(tile.dimmable && percent > 0 ? { percent } : {}) };
    try {
      await sendPrinterCommand(snapshot.printer.id, command);
    } catch (cause) {
      delete pending[id];
      error = errorMessage(cause);
    } finally {
      delete busy[id];
    }
  }
</script>

{#snippet group(tiles: Tile[])}
  <ul class="lights">
    {#each tiles as tile (tile.id)}
      {@const percent = Math.round(shownPercent(tile.percent, pending[tile.id], now))}
      {@const on = percent > 0}
      {@const locked = busy[tile.id] === true || !enabled}
      <li>
        <button
          type="button"
          class="tile"
          class:is-on={on}
          class:is-busy={busy[tile.id] === true}
          role="switch"
          aria-checked={on}
          aria-label={tile.label}
          disabled={locked}
          onclick={() => request(tile, on ? 0 : 100)}
        >
          <span class="tile__icon" aria-hidden="true">
            <svg viewBox="0 0 24 24">
              {#if tile.output}
                <path d="M9 3v5M15 3v5M6 8h12v3a6 6 0 0 1-12 0ZM12 17v4" />
              {:else}
                <path d="M9 18h6M10 21h4M12 3a6 6 0 0 0-3.5 10.9c.6.4 1 1.1 1 1.8V16h5v-.3c0-.7.4-1.4 1-1.8A6 6 0 0 0 12 3Z" />
              {/if}
            </svg>
          </span>
          <span class="tile__switch" aria-hidden="true"><span></span></span>
          <span class="tile__name">{tile.label}</span>
          <span class="tile__mode">
            {on ? (tile.dimmable ? `${percent} %` : t('unit.on')) : t('unit.off')}
          </span>
        </button>
        {#if tile.dimmable}
          <input
            class="level"
            type="range"
            min="0"
            max="100"
            step="5"
            value={percent}
            style:--fill="{percent}%"
            disabled={locked}
            aria-label={t('printers.level', { name: tile.label })}
            onchange={(event) => request(tile, Number(event.currentTarget.value))}
          />
        {/if}
      </li>
    {/each}
  </ul>
{/snippet}

{#if lights.length === 0 && outputs.length === 0}
  <p class="empty">{t('printers.lights_empty')}</p>
{:else}
  <div class="groups">
    {#if lights.length > 0}{@render group(lights)}{/if}
    {#if outputs.length > 0}
      <span class="pp-label">{t('printers.outputs')}</span>
      {@render group(outputs)}
    {/if}
  </div>
{/if}
{#if error}<p role="alert" class="error">{error}</p>{/if}

{#if asking}
  {@const { tile, percent } = asking}
  <ConfirmDialog
    title={t('printers.output_confirm_title', { name: tile.label })}
    message={t('printers.output_confirm')}
    confirmLabel={t('common.confirm')}
    onconfirm={() => {
      asking = null;
      void apply(tile, percent);
    }}
    oncancel={() => (asking = null)}
  />
{/if}

<style>
  .lights {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(124px, 1fr));
    grid-auto-rows: minmax(44px, 1fr);
    gap: var(--pp-space-2);
    flex: 1 0 auto;
  }

  /* С ползунком яркости строке нужно больше места, иначе плитку сплющивает. */
  .lights:has(.level) {
    grid-auto-rows: minmax(70px, 1fr);
  }

  .groups {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-2);
    height: 100%;
    overflow-y: auto;
    scrollbar-width: thin;
    scrollbar-color: var(--pp-line-strong) transparent;
  }

  .lights li {
    display: flex;
    flex-direction: column;
    gap: 4px;
    container-type: size;
  }

  .level {
    flex: none;
    width: 100%;
    margin: 0;
    accent-color: var(--pp-accent);
  }

  /* Плитка-переключатель: иконка и тумблер сверху, подпись снизу. */
  .tile {
    position: relative;
    display: grid;
    grid-template-columns: auto 1fr auto;
    grid-template-areas:
      'icon . switch'
      'name name name'
      'mode mode mode';
    align-items: center;
    row-gap: 2px;
    width: 100%;
    flex: 1 1 0;
    min-height: 0;
    padding: 10px 10px 6px;
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius);
    background: var(--pp-surface-2);
    color: var(--pp-ink);
    text-align: start;
    overflow: hidden;
    transition:
      border-color var(--pp-motion-fast) var(--pp-ease),
      background var(--pp-motion-base) var(--pp-ease),
      transform var(--pp-motion-fast) var(--pp-ease);
  }

  /* В низкой плитке подпись встаёт рядом с иконкой, иначе её срезает. */
  @container (max-height: 88px) {
    .tile {
      grid-template-areas:
        'icon name switch'
        'icon mode switch';
      column-gap: 8px;
      padding-block: 4px;
      row-gap: 0;
    }

    .tile .tile__name {
      margin-top: 0;
    }
  }

  .tile:hover:not(:disabled) {
    border-color: var(--pp-line-strong);
  }

  .tile:active:not(:disabled) {
    transform: scale(0.98);
  }

  .tile.is-on {
    border-color: color-mix(in srgb, #ffb547 55%, var(--pp-line));
    background:
      radial-gradient(120% 90% at 0% 0%, color-mix(in srgb, #ffb547 28%, transparent), transparent 70%),
      var(--pp-surface-2);
  }

  .tile__icon {
    grid-area: icon;
    display: grid;
    place-items: center;
    width: 34px;
    height: 34px;
    border-radius: 50%;
    background: var(--pp-bg);
    transition: background var(--pp-motion-base) var(--pp-ease), box-shadow var(--pp-motion-base) var(--pp-ease);
  }

  .tile__icon svg {
    width: 18px;
    height: 18px;
    fill: none;
    stroke: var(--pp-ink-muted);
    stroke-width: 1.6;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .is-on .tile__icon {
    background: #ffb547;
    box-shadow: 0 0 18px 2px color-mix(in srgb, #ffb547 55%, transparent);
  }

  .is-on .tile__icon svg {
    stroke: #3a2200;
  }

  .tile__name {
    grid-area: name;
    margin-top: 6px;
    font-weight: 600;
    font-size: var(--pp-text-small);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tile__mode {
    grid-area: mode;
    font-family: var(--pp-font-data);
    font-size: 11px;
    color: var(--pp-ink-muted);
  }

  .is-on .tile__mode {
    color: color-mix(in srgb, #ffb547 80%, var(--pp-ink));
  }

  .tile__switch {
    grid-area: switch;
    position: relative;
    width: 34px;
    height: 20px;
    border-radius: 999px;
    background: var(--pp-line-strong);
    transition: background var(--pp-motion-fast) var(--pp-ease);
  }

  .tile__switch span {
    position: absolute;
    top: 2px;
    left: 2px;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: var(--pp-surface);
    box-shadow: 0 1px 2px rgb(0 0 0 / 0.3);
    transition: transform var(--pp-motion-fast) var(--pp-ease);
  }

  .is-on .tile__switch {
    background: #ffb547;
  }

  .is-on .tile__switch span {
    transform: translateX(14px);
  }

  .is-busy .tile__switch {
    opacity: 0.6;
  }

  .tile:disabled {
    cursor: not-allowed;
    opacity: 0.55;
  }

  .empty {
    display: grid;
    place-content: center;
    height: 100%;
    margin: 0;
    text-align: center;
  }

  .empty,
  .error {
    color: var(--pp-ink-muted);
    font-size: var(--pp-text-small);
  }

  .error {
    color: var(--pp-danger);
  }

  @media (prefers-reduced-motion: reduce) {
    .tile,
    .tile__icon,
    .tile__switch,
    .tile__switch span {
      transition: none;
    }
  }
</style>
