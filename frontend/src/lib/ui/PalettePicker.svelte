<script lang="ts">
  /**
   * Выбор палитры плитками.
   *
   * Каждая плитка несёт `data-palette` + `data-theme`, поэтому токены внутри
   * неё берутся из своей палитры: мини-макет показывает тему как есть, не
   * трогая остальное окно. При наведении или фокусе макет раскрывается и
   * показывает светлый и тёмный вариант рядом.
   */
  import { t } from '$lib/i18n';
  import { PALETTES } from '$lib/api/types';
  import type { Palette } from '$lib/api/types';
  import { settingsState, updateSetting } from '$lib/stores/settings.svelte';
  import { themeState } from '$lib/theme/theme-state.svelte';

  const NAME_KEYS = {
    atlas: 'palette.atlas.name',
    nothing: 'palette.nothing.name',
    glass: 'palette.glass.name',
    blueprint: 'palette.blueprint.name',
    terminal: 'palette.terminal.name',
    concrete: 'palette.concrete.name',
    carbon: 'palette.carbon.name',
    clay: 'palette.clay.name',
    sumi: 'palette.sumi.name',
    toon: 'palette.toon.name',
    hideout: 'palette.hideout.name',
    horizon: 'palette.horizon.name',
    abyss: 'palette.abyss.name',
    rain: 'palette.rain.name',
    polar: 'palette.polar.name',
    caliber: 'palette.caliber.name',
  } as const;
  const DESC_KEYS = {
    atlas: 'palette.atlas.desc',
    nothing: 'palette.nothing.desc',
    glass: 'palette.glass.desc',
    blueprint: 'palette.blueprint.desc',
    terminal: 'palette.terminal.desc',
    concrete: 'palette.concrete.desc',
    carbon: 'palette.carbon.desc',
    clay: 'palette.clay.desc',
    sumi: 'palette.sumi.desc',
    toon: 'palette.toon.desc',
    hideout: 'palette.hideout.desc',
    horizon: 'palette.horizon.desc',
    abyss: 'palette.abyss.desc',
    rain: 'palette.rain.desc',
    polar: 'palette.polar.desc',
    caliber: 'palette.caliber.desc',
  } as const;

  let buttons: HTMLButtonElement[] = $state([]);

  function choose(value: Palette): void {
    if (value === settingsState.values.palette) return;
    void updateSetting('palette', value);
  }

  function onKeydown(event: KeyboardEvent, index: number): void {
    const step =
      event.key === 'ArrowRight' || event.key === 'ArrowDown'
        ? 1
        : event.key === 'ArrowLeft' || event.key === 'ArrowUp'
          ? -1
          : 0;
    if (step === 0) return;
    event.preventDefault();
    const next = (index + step + PALETTES.length) % PALETTES.length;
    const target = PALETTES[next];
    if (!target) return;
    buttons[next]?.focus();
    choose(target);
  }
</script>

<div class="picker" role="radiogroup" aria-label={t('palette.label')}>
  {#each PALETTES as palette, index (palette)}
    {@const active = settingsState.values.palette === palette}
    <button
      bind:this={buttons[index]}
      type="button"
      role="radio"
      aria-checked={active}
      tabindex={active ? 0 : -1}
      class="tile"
      class:active
      data-palette={palette}
      data-theme={themeState.resolved}
      onclick={() => choose(palette)}
      onkeydown={(event) => onKeydown(event, index)}
    >
      <span class="preview" aria-hidden="true">
        {#each [themeState.resolved, themeState.resolved === 'dark' ? 'light' : 'dark'] as mode, i (mode)}
          <span class="mock" class:mock--extra={i === 1} data-palette={palette} data-theme={mode}>
            <span class="mock__bar"><span></span><span></span><span></span></span>
            <span class="mock__card">
              <span class="mock__label">{t('palette.preview.nozzle')}</span>
              <span class="mock__value">218°</span>
              <span class="mock__track"><span class="mock__fill"></span></span>
            </span>
            <span class="mock__row">
              <span class="mock__btn">{t('palette.preview.start')}</span>
              <span class="mock__ghost"></span>
            </span>
          </span>
        {/each}
      </span>
      <span class="meta">
        <span class="meta__name">
          {t(NAME_KEYS[palette])}
          {#if active}<span class="meta__check" aria-hidden="true">✓</span>{/if}
        </span>
        <span class="meta__desc">{t(DESC_KEYS[palette])}</span>
      </span>
    </button>
  {/each}
</div>

<style>
  .picker {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
    gap: var(--pp-space-4);
  }

  .tile {
    display: flex;
    flex-direction: column;
    gap: var(--pp-space-3);
    padding: var(--pp-space-3);
    text-align: left;
    color: var(--pp-ink);
    background: var(--pp-surface);
    border: var(--pp-card-border);
    box-shadow: var(--pp-shadow);
    backdrop-filter: var(--pp-glass-blur);
    border-radius: var(--pp-radius);
    transition:
      transform var(--pp-motion-fast) var(--pp-ease),
      border-color var(--pp-motion-fast) var(--pp-ease);
  }

  .tile:hover,
  .tile:focus-visible {
    transform: translateY(-2px);
    border-color: var(--pp-line-strong);
  }

  .tile:active {
    transform: scale(0.985);
    transition-duration: var(--pp-motion-press);
  }

  .tile:focus-visible {
    outline: 2px solid var(--pp-accent);
    outline-offset: 2px;
  }

  .tile.active {
    border-color: var(--pp-accent);
  }

  .preview {
    display: grid;
    grid-template-columns: 1fr 0fr;
    gap: 0;
    transition:
      grid-template-columns var(--pp-motion-base) var(--pp-ease),
      gap var(--pp-motion-base) var(--pp-ease);
  }

  .tile:hover .preview,
  .tile:focus-visible .preview {
    grid-template-columns: 1fr 1fr;
    gap: var(--pp-space-2);
  }

  .mock {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
    padding: 8px;
    overflow: hidden;
    color: var(--pp-ink);
    background: var(--pp-wallpaper), var(--pp-bg);
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius-sm);
  }

  .mock--extra {
    padding-inline: 0;
    border-width: 0;
    opacity: 0;
    transition:
      opacity var(--pp-motion-base) var(--pp-ease),
      padding var(--pp-motion-base) var(--pp-ease);
  }

  .tile:hover .mock--extra,
  .tile:focus-visible .mock--extra {
    padding-inline: 8px;
    border-width: 1px;
    opacity: 1;
  }

  .mock__bar {
    display: flex;
    gap: 3px;
  }

  .mock__bar span {
    width: 14px;
    height: 3px;
    border-radius: 2px;
    background: var(--pp-line-strong);
  }

  /* В «Стекле» полоска окна — светофор. */
  .mock[data-palette='glass'] .mock__bar span {
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background: var(--pp-traffic-close);
  }

  .mock[data-palette='glass'] .mock__bar span:nth-child(2) {
    background: var(--pp-traffic-min);
  }

  .mock[data-palette='glass'] .mock__bar span:nth-child(3) {
    background: var(--pp-traffic-max);
  }

  .mock__card {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 6px;
    background: var(--pp-surface);
    border: var(--pp-card-border);
    box-shadow: var(--pp-shadow);
    backdrop-filter: var(--pp-glass-blur);
    border-radius: var(--pp-radius-sm);
  }

  .mock__label {
    font-family: var(--pp-label-font);
    font-size: 11px;
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
    color: var(--pp-ink-muted);
    white-space: nowrap;
  }

  .mock__value {
    font-family: var(--pp-font-display);
    font-size: 20px;
    line-height: 1.1;
    font-variant-numeric: tabular-nums;
  }

  .mock__track {
    height: 3px;
    background: var(--pp-line);
    border-radius: 2px;
    overflow: hidden;
  }

  .mock__fill {
    display: block;
    width: 64%;
    height: 100%;
    background: var(--pp-accent);
  }

  .mock__row {
    display: flex;
    gap: 4px;
  }

  .mock__btn {
    padding: 2px 6px;
    font-family: var(--pp-label-font);
    font-size: 11px;
    letter-spacing: var(--pp-label-tracking);
    text-transform: var(--pp-label-transform);
    color: var(--pp-accent-ink);
    background: var(--pp-accent);
    border-radius: var(--pp-radius-sm);
    white-space: nowrap;
  }

  .mock__ghost {
    flex: 1;
    border: 1px solid var(--pp-line-strong);
    border-radius: var(--pp-radius-sm);
  }

  .meta {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .meta__name {
    display: flex;
    align-items: center;
    gap: var(--pp-space-2);
    font-size: 14px;
    font-weight: 500;
  }

  .meta__check {
    color: var(--pp-accent);
  }

  .meta__desc {
    font-size: var(--pp-text-small);
    color: var(--pp-ink-muted);
  }
</style>
