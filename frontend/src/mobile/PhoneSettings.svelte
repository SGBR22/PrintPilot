<script lang="ts">
  /** Настройки телефона: вид, вкладки, «Обзор», поведение и связь с компьютером. */
  import { NAV_ITEMS } from '$app/layout/nav';
  import { routerState } from '$app/router.svelte';
  import { errorMessage } from '$lib/api/errors';
  import type { LocaleCode, PhonePalette, ThemePreference } from '$lib/api/types';
  import { t } from '$lib/i18n';
  import { PHONE_PALETTES } from '$lib/stores/phone-settings';
  import { settingsState, updateSetting } from '$lib/stores/settings.svelte';
  import { type Effects, resolveEffects, SLIDER_MAX, SLIDER_MIN, withEffect } from '$lib/theme/effects';
  import { themeState } from '$lib/theme/theme-state.svelte';
  import ConfirmDialog from '$lib/ui/ConfirmDialog.svelte';

  import { version } from '../../package.json';

  import { call, type Connection, haptic, type Host, onPhone, openReleases, unlock } from './native';
  import { loadState, showLoad } from '$lib/load/load.svelte';
  import { rows } from '$lib/load/text';
  import { type Prefs, prefs, setPref } from './prefs.svelte';
  import ThemeSample from './ThemeSample.svelte';
  import { type Block, BLOCKS, DEFAULT_TABS, SECTIONS, type Section, shift, TABS_MAX, toggleTab } from './tabs';

  let { host, onforget }: { host: Host | null; onforget: () => void } = $props();

  const PAGES = ['themes', 'look', 'tabs', 'overview', 'device', 'load', 'link'] as const;
  const SWITCHES = ['scene', 'cards', 'transitions'] as const;
  const SLIDERS = ['brightness', 'panel'] as const;
  const DEVICE = ['haptics', 'keep_awake', 'notify', 'lock'] as const;
  const MODES: readonly ThemePreference[] = ['system', 'light', 'dark'];

  const page = $derived(PAGES.find((item) => routerState.hash === `#/settings/${item}`));
  const values = $derived(settingsState.values);
  const fx = $derived(resolveEffects(values.palette, values.theme_effects));
  const spare = $derived(SECTIONS.filter((item) => !prefs.tabs.includes(item)));

  let connection = $state<Connection | null>(null);
  let error = $state('');
  let checking = $state(false);
  let forgetting = $state(false);

  $effect(() => {
    if (page === 'link') void check();
  });

  function setEffect<K extends keyof Effects>(key: K, value: Effects[K]): void {
    void updateSetting('theme_effects', withEffect(values.theme_effects, values.palette, key, value));
  }

  function resetLook(): void {
    haptic();
    void updateSetting('theme_effects', { ...values.theme_effects, [values.palette]: {} });
  }

  function flipTab(tab: Section): void {
    const next = toggleTab(prefs.tabs, tab);
    haptic(next ? 'tick' : 'reject');
    if (next) setPref('tabs', next);
  }

  function flipBlock(block: Block): void {
    haptic();
    setPref('hidden', prefs.hidden.includes(block) ? prefs.hidden.filter((item) => item !== block) : [...prefs.hidden, block]);
  }

  async function flipDevice(key: (typeof DEVICE)[number]): Promise<void> {
    const on = !prefs[key];
    // Без проверки телефон без блокировки экрана запер бы приложение навсегда.
    if (key === 'lock' && !(await unlock(t('m.lock.reason')))) {
      error = t('m.lock.unavailable');
      return;
    }
    error = '';
    setPref(key, on as Prefs[typeof key]);
    haptic();
  }

  async function check(): Promise<void> {
    if (!onPhone) return;
    checking = true;
    error = '';
    try {
      connection = await call<Connection>('connect');
    } catch (cause) {
      connection = null;
      error = errorMessage(cause);
    } finally {
      checking = false;
    }
  }

  const label = (section: string) => t(NAV_ITEMS.find((item) => item.route === section)!.labelKey);
</script>

{#snippet toggle(title: string, hint: string, on: boolean, flip: () => void)}
  <label class="row">
    <span class="grow">{title}{#if hint}<small>{hint}</small>{/if}</span>
    <input type="checkbox" role="switch" checked={on} onchange={flip} />
  </label>
{/snippet}

{#snippet arrows(name: string, first: boolean, last: boolean, move: (by: -1 | 1) => void)}
  <button type="button" class="m-round" disabled={first} aria-label={t('m.up', { name })} onclick={() => move(-1)}><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 15l6-6 6 6" /></svg></button>
  <button type="button" class="m-round" disabled={last} aria-label={t('m.down', { name })} onclick={() => move(1)}><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 9l6 6 6-6" /></svg></button>
{/snippet}

<section class="pp-page settings">
  {#if !page}
    <h1 class="pp-page__title">{t('nav.settings')}</h1>
    <a class="m-card host" href="#/settings/link">
      <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M3 5h18v11H3z M9 20h6 M12 16v4" /></svg>
      <span><strong>{host?.name ?? 'PrintPilot Studio'}</strong><small>{t('m.settings.link.hint')}</small></span>
    </a>
    <div class="m-list m-card">
      {#each PAGES.filter((item) => item !== 'link') as item (item)}
        <a href="#/settings/{item}"><span class="grow">{t(`m.settings.${item}`)}<small>{t(`m.settings.${item}.hint`)}</small></span><svg class="go" viewBox="0 0 24 24" aria-hidden="true"><path d="M9 5l7 7-7 7" /></svg></a>
      {/each}
    </div>
    <p class="about">PrintPilot {version} · {t('phone.beta')}</p>
  {:else}
    <header>
      <a class="m-round" href="#/settings" aria-label={t('m.back')}><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M15 5l-7 7 7 7" /></svg></a>
      <h1>{t(`m.settings.${page}`)}</h1>
    </header>
    {#if error}<p class="error" role="alert">{error}</p>{/if}

    {#if page === 'themes'}
      <div class="m-seg" role="radiogroup" aria-label={t('theme.label')} style:--at={MODES.indexOf(values.theme)} style:--of={3}>
        {#each MODES as mode (mode)}<button type="button" role="radio" aria-checked={values.theme === mode} onclick={() => (void updateSetting('theme', mode), haptic())}>{t(`theme.${mode}`)}</button>{/each}
      </div>
      <div class="themes" role="radiogroup" aria-label={t('palette.label')}>
        {#each PHONE_PALETTES as item (item)}
          <button type="button" role="radio" aria-checked={values.palette === item} onclick={() => (void updateSetting('palette', item), haptic('confirm'))}>
            <span class="frame"><ThemeSample palette={item} mode={themeState.resolved} /></span>
            <strong>{t(`m.theme.${item}`)}</strong>
            <small>{t(`m.theme.${item}.hint`)}</small>
          </button>
        {/each}
      </div>
      <a class="m-button" href="#/settings/look">{t('m.theme.tune', { name: t(`m.theme.${values.palette as PhonePalette}`) })}</a>
    {:else if page === 'look'}
      <h2 class="m-head">{t('m.look.theme', { name: t(`m.theme.${values.palette as PhonePalette}`) })}</h2>
      <div class="m-card rows">
        {#each SWITCHES as key (key)}
          {@render toggle(t(`effects.${key}`), t(`effects.${key}.hint`), fx[key], () => setEffect(key, !fx[key]))}
        {/each}
      </div>
      <div class="m-card group">
        {#each SLIDERS as key (key)}
          <label class="slider"><span>{t(`effects.${key}`)}</span><output>{fx[key]} %</output><input type="range" min={SLIDER_MIN[key]} max={SLIDER_MAX[key]} step="5" value={fx[key]} style:--fill="{((fx[key] - SLIDER_MIN[key]) / (SLIDER_MAX[key] - SLIDER_MIN[key])) * 100}%" onchange={(event) => setEffect(key, event.currentTarget.valueAsNumber)} /></label>
        {/each}
      </div>
      <button type="button" class="m-button" onclick={resetLook}>{t('m.reset')}</button>
      <h2 class="m-head">{t('m.look.all')}</h2>
      <div class="m-card group">
        <strong>{t('m.language')}</strong>
        <div class="m-seg" role="radiogroup" aria-label={t('m.language')} style:--at={values.locale === 'ru' ? 0 : 1} style:--of={2}>
          {#each [['ru', 'Русский'], ['en', 'English']] as [code, name] (code)}<button type="button" role="radio" aria-checked={values.locale === code} onclick={() => void updateSetting('locale', code as LocaleCode)}>{name}</button>{/each}
        </div>
      </div>
      <div class="m-card rows">
        {@render toggle(t('settings.reduceMotion'), t('m.reduce.hint'), values.reduce_motion, () => void updateSetting('reduce_motion', !values.reduce_motion))}
      </div>
    {:else if page === 'tabs'}
      <p class="muted">{t('m.tabs.hint', { max: TABS_MAX })}</p>
      <div class="m-card rows">
        {#each [...prefs.tabs, ...spare] as tab (tab)}
          {@const at = prefs.tabs.indexOf(tab)}
          <div class="row">
            <label class="grow">
              <input type="checkbox" checked={at >= 0} disabled={toggleTab(prefs.tabs, tab) === null} onchange={() => flipTab(tab)} />
              {label(tab)}
            </label>
            {#if at >= 0}{@render arrows(label(tab), at === 0, at === prefs.tabs.length - 1, (by) => setPref('tabs', shift(prefs.tabs, tab, by)))}{/if}
          </div>
        {/each}
      </div>
      <button type="button" class="m-button" onclick={() => setPref('tabs', [...DEFAULT_TABS])}>{t('m.reset')}</button>
    {:else if page === 'overview'}
      <p class="muted">{t('m.overview.hint')}</p>
      <div class="m-card rows">
        {#each prefs.order as block, at (block)}
          <div class="row">
            <label class="grow">
              <input type="checkbox" checked={!prefs.hidden.includes(block)} onchange={() => flipBlock(block)} />
              {t(`m.block.${block}`)}
            </label>
            {@render arrows(t(`m.block.${block}`), at === 0, at === prefs.order.length - 1, (by) => setPref('order', shift(prefs.order, block, by)))}
          </div>
        {/each}
      </div>
      <button type="button" class="m-button" onclick={() => (setPref('order', [...BLOCKS]), setPref('hidden', []))}>{t('m.reset')}</button>
    {:else if page === 'load'}
      <div class="m-card rows">
        {@render toggle(t('load.toggle'), t('load.toggle.hint'), loadState.on, () => (showLoad(!loadState.on), haptic()))}
      </div>
      {#if loadState.on}
        <dl class="m-card">
          {#each rows(loadState.sample, true) as [name, value] (name)}<div><dt>{name}</dt><dd>{value}</dd></div>{/each}
        </dl>
      {/if}
      <p class="muted">{t('load.hint.phone')}</p>
    {:else if page === 'device'}
      <div class="m-card rows">
        {#each DEVICE as key (key)}{@render toggle(t(`m.device.${key}`), t(`m.device.${key}.hint`), prefs[key], () => void flipDevice(key))}{/each}
      </div>
    {:else}
      <dl class="m-card">
        <div><dt>{t('m.link.computer')}</dt><dd>{host?.name ?? '—'}</dd></div>
        <div><dt>{t('phone.address')}</dt><dd>{connection ? `${connection.address}:${host?.port}` : checking ? t('m.link.checking') : '—'}</dd></div>
        <div><dt>{t('m.link.ping')}</dt><dd>{connection ? `${connection.ping_ms} ${t('m.ms')}` : '—'}</dd></div>
        <div><dt>{t('m.link.version')}</dt><dd>{connection?.hello.version ?? '—'}</dd></div>
        <div><dt>{t('m.link.phone_version')}</dt><dd>{version}</dd></div>
        <div><dt>{t('phone.fingerprint')}</dt><dd class="print">{host?.fingerprint.match(/.{1,4}/g)?.join(' ') ?? '—'}</dd></div>
      </dl>
      {#if connection && connection.hello.version !== version}<p class="muted">{t('m.link.update')}</p>{/if}
      <button type="button" class="m-button is-main" disabled={checking} onclick={() => void check()}>{t('m.link.check')}</button>
      <button type="button" class="m-button" onclick={openReleases}>{t('m.link.releases')}</button>
      <button type="button" class="m-button is-danger" onclick={() => (forgetting = true)}>{t('m.link.forget')}</button>
    {/if}
  {/if}
</section>

{#if forgetting}
  <ConfirmDialog
    title={t('m.link.forget_title')}
    message={t('m.link.forget_hint')}
    confirmLabel={t('m.link.forget')}
    onconfirm={() => ((forgetting = false), onforget())}
    oncancel={() => (forgetting = false)}
  />
{/if}

<style>
  header {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-left: -10px;
  }

  h1:not(.pp-page__title) {
    font: var(--pp-title-weight) 26px / 1.2 var(--pp-font-display);
  }

  small,
  .muted,
  .about {
    color: var(--pp-ink-muted);
    font-size: 13px;
  }

  small {
    display: block;
  }

  /* Лежат прямо на фоне, без карточки: приглушённый цвет там не читается. */
  .muted,
  .about,
  .themes small {
    color: var(--pp-ink-soft);
  }

  .about {
    text-align: center;
  }

  .error {
    color: var(--pp-danger);
  }

  .grow {
    flex: 1;
    min-width: 0;
  }

  .host {
    display: flex;
    align-items: center;
    gap: 16px;
  }

  svg {
    width: 24px;
    flex: none;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.6;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .host svg {
    width: 34px;
    stroke: var(--pp-accent);
  }

  .go {
    width: 18px;
    color: var(--pp-ink-muted);
  }

  .themes {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(145px, 1fr));
    gap: 20px 14px;
  }

  .themes button {
    display: grid;
    align-content: start;
    gap: 2px;
    text-align: left;
    /* Образцы за краем экрана не рисуются, пока до них не долистали. */
    content-visibility: auto;
    contain-intrinsic-size: auto 320px;
  }

  .frame {
    display: block;
    overflow: hidden;
    margin: 4px 4px 8px;
    border-radius: 22px;
    outline: 1px solid var(--pp-line-strong);
    transition: transform var(--pp-transition);
  }

  .themes [aria-checked='true'] .frame {
    outline: 3px solid var(--pp-accent);
    outline-offset: 1px;
  }

  .themes [aria-checked='true'] strong {
    color: var(--pp-kicker-ink);
  }

  .themes strong,
  .themes small {
    padding-inline: 6px;
  }

  .themes button:active .frame {
    transform: scale(0.97);
  }

  .group {
    display: grid;
    gap: 12px;
  }

  .group strong {
    font-weight: 500;
  }

  .rows {
    padding-block: 4px;
  }

  .row {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 60px;
    padding-block: 6px;
  }

  /* Нажимается вся строка с названием, а не один квадратик. */
  label.grow {
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 44px;
  }

  .row + .row {
    border-top: 1px solid var(--pp-line);
  }

  .slider {
    display: grid;
    grid-template-columns: 1fr auto;
  }

  .slider output {
    color: var(--pp-ink-muted);
    font-variant-numeric: tabular-nums;
  }

  .slider input {
    grid-column: 1 / -1;
    width: 100%;
    height: 40px;
  }

  dl {
    display: grid;
    gap: 12px;
    margin: 0;
  }

  dt {
    color: var(--pp-ink-muted);
    font-size: 13px;
  }

  dd {
    margin: 0;
    overflow-wrap: anywhere;
  }

  .print {
    font: 13px/1.6 var(--pp-font-mono);
  }
</style>
