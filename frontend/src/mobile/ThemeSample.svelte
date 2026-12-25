<script lang="ts">
  /** Живой образец темы: настоящие стили приложения в уменьшенном виде. */
  import { NAV_ITEMS } from '$app/layout/nav';
  import type { PhonePalette } from '$lib/api/types';
  import { t } from '$lib/i18n';

  import { still } from './stills';
  import { DEFAULT_TABS } from './tabs';

  let { palette, mode }: { palette: PhonePalette; mode: 'light' | 'dark' } = $props();

  const tabs = DEFAULT_TABS.map((tab) => NAV_ITEMS.find((item) => item.route === tab)!);
</script>

<!-- Текст образца не читается вслух: название темы стоит рядом. -->
<div class="sample" data-palette={palette} data-theme={mode} style:background-image="url({still(palette, mode, true)})" aria-hidden="true">
  <div class="body">
    <p class="title">{t('nav.dashboard')}</p>
    <div class="m-card">
      <p class="m-head">{t('nav.printers')}</p>
      <b>64<small>%</small></b>
      <span class="m-track"><i style:--share="0.64"></i></span>
      <span class="m-button is-main">{t('printers.control_pause')}</span>
    </div>
  </div>
  <div class="m-nav" style:--at="0" style:--of={tabs.length}>
    <span class="m-nav__pill"></span>
    {#each tabs as tab, index (tab.route)}
      <span aria-current={index === 0 ? 'page' : undefined}><svg viewBox="0 0 24 24"><path d={tab.icon} /></svg></span>
    {/each}
  </div>
</div>

<style>
  .sample {
    --safe-top: 0px;
    --safe-right: 0px;
    --safe-bottom: 0px;
    --safe-left: 0px;

    display: grid;
    grid-template-rows: 1fr auto;
    height: 520px;
    background: var(--pp-bg) center / cover;
    color: var(--pp-ink);
    font-family: var(--pp-font-ui);
    text-align: left;
    zoom: 0.5;
  }

  .body {
    display: grid;
    align-content: space-between;
    gap: 14px;
    padding: 26px 18px 18px;
    background: linear-gradient(color-mix(in srgb, var(--pp-bg) 62%, transparent), transparent 45%);
  }

  .title {
    font: var(--pp-title-weight) 38px / 1.15 var(--pp-font-display);
    letter-spacing: var(--pp-title-tracking);
  }

  .m-card {
    display: grid;
    gap: 8px;
    background: var(--m-sheen), color-mix(in srgb, var(--pp-surface) 88%, transparent);
  }

  .m-head {
    margin: 0;
  }

  b {
    font: var(--pp-title-weight) 58px / 1 var(--pp-font-display);
  }

  small {
    color: var(--pp-ink-muted);
    font-size: 24px;
  }

  .m-nav > span:not(.m-nav__pill) {
    min-height: 44px;
  }

  .m-nav__pill::before {
    max-height: 44px;
  }
</style>
