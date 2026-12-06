<script lang="ts">
  /**
   * Круговая сегментированная диаграмма остатка пластика.
   *
   * Главный визуальный элемент катушки: процент, фактический остаток в
   * граммах и цвет материала. Заполнение считается строго по проценту,
   * поэтому индикатор совпадает с числом рядом. Сегменты появляются
   * каскадом, внешнее тиковое кольцо медленно вращается как циферблат.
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
    <circle class="ring__dial" r="47.5" />
    {#each segments as segment, index (segment.index)}
      <path
        class="ring__segment"
        class:ring__segment--filled={segment.filled}
        d={segment.path}
        style={segment.filled ? `stroke: ${stroke}; --i: ${index}` : `--i: ${index}`}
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

  /* Тиковое кольцо: медленный «циферблат» вокруг основной шкалы. */
  .ring__dial {
    stroke: var(--pp-ink-muted);
    stroke-width: 0.7;
    stroke-dasharray: 1 3.97;
    opacity: 0.3;
    transform-box: fill-box;
    transform-origin: center;
    animation: dial-spin 32s linear infinite;
  }

  @keyframes dial-spin {
    to {
      transform: rotate(360deg);
    }
  }

  .ring__segment {
    stroke: var(--pp-line-strong);
    stroke-width: 6.5;
    stroke-linecap: butt;
    /* Дорожка намеренно тише заливки: пустая катушка не должна выглядеть полной. */
    opacity: 0.32;
    transition: stroke var(--pp-motion-base) var(--pp-ease),
      opacity var(--pp-motion-base) var(--pp-ease);
    animation: segment-in var(--pp-motion-base) var(--pp-ease) both;
    animation-delay: calc(var(--i) * 5ms);
  }

  @keyframes segment-in {
    from {
      opacity: 0;
    }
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
    font-family: var(--pp-font-display);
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
    font-family: var(--pp-font-data);
    font-variant-numeric: tabular-nums;
    font-size: 11px;
    color: var(--pp-ink-soft);
    white-space: nowrap;
  }

  .ring__nominal {
    font-family: var(--pp-label-font);
    font-size: var(--pp-label-size);
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
    color: var(--pp-ink-muted);
    white-space: nowrap;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .ring--low .ring__percent {
    color: var(--pp-danger);
  }
</style>
