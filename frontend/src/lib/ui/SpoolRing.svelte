<script lang="ts">
  /**
   * Круговая сегментированная диаграмма остатка пластика.
   *
   * Главный визуальный элемент катушки: процент, фактический остаток в
   * граммах и цвет материала. Заполнение считается строго по проценту,
   * поэтому индикатор совпадает с числом рядом.
   */

  import { formatNumber, formatPercentValue } from '$lib/format';
  import type { LocaleCode } from '$lib/api/types';
  import { t } from '$lib/i18n';
  import { ringColor } from '$lib/spools/color';
  import { buildRingSegments, clampPercent } from '$lib/spools/ring';
  import { themeState } from '$lib/theme/theme-state.svelte';

  let {
    percent,
    remainingG,
    nominalG,
    colorHex,
    size = 132,
    locale = 'ru',
    low = false,
  }: {
    percent: number;
    remainingG: number;
    nominalG: number;
    colorHex: string;
    size?: number;
    locale?: LocaleCode;
    low?: boolean;
  } = $props();

  const segments = $derived(buildRingSegments(percent));
  const stroke = $derived(ringColor(colorHex, themeState.resolved));
  const safePercent = $derived(clampPercent(percent));
  const readablePercent = $derived(formatPercentValue(safePercent, locale));
</script>

<figure class="ring" style="--ring-size: {size}px" class:ring--low={low}>
  <svg viewBox="-50 -50 100 100" role="img" aria-hidden="true" focusable="false">
    <circle class="ring__hairline" r="47.5" />
    {#each segments as segment (segment.index)}
      <path
        class="ring__segment"
        class:ring__segment--filled={segment.filled}
        d={segment.path}
        style={segment.filled ? `stroke: ${stroke}` : undefined}
      />
    {/each}
    <circle class="ring__hairline ring__hairline--inner" r="38" />
  </svg>

  <figcaption class="ring__caption">
    <span class="ring__percent">
      {readablePercent}<span class="ring__unit">%</span>
    </span>
    <span class="ring__grams">
      {formatNumber(remainingG, locale)} {t('unit.grams')}
    </span>
    <span class="ring__nominal">
      {t('spool.ofNominal', {
        nominal: formatNumber(nominalG, locale) + ' ' + t('unit.grams'),
      })}
    </span>
  </figcaption>
</figure>

<style>
  .ring {
    position: relative;
    display: grid;
    place-items: center;
    width: var(--ring-size);
    height: var(--ring-size);
    flex: none;
    margin: 0;
  }

  svg {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    fill: none;
  }

  .ring__hairline {
    stroke: var(--pp-line);
    stroke-width: 0.6;
  }

  .ring__hairline--inner {
    stroke: var(--pp-line);
    opacity: 0.7;
  }

  .ring__segment {
    stroke: var(--pp-line-strong);
    stroke-width: 6.5;
    stroke-linecap: butt;
    /* Дорожка намеренно тише заливки: пустая катушка не должна выглядеть полной. */
    opacity: 0.32;
    transition: stroke var(--pp-transition), opacity var(--pp-transition);
  }

  .ring__segment--filled {
    opacity: 1;
  }

  .ring__caption {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 1px;
    text-align: center;
    padding: 0 8px;
  }

  .ring__percent {
    font-family: var(--pp-font-mono);
    font-variant-numeric: tabular-nums;
    font-size: calc(var(--ring-size) * 0.175);
    line-height: 1;
    letter-spacing: -0.02em;
    color: var(--pp-ink);
  }

  .ring__unit {
    font-size: 0.5em;
    margin-left: 1px;
    color: var(--pp-ink-muted);
  }

  .ring__grams {
    font-family: var(--pp-font-mono);
    font-variant-numeric: tabular-nums;
    font-size: 11px;
    color: var(--pp-ink-soft);
    white-space: nowrap;
  }

  .ring__nominal {
    font-family: var(--pp-font-mono);
    font-size: 9px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--pp-ink-muted);
    white-space: nowrap;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .ring--low .ring__percent {
    color: var(--pp-accent);
  }
</style>
