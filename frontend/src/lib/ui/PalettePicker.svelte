<script lang="ts">
  /**
   * Мастерская тем: галерея кадров и настройка выбранной темы.
   *
   * Тема применяется сразу, поэтому предпросмотр — само окно. Плитка несёт
   * `data-palette`, и карточка на кадре берёт токены своей темы. Справа только
   * то, что у темы действительно есть (`lib/theme/effects.ts`).
   */
  import { t } from '$lib/i18n';
  import type { TranslationKey } from '$lib/i18n';
  import { PALETTES } from '$lib/api/types';
  import type { DesktopPalette, EffectQuality, Palette, ThemeEffectsMap } from '$lib/api/types';
  import { applyPreferences, settingsState, updateSetting } from '$lib/stores/settings.svelte';
  import {
    SLIDER_MAX,
    SLIDER_MIN,
    SLIDERS,
    STILL_PALETTES,
    TOGGLES,
    resolveEffects,
    supports,
    withEffect,
  } from '$lib/theme/effects';
  import type { EffectSlider, EffectToggle, Effects } from '$lib/theme/effects';
  import { liteState } from '$lib/theme/lite.svelte';
  import { themeState } from '$lib/theme/theme-state.svelte';
  import LocaleToggle from '$lib/ui/LocaleToggle.svelte';
  import ThemeToggle from '$lib/ui/ThemeToggle.svelte';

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

  const GROUPS = [
    { key: 'palette.group.live', items: PALETTES.filter((item) => !STILL_PALETTES.includes(item)) },
    { key: 'palette.group.still', items: STILL_PALETTES },
  ] as const;
  const ORDER = GROUPS.flatMap((group) => group.items);
  const QUALITIES: readonly EffectQuality[] = ['auto', 'eco', 'max'];

  const THUMBS = import.meta.glob<string>('../theme/thumbs/*.webp', { eager: true, query: '?url', import: 'default' });

  const buttons: Partial<Record<Palette, HTMLButtonElement>> = {};
  /** Значения до начала перетаскивания: к ним возвращаемся, если сохранить не удалось. */
  let before: ThemeEffectsMap | null = null;

  const current = $derived(settingsState.values.palette);
  const effects = $derived(settingsState.values.theme_effects);
  const fx = $derived(resolveEffects(current, effects));
  const still = $derived(settingsState.values.reduce_motion);
  const changed = (palette: Palette) => Object.keys(effects[palette] ?? {}).length > 0;

  function choose(value: Palette): void {
    if (value !== current) void updateSetting('palette', value);
  }

  function onKeydown(event: KeyboardEvent, palette: Palette): void {
    const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[event.key];
    if (!step) return;
    event.preventDefault();
    const target = ORDER[(ORDER.indexOf(palette) + step + ORDER.length) % ORDER.length]!;
    buttons[target]?.focus();
    choose(target);
  }

  function save<K extends keyof Effects>(key: K, value: Effects[K]): void {
    void updateSetting('theme_effects', withEffect(effects, current, key, value));
  }

  /** Ползунок меняет окно на ходу, а в базу пишет один раз — когда отпущен. */
  function preview(key: EffectSlider, value: number): void {
    before ??= effects;
    settingsState.values = { ...settingsState.values, theme_effects: withEffect(effects, current, key, value) };
    applyPreferences(settingsState.values);
  }

  async function commit(): Promise<void> {
    const undo = before;
    before = null;
    if (!(await updateSetting('theme_effects', effects)) && undo) {
      settingsState.values = { ...settingsState.values, theme_effects: undo };
      applyPreferences(settingsState.values);
    }
  }

  function reset(): void {
    const next = { ...effects };
    delete next[current];
    void updateSetting('theme_effects', next);
  }

  /** Почему переключатель сейчас ничего не меняет; пусто — работает. */
  function blocked(key: EffectToggle | EffectSlider | 'quality'): boolean {
    if (still && ['motion', 'cursor', 'cards', 'transitions', 'speed', 'quality'].includes(key)) return true;
    if (!fx.scene && ['motion', 'brightness', 'panel', 'speed'].includes(key) && !(key === 'motion' && current === 'toon')) return true;
    return key === 'speed' && !fx.motion;
  }

  function label(toggle: EffectToggle): string {
    return t((toggle === 'extras' ? `effects.extras.${current}` : `effects.${toggle}`) as TranslationKey);
  }

  function hint(toggle: EffectToggle): string {
    // У спокойных тем движение и рука — это подпись темы, у каждой она своя.
    const own = toggle === 'cursor' || (toggle === 'motion' && STILL_PALETTES.includes(current));
    return t((own ? `effects.${toggle}.${current}` : `effects.${toggle}.hint`) as TranslationKey);
  }
</script>

<div class="top">
  <ThemeToggle />
  <label class="calm">
    <span>{t('settings.reduceMotion')}</span>
    <input
      type="checkbox"
      role="switch"
      checked={still}
      onchange={() => updateSetting('reduce_motion', !still)}
    />
  </label>
  <label class="calm" title={t('settings.sidebar.hint')}>
    <span>{t('settings.sidebar')}</span>
    <input
      type="checkbox"
      role="switch"
      checked={settingsState.values.sidebar_collapsed}
      onchange={() => updateSetting('sidebar_collapsed', !settingsState.values.sidebar_collapsed)}
    />
  </label>
  <span class="language"><LocaleToggle /></span>
</div>

<div class="studio">
  <div class="gallery" role="radiogroup" aria-label={t('palette.label')}>
    {#each GROUPS as group (group.key)}
      <h3>{t(group.key)}</h3>
      <div class="tiles">
        {#each group.items as palette (palette)}
          {@const active = current === palette}
          <button
            bind:this={buttons[palette]}
            type="button"
            role="radio"
            aria-checked={active}
            tabindex={active ? 0 : -1}
            class="tile"
            class:active
            onclick={() => choose(palette)}
            onkeydown={(event) => onKeydown(event, palette)}
          >
            <img src={THUMBS[`../theme/thumbs/${palette}-${themeState.resolved}.webp`]} alt="" loading="lazy" decoding="async" />
            <span class="mock" data-palette={palette} data-theme={themeState.resolved} aria-hidden="true">
              <span class="mock__value">218°</span>
              <span class="mock__track"><i></i></span>
            </span>
            <span class="name">
              {t(NAME_KEYS[palette as DesktopPalette])}
              {#if changed(palette)}<i class="dot" title={t('effects.changed')}></i>{/if}
              {#if active}<b aria-hidden="true">✓</b>{/if}
            </span>
          </button>
        {/each}
      </div>
    {/each}
  </div>

  <section class="tune" aria-label={t('effects.title')}>
    <header>
      <h3>{t(NAME_KEYS[current as DesktopPalette])}</h3>
      <p>{t(DESC_KEYS[current as DesktopPalette])}</p>
    </header>

    {#if still}<p class="note">{t('effects.still')}</p>{/if}

    {#each TOGGLES.filter((toggle) => supports(current, toggle)) as toggle (toggle)}
      <label class="row" class:is-blocked={blocked(toggle)}>
        <span>
          {label(toggle)}
          <small>{hint(toggle)}</small>
        </span>
        <input
          type="checkbox"
          role="switch"
          checked={fx[toggle]}
          disabled={blocked(toggle)}
          onchange={() => save(toggle, !fx[toggle])}
        />
      </label>
    {/each}

    {#each SLIDERS as slider (slider)}
      <label class="row row--slider" class:is-blocked={blocked(slider)}>
        <span>{t(`effects.${slider}`)} <output>{fx[slider]}%</output></span>
        <input
          type="range"
          min={SLIDER_MIN[slider]}
          max={SLIDER_MAX[slider]}
          step={slider === 'speed' ? 25 : 1}
          value={fx[slider]}
          disabled={blocked(slider)}
          style:--fill="{((fx[slider] - SLIDER_MIN[slider]) / (SLIDER_MAX[slider] - SLIDER_MIN[slider])) * 100}%"
          oninput={(event) => preview(slider, event.currentTarget.valueAsNumber)}
          onchange={commit}
        />
      </label>
    {/each}

    <div class="row row--slider" class:is-blocked={blocked('quality')}>
      <span id="quality-label">
        {t('effects.quality')}
        <small>{t(liteState.on && fx.quality === 'auto' ? 'effects.quality.lowered' : `effects.quality.${fx.quality}.hint`)}</small>
      </span>
      <div class="segmented" role="radiogroup" aria-labelledby="quality-label">
        {#each QUALITIES as quality (quality)}
          <button
            type="button"
            role="radio"
            aria-checked={fx.quality === quality}
            class:active={fx.quality === quality}
            disabled={blocked('quality')}
            onclick={() => save('quality', quality)}
          >
            {t(`effects.quality.${quality}`)}
          </button>
        {/each}
      </div>
    </div>

    <button type="button" class="reset" disabled={!changed(current)} onclick={reset}>{t('effects.reset')}</button>
  </section>
</div>

<style>
  .top {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--pp-space-5);
  }

  .calm {
    display: flex;
    align-items: center;
    gap: var(--pp-space-3);
    font-size: 14px;
    cursor: pointer;
  }

  .language {
    margin-left: auto;
  }

  .studio {
    display: grid;
    grid-template-columns: minmax(0, 1fr) clamp(340px, 24vw, 460px);
    align-items: start;
    gap: var(--pp-space-5);
  }

  h3 {
    margin: 0;
    font-size: 14px;
    font-weight: 500;
  }

  .gallery {
    display: grid;
    gap: var(--pp-space-3);
  }

  .gallery h3:not(:first-child) {
    margin-top: var(--pp-space-4);
  }

  .tiles {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(clamp(190px, 14vw, 270px), 1fr));
    gap: var(--pp-space-3);
  }

  .tile {
    position: relative;
    display: grid;
    padding: 0;
    overflow: hidden;
    text-align: left;
    color: var(--pp-ink);
    background: var(--pp-surface);
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius-sm);
    contain: layout paint;
    transition: border-color var(--pp-motion-fast) var(--pp-ease);
  }

  .tile:hover {
    border-color: var(--pp-line-strong);
  }

  .tile.active {
    border-color: var(--pp-accent);
    box-shadow: inset 0 0 0 1px var(--pp-accent);
  }

  .tile:focus-visible {
    outline: 2px solid var(--pp-accent);
    outline-offset: 2px;
  }

  .tile img {
    width: 100%;
    aspect-ratio: 16 / 10;
    object-fit: cover;
    transition: transform 500ms var(--pp-ease);
  }

  .tile:hover img {
    transform: scale(1.04);
  }

  .mock {
    position: absolute;
    left: 10px;
    top: 10px;
    display: grid;
    gap: 5px;
    width: 74px;
    padding: 7px 9px 9px;
    color: var(--pp-ink);
    background: var(--pp-surface);
    border: var(--pp-card-border);
    border-radius: min(var(--pp-radius-sm), 10px);
  }

  .mock__value {
    font-family: var(--pp-font-display);
    font-size: 17px;
    line-height: 1.1;
  }

  .mock__track {
    height: 3px;
    background: var(--pp-line);
  }

  .mock__track i {
    display: block;
    width: 64%;
    height: 100%;
    background: var(--pp-accent);
  }

  .name {
    position: relative;
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 9px 11px;
    background: var(--pp-surface);
    font-size: 13px;
    font-weight: 500;
  }

  .name b {
    margin-left: auto;
    color: var(--pp-accent);
  }

  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--pp-accent);
  }

  .tune {
    position: sticky;
    top: 0;
    display: grid;
    border: 1px solid var(--pp-line);
    border-radius: var(--pp-radius-sm);
    background: var(--pp-surface-opaque, var(--pp-surface));
  }

  .tune header {
    display: grid;
    gap: 4px;
    padding: var(--pp-space-4);
  }

  .tune header h3 {
    font-family: var(--pp-font-display);
    font-size: 20px;
  }

  .tune header p,
  small,
  .note {
    margin: 0;
    color: var(--pp-ink-muted);
    font-size: 13px;
    line-height: 1.4;
  }

  .note {
    padding: 0 var(--pp-space-4) var(--pp-space-3);
    color: var(--pp-warning);
  }

  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--pp-space-3);
    padding: 10px var(--pp-space-4);
    border-top: 1px solid var(--pp-line);
    font-size: 14px;
    cursor: pointer;
  }

  .row small {
    display: block;
  }

  .row--slider {
    display: grid;
    justify-content: stretch;
    gap: 8px;
    padding-bottom: 16px;
    cursor: default;
  }

  .row output {
    float: right;
    color: var(--pp-ink-soft);
    font-variant-numeric: tabular-nums;
  }

  .is-blocked {
    opacity: 0.45;
    cursor: default;
  }

  .segmented {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    border: 1px solid var(--pp-line-strong);
    border-radius: var(--pp-radius-control);
    overflow: hidden;
  }

  .segmented button {
    padding: 7px 4px;
    color: var(--pp-ink-muted);
    font-size: 13px;
  }

  .segmented button + button {
    border-left: 1px solid var(--pp-line-strong);
  }

  .segmented button.active {
    background: var(--pp-surface-2);
    color: var(--pp-ink);
  }

  .reset {
    margin: var(--pp-space-3) var(--pp-space-4) var(--pp-space-4);
    padding: 8px;
    border: 1px solid var(--pp-line-strong);
    border-radius: var(--pp-radius-control);
    color: var(--pp-ink);
    font-size: 13px;
  }

  .reset:disabled {
    opacity: 0.45;
  }

  @media (max-width: 1080px) {
    .studio {
      grid-template-columns: minmax(0, 1fr);
    }

    .tune {
      position: static;
      order: -1;
    }
  }
</style>
