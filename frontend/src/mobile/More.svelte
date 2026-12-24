<script lang="ts">
  /** Разделы, которых нет в нижней панели, и настройки. */
  import { NAV_ITEMS } from '$app/layout/nav';
  import { routeHref } from '$app/router';
  import { t } from '$lib/i18n';

  import { prefs } from './prefs.svelte';

  const items = $derived(NAV_ITEMS.filter((item) => !(prefs.tabs as readonly string[]).includes(item.route)));
</script>

<section class="pp-page">
  <h1 class="pp-page__title">{t('m.more')}</h1>
  <div class="tiles">
    {#each items as item, index (item.route)}
      <a class="m-card" href={routeHref(item.route)} style:--i={index}>
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d={item.icon} /></svg>
        <strong>{t(item.labelKey)}</strong>
        <span>{t(`m.about.${item.route as 'lab'}`)}</span>
      </a>
    {/each}
  </div>
</section>

<style>
  .tiles {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
    gap: 12px;
  }

  a {
    display: grid;
    align-content: start;
    gap: 6px;
    min-height: 148px;
    animation: m-rise 420ms calc(var(--i) * 45ms) var(--pp-ease-out) both;
  }

  svg {
    width: 28px;
    margin-bottom: 8px;
    fill: none;
    stroke: var(--pp-accent);
    stroke-width: 1.4;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  strong {
    font: 500 18px var(--pp-font-display);
  }

  span {
    color: var(--pp-ink-muted);
    font-size: 13px;
  }
</style>
